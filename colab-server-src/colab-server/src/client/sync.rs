//! `cs sync`: one-way mirror of a directory, moving only what changed.
//!
//! Change detection is size + modification time (like `rsync -u`). Uploads and downloads both
//! carry the source mtime over, so a second run sees everything as identical.

use super::api::Api;
use super::fmt::human_bytes;
use super::transfer::{self, bar};
use crate::common::*;
use anyhow::{Context, Result, bail};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct Opts {
    pub pull: bool,
    pub delete: bool,
    pub dry_run: bool,
    pub force: bool,
    pub exclude: Vec<String>,
}

/// Drive and FAT store coarse timestamps; treat anything within this many seconds as equal.
const MTIME_SLACK: u64 = 2;

pub fn glob_match(pat: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pat.chars().collect(), text.chars().collect());
    let (mut pi, mut ti, mut star, mut mark) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

/// A pattern without `/` matches any single path component; with `/` it matches the whole
/// relative path (and everything below it).
pub fn excluded(patterns: &[String], rel: &str) -> bool {
    patterns.iter().any(|raw| {
        let pat = raw.trim_end_matches('/');
        if pat.is_empty() {
            return false;
        }
        if pat.contains('/') {
            let pat = pat.trim_start_matches('/');
            glob_match(pat, rel) || rel.split('/').scan(String::new(), |acc, c| {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(c);
                Some(acc.clone())
            }).any(|prefix| glob_match(pat, &prefix))
        } else {
            rel.split('/').any(|c| glob_match(pat, c))
        }
    })
}

#[derive(Default)]
struct Scan {
    files: BTreeMap<String, (u64, Option<u64>)>,
    dirs: BTreeSet<String>,
}

fn secs(t: std::io::Result<std::time::SystemTime>) -> Option<u64> {
    t.ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
}

fn scan_local(root: &Path, excl: &[String]) -> Result<Scan> {
    let mut scan = Scan::default();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, rel)) = stack.pop() {
        for e in std::fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if excluded(excl, &path) || path.ends_with(PART_SUFFIX) {
                continue;
            }
            let ft = e.file_type()?;
            if ft.is_dir() {
                scan.dirs.insert(path.clone());
                stack.push((e.path(), path));
            } else if ft.is_file() {
                let m = e.metadata()?;
                scan.files.insert(path, (m.len(), secs(m.modified())));
            } // symlinks and special files are skipped
        }
    }
    Ok(scan)
}

async fn scan_remote(api: &Api, remote: &str, excl: &[String]) -> Result<Option<Scan>> {
    let Some(tree) = api.tree(remote).await? else { return Ok(None) };
    if tree.truncated {
        bail!("the remote tree is too large to sync safely (over 500000 entries); sync a subfolder");
    }
    let mut scan = Scan::default();
    for e in tree.entries {
        if excluded(excl, &e.path) {
            continue;
        }
        if e.is_dir {
            scan.dirs.insert(e.path);
        } else {
            scan.files.insert(e.path, (e.size, e.modified));
        }
    }
    Ok(Some(scan))
}

#[derive(Debug, PartialEq, Eq)]
enum Cmp {
    Same,
    /// destination is newer than the source
    DstNewer,
    Differs,
}

fn compare(src: (u64, Option<u64>), dst: (u64, Option<u64>)) -> Cmp {
    match (src.1, dst.1) {
        (Some(s), Some(d)) => {
            if src.0 == dst.0 && s.abs_diff(d) <= MTIME_SLACK {
                Cmp::Same
            } else if d > s + MTIME_SLACK {
                Cmp::DstNewer
            } else {
                Cmp::Differs
            }
        }
        _ => Cmp::Differs,
    }
}

fn rjoin(base: &str, rel: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), rel)
}

fn local_path(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c))
}

/// Topmost entries of `dirs` (so a removed parent is not followed by its children).
fn topmost(dirs: &BTreeSet<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in dirs {
        if !out.iter().any(|t| d.starts_with(&format!("{t}/"))) {
            out.push(d.clone());
        }
    }
    out
}

