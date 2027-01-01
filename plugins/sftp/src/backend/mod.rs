//! Unified remote backend abstraction for SFTP, FTP/FTPS and the local filesystem.

use crate::config::Protocol;
use crate::error::{AppError, Result};
pub mod ftp;
pub mod local;
pub mod sftp;

use async_trait::async_trait;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub kind: FileKind,
    pub size: u64,
    pub mtime: Option<SystemTime>,
    pub mode: Option<u32>,
}

/// Callback used by backends when interactive input is required during connect
/// (password, passphrase, keyboard-interactive prompts).
#[async_trait]
pub trait Prompter: Send + Sync {
    async fn ask(&self, title: &str, placeholder: &str, password: bool) -> Option<String>;

    /// Ask the user to confirm an action (e.g. trusting an unknown SSH host key).
    async fn confirm(&self, _title: &str, _message: &str, _yes: &str, _no: &str) -> bool {
        false
    }

    /// Whether interactive prompts are currently permitted.
    fn allows_prompt(&self) -> bool {
        false
    }

    /// Record a security-relevant message in the plugin log.
    fn log(&self, _message: &str) {}
}

#[async_trait]
pub trait RemoteBackend: Send + Sync {
    fn protocol(&self) -> Protocol;

    async fn list(&self, dir: &str) -> Result<Vec<FileEntry>>;
    async fn lstat(&self, path: &str) -> Result<FileEntry>;
    async fn read(&self, path: &str) -> Result<Vec<u8>>;
    async fn write(&self, path: &str, data: &[u8]) -> Result<()>;
    async fn mkdir(&self, path: &str) -> Result<()>;
    async fn remove_file(&self, path: &str) -> Result<()>;
    async fn remove_dir(&self, path: &str) -> Result<()>;
    async fn rename(&self, from: &str, to: &str) -> Result<()>;
    /// Try to replace `to` with `from` atomically. `Ok(true)` means done and
    /// `Ok(false)` means the engine must fall back to remove + rename.
    async fn rename_atomic(&self, from: &str, to: &str) -> Result<bool>;
    async fn chmod(&self, path: &str, mode: u32) -> Result<()>;
    async fn set_times(&self, path: &str, atime: SystemTime, mtime: SystemTime) -> Result<()>;
    async fn readlink(&self, path: &str) -> Result<String>;
    async fn symlink(&self, target: &str, link: &str) -> Result<()>;
    fn supports_symlink(&self) -> bool {
        true
    }
    async fn disconnect(&self) {}

    async fn ensure_dir(&self, path: &str) -> Result<()> {
        ensure_dir_impl(self, path).await
    }
}

/// Create all missing parent directories of `path`.
pub async fn ensure_dir_impl<B: RemoteBackend + ?Sized>(backend: &B, path: &str) -> Result<()> {
    let path = crate::path::remote_normalize(path);
    if path.is_empty() || path == "." || path == "/" {
        return Ok(());
    }
    match backend.lstat(&path).await {
        Ok(entry) if entry.kind == FileKind::Dir => return Ok(()),
        Ok(_) => {
            return Err(AppError::new(format!(
                "cannot create directory because a file exists at: {path}"
            )));
        }
        Err(_) => {}
    }
    let mut chain = Vec::new();
    let mut current = path.clone();
    loop {
        let parent = crate::path::remote_parent(&current);
        if parent == current || parent.is_empty() || parent == "." {
            break;
        }
        chain.push(parent.clone());
        if parent == "/" {
            break;
        }
        current = parent;
    }
    for dir in chain.into_iter().rev() {
        if dir == "/" || dir == "." {
            continue;
        }
        if let Ok(entry) = backend.lstat(&dir).await {
            if entry.kind == FileKind::Dir {
                continue;
            }
            return Err(AppError::new(format!(
                "{dir} exists and is not a directory"
            )));
        }
        match backend.mkdir(&dir).await {
            Ok(()) => {}
            Err(err) => {
                if let Ok(entry) = backend.lstat(&dir).await
                    && entry.kind == FileKind::Dir
                {
                    continue;
                }
                return Err(err);
            }
        }
    }
    match backend.mkdir(&path).await {
        Ok(()) => Ok(()),
        Err(err) => {
            if let Ok(entry) = backend.lstat(&path).await
                && entry.kind == FileKind::Dir
            {
                return Ok(());
            }
            Err(err)
        }
    }
}
