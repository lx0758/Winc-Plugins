//! Local filesystem backend for the VS Code compatible `protocol: "local"`.

use super::{FileEntry, FileKind, RemoteBackend};
use crate::config::Protocol;
use crate::error::{AppError, Result};
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct LocalBackend {
    // Reserved for future base path resolution.
    _private: (),
}

impl LocalBackend {
    pub fn new() -> Self {
        Self { _private: () }
    }

    fn path_of(&self, path: &str) -> PathBuf {
        PathBuf::from(path)
    }
}

impl Default for LocalBackend {
    fn default() -> Self {
        Self::new()
    }
}

fn kind_of(metadata: &std::fs::Metadata) -> FileKind {
    let ft = metadata.file_type();
    if ft.is_dir() {
        FileKind::Dir
    } else if ft.is_symlink() {
        FileKind::Symlink
    } else if ft.is_file() {
        FileKind::File
    } else {
        FileKind::Other
    }
}

fn entry_of(path: &Path, name: String, metadata: &std::fs::Metadata) -> FileEntry {
    FileEntry {
        name,
        path: path.to_string_lossy().into_owned(),
        kind: kind_of(metadata),
        size: metadata.len(),
        mtime: metadata.modified().ok(),
        mode: mode_of(metadata),
    }
}

#[cfg(unix)]
fn mode_of(metadata: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn mode_of(_metadata: &std::fs::Metadata) -> Option<u32> {
    None
}

#[async_trait]
impl RemoteBackend for LocalBackend {
    fn protocol(&self) -> Protocol {
        Protocol::Local
    }

    async fn list(&self, dir: &str) -> Result<Vec<FileEntry>> {
        let dir_path = self.path_of(dir);
        let mut entries = Vec::new();
        let read = std::fs::read_dir(&dir_path)?;
        for item in read {
            let item = item?;
            let name = item.file_name().to_string_lossy().into_owned();
            let path = item.path();
            let metadata = std::fs::symlink_metadata(&path)?;
            entries.push(entry_of(&path, name, &metadata));
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    async fn lstat(&self, path: &str) -> Result<FileEntry> {
        let path_buf = self.path_of(path);
        let metadata = std::fs::symlink_metadata(&path_buf)?;
        let name = path_buf
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_owned());
        Ok(entry_of(&path_buf, name, &metadata))
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>> {
        let path = self.path_of(path);
        let data = tokio::task::spawn_blocking(move || std::fs::read(path))
            .await
            .map_err(|e| AppError::new(format!("read task failed: {e}")))??;
        Ok(data)
    }

    async fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        let path = self.path_of(path);
        let data = data.to_vec();
        tokio::task::spawn_blocking(move || std::fs::write(path, data))
            .await
            .map_err(|e| AppError::new(format!("write task failed: {e}")))??;
        Ok(())
    }

    async fn mkdir(&self, path: &str) -> Result<()> {
        let path = self.path_of(path);
        std::fs::create_dir(&path)?;
        Ok(())
    }

    async fn remove_file(&self, path: &str) -> Result<()> {
        let path = self.path_of(path);
        std::fs::remove_file(&path)?;
        Ok(())
    }

    async fn remove_dir(&self, path: &str) -> Result<()> {
        let path = self.path_of(path);
        std::fs::remove_dir(&path)?;
        Ok(())
    }

    async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let from = self.path_of(from);
        let to = self.path_of(to);
        std::fs::rename(&from, &to)?;
        Ok(())
    }

    async fn rename_atomic(&self, from: &str, to: &str) -> Result<bool> {
        let from = self.path_of(from);
        let to = self.path_of(to);
        crate::fsutil::atomic_replace_prepared(&to, &from)?;
        Ok(true)
    }

    async fn chmod(&self, path: &str, mode: u32) -> Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = self.path_of(path);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))?;
        }
        #[cfg(not(unix))]
        {
            let _ = (path, mode);
        }
        Ok(())
    }

    async fn set_times(&self, path: &str, atime: SystemTime, mtime: SystemTime) -> Result<()> {
        let path = self.path_of(path);
        let file = std::fs::OpenOptions::new().write(true).open(&path)?;
        let times = std::fs::FileTimes::new()
            .set_accessed(atime)
            .set_modified(mtime);
        file.set_times(times)?;
        Ok(())
    }

    async fn readlink(&self, path: &str) -> Result<String> {
        let path = self.path_of(path);
        ok_string(std::fs::read_link(&path)?)
    }

    async fn symlink(&self, target: &str, link: &str) -> Result<()> {
        let target = self.path_of(target);
        let link = self.path_of(link);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, &link)?;
        }
        #[cfg(windows)]
        {
            if std::os::windows::fs::symlink_file(&target, &link).is_err() {
                std::os::windows::fs::symlink_dir(&target, &link)?;
            }
        }
        Ok(())
    }
}

fn ok_string(path: PathBuf) -> Result<String> {
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rename_atomic_replaces_existing_file() {
        let dir = std::env::temp_dir().join(format!("winc-local-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let from = dir.join("from.tmp");
        let to = dir.join("to.txt");
        std::fs::write(&from, b"new").unwrap();
        std::fs::write(&to, b"old").unwrap();
        let backend = LocalBackend::new();
        backend
            .rename_atomic(from.to_str().unwrap(), to.to_str().unwrap())
            .await
            .unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        assert!(!from.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