#[derive(Default)]
struct Plan {
    /// (rel, size, mtime, is_new)
    transfer: Vec<(String, u64, Option<u64>, bool)>,
    mkdirs: Vec<String>,
    del_files: Vec<String>,
    del_dirs: Vec<String>,
    unchanged: usize,
    newer_dst: Vec<String>,
}

fn plan(src: &Scan, dst: &Scan, delete: bool, force: bool) -> Result<Plan> {
    for f in src.files.keys() {
        if dst.dirs.contains(f) {
            bail!("type conflict: '{f}' is a file on the source but a directory on the destination");
        }
    }
    for d in &src.dirs {
        if dst.files.contains_key(d) {
            bail!("type conflict: '{d}' is a directory on the source but a file on the destination");
        }
    }
    let mut p = Plan::default();
    for (rel, &(size, mtime)) in &src.files {
        match dst.files.get(rel) {
            None => p.transfer.push((rel.clone(), size, mtime, true)),
            Some(&d) => match compare((size, mtime), d) {
                Cmp::Same => p.unchanged += 1,
                Cmp::DstNewer if !force => p.newer_dst.push(rel.clone()),
                _ => p.transfer.push((rel.clone(), size, mtime, false)),
            },
        }
    }
    p.mkdirs = src.dirs.difference(&dst.dirs).cloned().collect();
    if delete {
        let gone_dirs: BTreeSet<String> = dst.dirs.difference(&src.dirs).cloned().collect();
        p.del_dirs = topmost(&gone_dirs);
        p.del_files = dst
            .files
            .keys()
            .filter(|f| !src.files.contains_key(*f) && !p.del_dirs.iter().any(|d| f.starts_with(&format!("{d}/"))))
            .cloned()
            .collect();
    }
    Ok(p)
}

