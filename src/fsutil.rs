//! Path validation shared by the read-only API layer.

use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug)]
pub enum FsError {
    UnsafePath,
    Io(io::Error),
    Json(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsafePath => write!(f, "path outside the allowed folder"),
            Self::Io(e) => write!(f, "{e}"),
            Self::Json(e) => write!(f, "{e}"),
            Self::Invalid(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for FsError {}

impl From<io::Error> for FsError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for FsError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

/// A single path segment used as a course or lesson id.
pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 200
        && !s.chars().any(|c| {
            matches!(
                c,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'
            )
        })
}

/// Reject absolute paths, Windows roots and any `..` segment in a client path.
pub fn check_rel(s: &str) -> Result<(), FsError> {
    let r = s.replace('\\', "/");
    if r.starts_with('/') || s.contains(':') || Path::new(&r).is_absolute() {
        return Err(FsError::UnsafePath);
    }
    if Path::new(&r).components().any(|c| {
        matches!(
            c,
            Component::Prefix(_) | Component::RootDir | Component::ParentDir
        )
    }) || r.split('/').any(|seg| seg == "..")
    {
        return Err(FsError::UnsafePath);
    }
    Ok(())
}

/// Resolve `rel` under `root`, following symlinks as far as the path exists.
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, FsError> {
    check_rel(rel)?;
    let joined = root.join(rel.replace('\\', "/"));
    let canon_root = root.canonicalize()?;
    let canon = canonicalize_existing(&joined)?;
    if !canon.starts_with(&canon_root) {
        return Err(FsError::UnsafePath);
    }
    Ok(canon)
}

/// Canonicalize the longest existing prefix, then re-append the missing tail.
fn canonicalize_existing(path: &Path) -> Result<PathBuf, FsError> {
    if let Ok(p) = path.canonicalize() {
        return Ok(p);
    }
    let mut cur = path.to_path_buf();
    let mut tail = Vec::new();
    while !cur.exists() {
        let Some(name) = cur.file_name() else {
            return Err(FsError::Invalid("path does not exist".into()));
        };
        tail.push(name.to_os_string());
        if !cur.pop() {
            return Err(FsError::Invalid("path does not exist".into()));
        }
    }
    let mut out = cur.canonicalize()?;
    for part in tail.iter().rev() {
        out.push(part);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_names() {
        for s in ["GDGE", "0001-intro", "a.b"] {
            assert!(valid_name(s), "{s}");
        }
        for s in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "C:x",
            "a*b",
            "a:b",
            "a?b",
            "a\0b",
            &"x".repeat(201),
        ] {
            assert!(!valid_name(s), "{s}");
        }
    }

    #[test]
    fn traversal_rejected() {
        for s in [
            "../x",
            "a/../b",
            "a\\..\\b",
            "C:/x",
            "C:x",
            "/x",
            "\\\\server\\share",
            "x:",
        ] {
            assert!(check_rel(s).is_err(), "{s}");
        }
        assert!(check_rel("study/lessons/0001-intro").is_ok());
    }

    #[test]
    fn symlink_escape() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "x").unwrap();
        let link = root.path().join("link");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(outside.path(), &link);
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(outside.path(), &link);
        // Creating symlinks needs Developer Mode on Windows; skip there.
        if linked.is_err() {
            return;
        }
        assert!(safe_join(root.path(), "link/secret.txt").is_err());
        assert!(safe_join(root.path(), "link").is_err());
        assert!(safe_join(root.path(), "study/course.json").is_ok());
    }
}
