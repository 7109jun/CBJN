//! Path sandbox: every client-supplied path is a *virtual* path rooted at the server root.
//!
//! Rules:
//! * `..` is rejected outright (no lexical tricks).
//! * Existing paths are canonicalized (symlinks resolved) and must stay inside the root.
//! * New paths resolve through their deepest existing ancestor, which must stay inside the
//!   root. Writing *through* an existing/dangling symlink is refused.

use super::error::{ApiError, ApiResult};
use std::io;
use std::path::{Path, PathBuf};

pub struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    pub fn new(root: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(root)?;
        Ok(Self { root: root.canonicalize()? })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn components(vpath: &str) -> ApiResult<Vec<&str>> {
        if vpath.contains('\0') {
            return Err(ApiError::BadRequest("invalid path".into()));
        }
        let mut out = Vec::new();
        for c in vpath.split('/') {
            match c {
                "" | "." => {}
                ".." => return Err(ApiError::BadRequest("'..' is not allowed in paths".into())),
                other => out.push(other),
            }
        }
        Ok(out)
    }

    fn join(&self, comps: &[&str]) -> PathBuf {
        let mut p = self.root.clone();
        for c in comps {
            p.push(c);
        }
        p
    }

    fn ensure_inside(&self, p: &Path) -> ApiResult<()> {
        if p.starts_with(&self.root) {
            Ok(())
        } else {
            Err(ApiError::Forbidden("path escapes the server root".into()))
        }
    }

    /// Path must exist; symlinks are followed but must end up inside the root.
    pub fn resolve_existing(&self, vpath: &str) -> ApiResult<PathBuf> {
        let p = self.join(&Self::components(vpath)?);
        let c = p.canonicalize()?;
        self.ensure_inside(&c)?;
        Ok(c)
    }

    /// Path must exist (a symlink itself counts); the last component is NOT followed.
    /// Used for delete/move sources so a symlink is handled as a link, not its target.
    pub fn resolve_nofollow(&self, vpath: &str) -> ApiResult<PathBuf> {
        let comps = Self::components(vpath)?;
        let Some((name, parent)) = comps.split_last() else {
            return Ok(self.root.clone());
        };
        let parent_abs = self.join(parent).canonicalize()?;
        self.ensure_inside(&parent_abs)?;
        let p = parent_abs.join(name);
        std::fs::symlink_metadata(&p)?;
        Ok(p)
    }

    /// Path may or may not exist (used for create/write/mkdir/destinations).
    pub fn resolve_new(&self, vpath: &str) -> ApiResult<PathBuf> {
        let comps = Self::components(vpath)?;
        let mut n = comps.len();
        loop {
            let cand = self.join(&comps[..n]);
            match cand.canonicalize() {
                Ok(c) => {
                    self.ensure_inside(&c)?;
                    if n == comps.len() && std::fs::symlink_metadata(&cand)?.file_type().is_symlink() {
                        return Err(ApiError::Forbidden("refusing to write through a symlink".into()));
                    }
                    let mut out = c;
                    for rest in &comps[n..] {
                        out.push(rest);
                    }
                    return Ok(out);
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    // A dangling symlink canonicalizes to NotFound too; don't write through it.
                    if std::fs::symlink_metadata(&cand).is_ok() {
                        return Err(ApiError::Forbidden("refusing to write through a dangling symlink".into()));
                    }
                    if n == 0 {
                        return Err(ApiError::Internal("server root vanished".into()));
                    }
                    n -= 1;
                }
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Absolute path inside the root -> `/virtual/path`.
    pub fn to_virtual(&self, abs: &Path) -> String {
        match abs.strip_prefix(&self.root) {
            Ok(rel) => {
                let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                format!("/{}", parts.join("/"))
            }
            Err(_) => "/".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn setup(tag: &str) -> (PathBuf, Sandbox) {
        let base = std::env::temp_dir().join(format!("cs-sbx-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("root/sub")).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        std::fs::write(base.join("outside/secret.txt"), "x").unwrap();
        std::fs::write(base.join("root/a.txt"), "a").unwrap();
        let sb = Sandbox::new(&base.join("root")).unwrap();
        (base, sb)
    }

    #[test]
    fn rejects_dotdot() {
        let (_b, sb) = setup("dotdot");
        assert!(sb.resolve_existing("/../outside/secret.txt").is_err());
        assert!(sb.resolve_new("/sub/../../x").is_err());
        assert!(sb.resolve_nofollow("..").is_err());
    }

    #[test]
    fn allows_normal_and_new_paths() {
        let (_b, sb) = setup("normal");
        assert!(sb.resolve_existing("/a.txt").is_ok());
        assert!(sb.resolve_existing("a.txt").is_ok());
        assert_eq!(sb.resolve_existing("/").unwrap(), sb.root());
        let n = sb.resolve_new("/sub/deep/er/new.txt").unwrap();
        assert!(n.starts_with(sb.root()));
        assert_eq!(sb.to_virtual(&n), "/sub/deep/er/new.txt");
    }

    #[test]
    fn blocks_symlink_escape() {
        let (b, sb) = setup("symlink");
        symlink(b.join("outside"), b.join("root/evil")).unwrap();
        symlink(b.join("outside/secret.txt"), b.join("root/evil-file")).unwrap();
        assert!(sb.resolve_existing("/evil/secret.txt").is_err());
        assert!(sb.resolve_existing("/evil-file").is_err());
        assert!(sb.resolve_new("/evil/new.txt").is_err());
        assert!(sb.resolve_new("/evil-file").is_err());
        // The link itself can be addressed (to delete it) without touching the target.
        assert!(sb.resolve_nofollow("/evil").is_ok());
    }

    #[test]
    fn blocks_dangling_symlink_write() {
        let (b, sb) = setup("dangling");
        symlink(b.join("outside/not-yet"), b.join("root/dangling")).unwrap();
        assert!(sb.resolve_new("/dangling").is_err());
    }
}