pub async fn run(api: &Api, local: &str, remote: &str, o: Opts) -> Result<()> {
    let remote = {
        let r = remote.replace('\\', "/");
        let r = if r.starts_with('/') { r } else { format!("/{r}") };
        if r.len() > 1 { r.trim_end_matches('/').to_string() } else { r }
    };
    let local_root = PathBuf::from(local);
    if o.pull {
        std::fs::create_dir_all(&local_root)?;
    } else if !local_root.is_dir() {
        bail!("{local} is not a directory (use `cs put` for single files)");
    }
    let local_scan = scan_local(&local_root, &o.exclude)?;
    let remote_scan = scan_remote(api, &remote, &o.exclude).await?;
    if remote_scan.is_none() && o.pull {
        bail!("{remote}: no such directory on the server");
    }
    let remote_scan = remote_scan.unwrap_or_default();

    let (src, dst) = if o.pull { (&remote_scan, &local_scan) } else { (&local_scan, &remote_scan) };
    let pl = plan(src, dst, o.delete, o.force)?;
    let total: u64 = pl.transfer.iter().map(|t| t.1).sum();
    let verb = if o.pull { "download" } else { "upload" };

    if o.dry_run {
        for (rel, size, _, new) in &pl.transfer {
            println!("{} {rel} ({})", if *new { '+' } else { '~' }, human_bytes(*size));
        }
        for d in &pl.mkdirs {
            println!("+ {d}/");
        }
        for f in pl.del_files.iter().chain(&pl.del_dirs) {
            println!("- {f}");
        }
        for f in &pl.newer_dst {
            println!("! {f} (newer on the destination, skipped; use --force)");
        }
    } else {
        // Directories first, transfers next, deletions last (a failed transfer deletes nothing).
        for d in &pl.mkdirs {
            if o.pull {
                std::fs::create_dir_all(local_path(&local_root, d))?;
            } else {
                api.mkdir(&rjoin(&remote, d)).await?;
            }
        }
        if !o.pull && remote_scan.dirs.is_empty() && remote_scan.files.is_empty() {
            api.mkdir(&remote).await?; // make sure an otherwise empty source still creates the target
        }
        let pb = bar(total, if pl.transfer.is_empty() { "nothing to transfer" } else { "syncing" });
        for (rel, size, mtime, _) in &pl.transfer {
            pb.set_message(rel.rsplit('/').next().unwrap_or(rel).to_string());
            let (lp, rp) = (local_path(&local_root, rel), rjoin(&remote, rel));
            let res = if o.pull {
                transfer::download_file(api, &rp, &lp, *size, true, *mtime, &pb).await
            } else {
                transfer::upload_file(api, &lp, &rp, true, false, None, &pb).await.map(|_| ())
            };
            if let Err(e) = res {
                pb.abandon();
                return Err(e.context(format!("{verb} of {rel} failed")));
            }
        }
        pb.finish_and_clear();
        for f in &pl.del_files {
            if o.pull {
                std::fs::remove_file(local_path(&local_root, f))?;
            } else {
                api.rm(&rjoin(&remote, f), false).await?;
            }
        }
        for d in &pl.del_dirs {
            if o.pull {
                std::fs::remove_dir_all(local_path(&local_root, d))?;
            } else {
                api.rm(&rjoin(&remote, d), true).await?;
            }
        }
    }

    let prefix = if o.dry_run { "dry run: would " } else { "" };
    println!(
        "{prefix}{verb} {} file(s) ({}), {} unchanged, {} deleted{}",
        pl.transfer.len(),
        human_bytes(total),
        pl.unchanged,
        pl.del_files.len() + pl.del_dirs.len(),
        if pl.newer_dst.is_empty() { String::new() } else { format!(", {} skipped because the destination is newer (--force)", pl.newer_dst.len()) }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("*.pyc", "a.pyc"));
        assert!(!glob_match("*.pyc", "a.py"));
        assert!(glob_match("a?c", "abc"));
        assert!(glob_match("*", ""));
        assert!(glob_match("a*b*c", "aXXbYYc"));
        assert!(!glob_match("a*b*c", "aXXbYY"));
    }

    #[test]
    fn exclusion_rules() {
        let ex = |p: &[&str], r: &str| excluded(&p.iter().map(|s| s.to_string()).collect::<Vec<_>>(), r);
        assert!(ex(&["*.pyc"], "src/x/a.pyc"));
        assert!(ex(&[".git/"], ".git"));
        assert!(ex(&[".git/"], ".git/config"));
        assert!(ex(&[".git"], "sub/.git/HEAD"));
        assert!(!ex(&[".git"], "sub/gitignore"));
        assert!(ex(&["data/raw"], "data/raw/a.bin"));
        assert!(!ex(&["data/raw"], "other/data/raw/a.bin"));
        assert!(!ex(&[], "a"));
    }

    #[test]
    fn comparisons() {
        assert_eq!(compare((10, Some(100)), (10, Some(101))), Cmp::Same);
        assert_eq!(compare((10, Some(100)), (11, Some(100))), Cmp::Differs);
        assert_eq!(compare((10, Some(100)), (10, Some(500))), Cmp::DstNewer);
        assert_eq!(compare((10, Some(500)), (10, Some(100))), Cmp::Differs);
        assert_eq!(compare((10, None), (10, Some(100))), Cmp::Differs);
    }

    #[test]
    fn plans() {
        let mut src = Scan::default();
        let mut dst = Scan::default();
        src.files.insert("a".into(), (1, Some(100)));
        src.files.insert("new".into(), (1, Some(100)));
        src.files.insert("newer-dst".into(), (1, Some(100)));
        dst.files.insert("a".into(), (1, Some(100)));
        dst.files.insert("newer-dst".into(), (1, Some(900)));
        dst.files.insert("gone".into(), (1, Some(1)));
        dst.dirs.insert("olddir".into());
        dst.dirs.insert("olddir/sub".into());
        dst.files.insert("olddir/x".into(), (1, Some(1)));
        let p = plan(&src, &dst, true, false).unwrap();
        assert_eq!(p.unchanged, 1);
        assert_eq!(p.transfer.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["new"]);
        assert_eq!(p.newer_dst, ["newer-dst"]);
        assert_eq!(p.del_dirs, ["olddir"]);
        assert_eq!(p.del_files, ["gone"]); // olddir/x goes away with its directory
        let p = plan(&src, &dst, false, true).unwrap();
        assert_eq!(p.transfer.len(), 2);
        assert!(p.del_files.is_empty() && p.del_dirs.is_empty());
        dst.dirs.insert("new".into());
        assert!(plan(&src, &dst, false, false).is_err());
    }
}
