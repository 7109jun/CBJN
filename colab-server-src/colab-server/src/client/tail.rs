//! `cs tail [-f]`: poll a growing remote file with Range requests.

use super::api::Api;
use anyhow::{Context, Result};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

const WINDOW: u64 = 64 * 1024;

/// Read `path` from `start` to its current end.
async fn read_from(api: &Api, path: &str, start: u64) -> Result<Vec<u8>> {
    let mut resp = api.get_range(path, start).await?;
    let mut buf = Vec::new();
    while let Some(c) = resp.chunk().await? {
        buf.extend_from_slice(&c);
    }
    Ok(buf)
}

/// The last `n` lines of `chunk`. If `partial_start`, the first line may be cut and is dropped.
pub fn last_lines(chunk: &[u8], n: usize, partial_start: bool) -> &[u8] {
    if n == 0 || chunk.is_empty() {
        return &[];
    }
    let body = chunk.strip_suffix(b"\n").unwrap_or(chunk);
    let mut count = 0;
    let mut begin = 0;
    for (i, b) in body.iter().enumerate().rev() {
        if *b == b'\n' {
            count += 1;
            if count == n {
                begin = i + 1;
                break;
            }
        }
    }
    if count < n && partial_start {
        // fewer than n complete lines in the window: skip the cut first line
        return match body.iter().position(|b| *b == b'\n') {
            Some(i) => &chunk[i + 1..],
            None => &[],
        };
    }
    &chunk[begin..]
}

pub async fn run(api: &Api, path: &str, follow: bool, lines: usize) -> Result<()> {
    let st = api.stat(path).await?.with_context(|| format!("{path}: no such file"))?;
    if st.is_dir {
        anyhow::bail!("{path} is a directory");
    }
    let mut out = tokio::io::stdout();
    let start = st.size.saturating_sub(WINDOW);
    let first = if st.size > 0 { read_from(api, path, start).await? } else { Vec::new() };
    out.write_all(last_lines(&first, lines, start > 0)).await?;
    out.flush().await?;
    let mut offset = start + first.len() as u64;
    if !follow {
        return Ok(());
    }
    let mut warned = false;
    loop {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
        let step: Result<()> = async {
            let Some(st) = api.stat(path).await? else {
                if !warned {
                    eprintln!("[cs] {path} disappeared; waiting for it to come back");
                    warned = true;
                }
                offset = 0;
                return Ok(());
            };
            warned = false;
            if st.size < offset {
                eprintln!("[cs] {path} was truncated; starting over");
                offset = 0;
            }
            if st.size > offset {
                let data = read_from(api, path, offset).await?;
                out.write_all(&data).await?;
                out.flush().await?;
                offset += data.len() as u64;
            }
            Ok(())
        }
        .await;
        if let Err(e) = step {
            if super::api::is_retryable(&e) {
                if !warned {
                    eprintln!("[cs] connection lost ({e:#}); retrying");
                    warned = true;
                }
            } else {
                return Err(e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::last_lines;

    #[test]
    fn picks_last_lines() {
        let t = b"a\nb\nc\nd\n";
        assert_eq!(last_lines(t, 2, false), b"c\nd\n");
        assert_eq!(last_lines(t, 10, false), t);
        assert_eq!(last_lines(b"a\nb\nc", 2, false), b"b\nc");
        assert_eq!(last_lines(t, 0, false), b"");
        assert_eq!(last_lines(b"", 3, false), b"");
    }

    #[test]
    fn drops_a_cut_first_line() {
        assert_eq!(last_lines(b"rtial\nb\nc\n", 5, true), b"b\nc\n");
        assert_eq!(last_lines(b"rtial\nb\nc\n", 2, true), b"b\nc\n");
        assert_eq!(last_lines(b"onlypartial", 3, true), b"");
    }
}
