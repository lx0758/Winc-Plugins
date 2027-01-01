//! Local filesystem helpers with containment and safe replacement semantics.

use crate::error::{AppError, Result};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// Generate a unique sibling path in the same directory as `target`.
pub fn unique_sibling(target: &Path, tag: &str) -> PathBuf {
    let name = target
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let short: String = name.chars().take(40).collect();
    let suffix = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(".{short}.{tag}-{}-{suffix}", std::process::id());
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(temp_name),
        _ => PathBuf::from(temp_name),
    }
}

fn remove_file_if_exists(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Move `prepared` onto `target`, preserving the existing target on failure.
/// `prepared` is consumed/cleaned up on both success and failure.
pub fn atomic_replace_prepared(target: &Path, prepared: &Path) -> Result<()> {
    match fs::symlink_metadata(target) {
        Ok(meta) => {
            if meta.file_type().is_dir() && !meta.file_type().is_symlink() {
                remove_file_if_exists(prepared);
                return Err(AppError::new(format!(
                    "refusing to replace directory with a file/link: {}",
                    target.display()
                )));
            }
            let backup = unique_sibling(target, "bak");
            if let Err(err) = fs::rename(target, &backup) {
                remove_file_if_exists(prepared);
                return Err(err.into());
            }
            match fs::rename(prepared, target) {
                Ok(()) => {
                    remove_file_if_exists(&backup);
                    Ok(())
                }
                Err(err) => {
                    // Best effort restore of the original target.
                    let _ = fs::rename(&backup, target);
                    remove_file_if_exists(prepared);
                    Err(err.into())
                }
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            match fs::rename(prepared, target) {
                Ok(()) => Ok(()),
                Err(err) => {
                    remove_file_if_exists(prepared);
                    Err(err.into())
                }
            }
        }
        Err(err) => {
            remove_file_if_exists(prepared);
            Err(err.into())
        }
    }
}

/// Atomically write `data` to `target` without following a symlink at `target`.
pub fn atomic_write(target: &Path, data: &[u8]) -> Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| AppError::new("target has no parent directory"))?;
    fs::create_dir_all(parent)?;
    let existing_permissions = match fs::symlink_metadata(target) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(AppError::new(format!(
                "refusing to write through local symlink: {}",
                target.display()
            )));
        }
        Ok(meta) if meta.is_dir() => {
            return Err(AppError::new(format!(
                "refusing to overwrite local directory with a file: {}",
                target.display()
            )));
        }
        Ok(meta) => Some(meta.permissions()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    let temp = unique_sibling(target, "tmp");
    let write_result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(data)?;
        file.sync_all()?;
        if let Some(perms) = existing_permissions {
            let _ = fs::set_permissions(&temp, perms);
        }
        Ok(())
    })();
    if let Err(err) = write_result {
        remove_file_if_exists(&temp);
        return Err(err.into());
    }
    atomic_replace_prepared(target, &temp)
}

/// Atomically create or replace `link` with a symlink to `target`.
pub fn create_symlink_atomic(target: &str, link: &Path) -> Result<()> {
    let parent = link
        .parent()
        .ok_or_else(|| AppError::new("symlink has no parent directory"))?;
    fs::create_dir_all(parent)?;
    let temp = unique_sibling(link, "lnk");
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(target, &temp).map_err(AppError::from);
    #[cfg(windows)]
    let result = match std::os::windows::fs::symlink_file(target, &temp) {
        Ok(()) => Ok(()),
        Err(file_err) => {
            std::os::windows::fs::symlink_dir(target, &temp).map_err(|_| AppError::from(file_err))
        }
    };
    #[cfg(not(any(unix, windows)))]
    let result: Result<()> = Err(AppError::new("symbolic links are not supported"));
    if let Err(err) = result {
        remove_file_if_exists(&temp);
        return Err(err);
    }
    atomic_replace_prepared(link, &temp)
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Validate that a relative symlink target from `link_parent` stays inside
/// `root`, returning the resolved local path for diagnostics.
pub fn validate_symlink_target(root: &Path, link_parent: &Path, target: &str) -> Result<PathBuf> {
    if target.is_empty()
        || target.chars().any(|c| c.is_control())
        || Path::new(target).is_absolute()
        || target.starts_with('/')
        || target.starts_with('\\')
        || {
            let bytes = target.as_bytes();
            bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        }
    {
        return Err(AppError::new(format!(
            "refusing unsafe symlink target '{target}'"
        )));
    }
    let root = fs::canonicalize(root).unwrap_or_else(|_| lexical_normalize(root));
    let parent = fs::canonicalize(link_parent).unwrap_or_else(|_| lexical_normalize(link_parent));
    if !parent.starts_with(&root) {
        return Err(AppError::new(format!(
            "symlink parent is outside the allowed root: {}",
            link_parent.display()
        )));
    }
    let mut resolved = parent;
    for comp in Path::new(target).components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(part) => resolved.push(part),
            Component::ParentDir => {
                if !resolved.pop() {
                    return Err(AppError::new(format!(
                        "symlink target escapes the allowed root: {target}"
                    )));
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(AppError::new(format!(
                    "refusing absolute symlink target: {target}"
                )));
            }
        }
    }
    if !resolved.starts_with(&root) {
        return Err(AppError::new(format!(
            "symlink target escapes the allowed root: {target}"
        )));
    }
    Ok(resolved)
}

/// Write a local file when its canonical parent is under one of `roots`.
pub fn write_local_file_with_roots(target: &Path, data: &[u8], roots: &[PathBuf]) -> Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| AppError::new("target has no parent directory"))?;
    fs::create_dir_all(parent)?;
    let canon_parent = fs::canonicalize(parent)?;
    let allowed = roots.iter().any(|root| {
        fs::canonicalize(root)
            .map(|canon_root| canon_parent == canon_root || canon_parent.starts_with(&canon_root))
            .unwrap_or(false)
    });
    if !allowed {
        return Err(AppError::new(format!(
            "refusing to write local file outside workspace/cache roots: {}",
            target.display()
        )));
    }
    let file_name = target
        .file_name()
        .ok_or_else(|| AppError::new("target has no file name"))?;
    atomic_write(&canon_parent.join(file_name), data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symlink_target_is_checked_against_root() {
        let root = std::env::temp_dir().join(format!("winc-fsutil-{}", std::process::id()));
        fs::create_dir_all(root.join("a/b")).unwrap();
        let parent = root.join("a/b");
        assert!(validate_symlink_target(&root, &parent, "../c").is_ok());
        assert!(validate_symlink_target(&root, &parent, "../../outside").is_ok());
        assert!(validate_symlink_target(&root, &parent, "../../../outside").is_err());
        assert!(validate_symlink_target(&root, &parent, "/etc/passwd").is_err());
        assert!(validate_symlink_target(&root, &parent, "C:/Windows").is_err());
        assert!(validate_symlink_target(&root, &parent, "bad\nname").is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn atomic_write_preserves_existing_on_bad_target() {
        let root = std::env::temp_dir().join(format!("winc-fsutil-w-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let target = root.join("file.txt");
        fs::write(&target, b"old").unwrap();
        atomic_write(&target, b"new").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        let dir = root.join("dir");
        fs::create_dir_all(&dir).unwrap();
        assert!(atomic_write(&dir, b"x").is_err());
        assert!(dir.is_dir());
        let _ = fs::remove_dir_all(root);
    }
}
