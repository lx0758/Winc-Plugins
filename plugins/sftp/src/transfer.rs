//! Transfer engine: upload/download, sync, save auto-upload, watcher actions.

use crate::backend::{FileEntry, FileKind, RemoteBackend};
use crate::config::{
    Config, DownloadOnOpen, IgnoreRules, Protocol, SyncOptions, adjust_remote_mtime,
};
use crate::error::{AppError, Result};
use crate::path::{WsPath, normalize_context, remote_join, remote_name, to_posix_rel};
use crate::state::{AppState, DEFAULT_PAGE_SIZE, unix_now};
use crate::wapi;
use futures::stream;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone)]
pub struct TransferContext {
    pub state: Arc<AppState>,
    pub workspace: WsPath,
    pub cfg: Config,
    pub base: WsPath,
    pub remote_root: String,
    pub ignore: IgnoreRules,
    pub generation: u64,
    pub allow_prompt: bool,
}

impl TransferContext {
    pub fn cancelled(&self) -> bool {
        self.state.is_cancelled(self.generation)
    }

    pub fn remote_path(&self, rel: &str) -> String {
        remote_join(&self.remote_root, rel)
    }

    pub fn is_ignored(&self, rel: &str, is_dir: bool) -> bool {
        self.ignore.is_ignored(rel.trim_start_matches('/'), is_dir)
    }
}

pub fn begin_op(state: &Arc<AppState>, label: &str) {
    let localized = match label {
        "upload" | "upload project" | "git changes" => state.msg("上传中", "uploading"),
        "download" | "download project" => state.msg("下载中", "downloading"),
        "sync" => state.msg("同步中", "syncing"),
        "delete" => state.msg("删除中", "deleting"),
        other => other.to_owned(),
    };
    {
        let mut transfer = state.transfer.lock().unwrap();
        transfer.active += 1;
        transfer.label = localized;
    }
    state.update_status();
}

pub fn end_op(state: &Arc<AppState>, done: u64, failed: u64) {
    {
        let mut transfer = state.transfer.lock().unwrap();
        transfer.active = transfer.active.saturating_sub(1);
        transfer.last_done = done;
        transfer.last_failed = failed;
        if transfer.active == 0 {
            transfer.label.clear();
        }
    }
    state.update_status();
}

/// Resolve the config entry that owns an absolute workspace path.
pub async fn config_for_path(state: &Arc<AppState>, path: &WsPath) -> Result<(usize, Config)> {
    let loaded = state
        .load_config(false)
        .await?
        .ok_or_else(|| AppError::new("SFTP configuration not found (.winc/sftp.json)"))?;
    let workspace = state
        .workspace()
        .ok_or_else(|| AppError::new("no workspace folder is open"))?;
    let rel_under_ws = path.strip_root(&workspace);
    match rel_under_ws {
        Some(rel) => {
            let idx = loaded.set.pick_entry(&rel).ok_or_else(|| {
                let contexts: Vec<String> = loaded
                    .set
                    .entries
                    .iter()
                    .map(|entry| {
                        let ctx = crate::path::normalize_context(&entry.context);
                        if ctx.is_empty() { ".".to_owned() } else { ctx }
                    })
                    .collect();
                AppError::new(format!(
                    "no configuration context matches '{rel}' (configured contexts: {})",
                    contexts.join(", ")
                ))
            })?;
            let cfg = loaded.set.resolve_entry(idx)?;
            Ok((idx, cfg))
        }
        None => {
            // Maps to the first entry only for files outside the workspace chosen
            // explicitly (e.g. dropped files); regular actions always pass a path
            // inside the workspace.
            let cfg = loaded.set.resolve_entry(0)?;
            Ok((0, cfg))
        }
    }
}

/// Build the transfer context for one workspace file path.
pub async fn context_for_path(
    state: &Arc<AppState>,
    path: &WsPath,
    allow_prompt: bool,
) -> Result<TransferContext> {
    let (_index, cfg) = config_for_path(state, path).await?;
    let workspace = state
        .workspace()
        .ok_or_else(|| AppError::new("no workspace folder is open"))?;
    context_from_cfg(state, workspace, cfg, allow_prompt).await
}

pub async fn context_for_entry(
    state: &Arc<AppState>,
    entry_index: usize,
    allow_prompt: bool,
) -> Result<TransferContext> {
    let loaded = state
        .load_config(false)
        .await?
        .ok_or_else(|| AppError::new("SFTP configuration not found (.winc/sftp.json)"))?;
    let workspace = state
        .workspace()
        .ok_or_else(|| AppError::new("no workspace folder is open"))?;
    let cfg = loaded.set.resolve_entry(entry_index)?;
    context_from_cfg(state, workspace, cfg, allow_prompt).await
}

pub async fn context_from_cfg(
    state: &Arc<AppState>,
    workspace: WsPath,
    cfg: Config,
    allow_prompt: bool,
) -> Result<TransferContext> {
    let base = state.context_base(&workspace, &cfg);
    let remote_root = state.remote_root(&workspace, &cfg);
    let ignore = state.ignore_rules_for(&workspace, &cfg).await?;
    let generation = state.current_cancel_generation();
    Ok(TransferContext {
        state: state.clone(),
        workspace,
        cfg,
        base,
        remote_root,
        ignore,
        generation,
        allow_prompt,
    })
}

/// Relative path under the context base (for a file inside the workspace).
fn rel_under_base(ctx: &TransferContext, path: &WsPath) -> Result<String> {
    if let Some(rel) = path.strip_root(&ctx.base) {
        // Empty means the path is the context root itself: keep "." so that
        // its contents map to the configured remotePath instead of a
        // "<basename>/..." subdirectory.
        return Ok(to_posix_rel(&rel));
    }
    // Fall back to the file name (e.g. picked file outside the workspace).
    match path {
        WsPath::Local(p) => std::path::Path::new(p)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| AppError::new("path has no file name")),
        WsPath::Remote { path, .. } => Ok(remote_name(path)),
    }
}

fn local_metadata(path: &WsPath) -> Option<std::fs::Metadata> {
    match path {
        WsPath::Local(p) => std::fs::symlink_metadata(p).ok(),
        WsPath::Remote { .. } => None,
    }
}

#[cfg(unix)]
fn mode_from_meta(meta: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(meta.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn mode_from_meta(_meta: &std::fs::Metadata) -> Option<u32> {
    None
}

fn kind_from_meta(meta: &std::fs::Metadata) -> FileKind {
    let ft = meta.file_type();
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

fn path_identity(path: &WsPath) -> String {
    path.identity()
}

async fn ensure_local_parent(path: &WsPath) -> Result<()> {
    if let WsPath::Local(p) = path {
        if let Some(parent) = Path::new(p).parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }
    Ok(())
}

pub async fn set_local_times(path: &Path, mtime: SystemTime) -> Result<()> {
    let file = std::fs::OpenOptions::new().write(true).open(path)?;
    let times = std::fs::FileTimes::new().set_modified(mtime);
    file.set_times(times)?;
    Ok(())
}

/// Write bytes to the remote target honoring temp file, chmod and mtime options.
pub async fn write_remote_file(
    ctx: &TransferContext,
    backend: &Arc<dyn RemoteBackend>,
    target: &str,
    data: &[u8],
    source_mode: Option<u32>,
    source_mtime: Option<SystemTime>,
) -> Result<()> {
    let existing = backend.lstat(target).await.ok();
    let exists = existing.is_some();
    let existing_mode = existing.as_ref().and_then(|e| e.mode);
    let preserve = ctx.cfg.protocol == Protocol::Sftp
        && ctx.cfg.file_perm.is_none()
        && !matches!(source_mode, Some(_));
    let mode = ctx
        .cfg
        .file_perm
        .or_else(|| preserve.then_some(existing_mode).flatten())
        .or(source_mode);

    if ctx.cfg.use_temp_file {
        let temp = format!("{target}.new");
        let result: Result<()> = async {
            backend.write(&temp, data).await?;
            if let Some(mode) = mode {
                if let Err(err) = backend.chmod(&temp, mode).await {
                    ctx.state
                        .debug_log(format!("chmod failed for {temp}: {err}"));
                }
            }
            if let Some(mtime) = source_mtime {
                if let Err(err) = backend.set_times(&temp, mtime, mtime).await {
                    ctx.state
                        .debug_log(format!("set times failed for {temp}: {err}"));
                }
            }
            if ctx.cfg.open_ssh
                && ctx.cfg.protocol == Protocol::Sftp
                && backend.rename_atomic(&temp, target).await?
            {
                return Ok(());
            }
            if exists {
                let _ = backend.remove_file(target).await;
            }
            backend.rename(&temp, target).await
        }
        .await;
        if result.is_err() {
            let _ = backend.remove_file(&temp).await;
        }
        return result;
    }

    backend.write(target, data).await?;
    if let Some(mode) = mode {
        if let Err(err) = backend.chmod(target, mode).await {
            ctx.state
                .debug_log(format!("chmod failed for {target}: {err}"));
        }
    }
    if let Some(mtime) = source_mtime {
        if let Err(err) = backend.set_times(target, mtime, mtime).await {
            ctx.state
                .debug_log(format!("set times failed for {target}: {err}"));
        }
    }
    Ok(())
}

/// Upload one local workspace file to the remote context.
async fn upload_file_at(
    ctx: &TransferContext,
    backend: &Arc<dyn RemoteBackend>,
    path: &WsPath,
    rel: &str,
    force: bool,
) -> Result<()> {
    if ctx.cancelled() {
        return Err(AppError::new("cancelled"));
    }
    if !force && ctx.is_ignored(rel, false) {
        return Ok(());
    }
    let host = ctx.state.require_host()?;
    let data = wapi::read_file(&host, path, true).await?;
    let meta = local_metadata(path);
    let source_mode = meta.as_ref().and_then(mode_from_meta);
    let mtime = meta.as_ref().and_then(|m| m.modified().ok());
    let target = ctx.remote_path(rel);
    let bytes = data.len();
    if let Some(parent) = target.rsplit_once('/').map(|(p, _)| p.to_string()) {
        if !parent.is_empty() {
            backend.ensure_dir(&parent).await?;
        }
    }
    write_remote_file(ctx, backend, &target, &data, source_mode, mtime).await?;
    let local_rel = local_log_path(ctx, path);
    ctx.state
        .debug_log(format!("uploaded {local_rel} -> {target} ({bytes} bytes)"));
    Ok(())
}

/// Upload a local directory (only supported when the workspace is local).
async fn upload_dir_recursive(
    ctx: &TransferContext,
    backend: &Arc<dyn RemoteBackend>,
    local_dir: &Path,
    remote_dir: &str,
    rel_dir: &str,
    force: bool,
    stats: &mut (u64, u64),
    concurrency: usize,
) -> Result<()> {
    backend.ensure_dir(remote_dir).await?;
    if let Some(dir_perm) = ctx.cfg.dir_perm {
        if let Err(err) = backend.chmod(remote_dir, dir_perm).await {
            ctx.state
                .debug_log(format!("chmod dir failed for {remote_dir}: {err}"));
        }
    }
    let mut files: Vec<(PathBuf, String)> = Vec::new();
    let mut subdirs: Vec<(PathBuf, String, String)> = Vec::new();
    let mut symlinks: Vec<(PathBuf, String)> = Vec::new();
    collect_local_tree(local_dir, rel_dir, &mut files, &mut subdirs, &mut symlinks)?;

    for (local_dir, rel, _remote) in &subdirs {
        if ctx.is_ignored(rel, true) {
            continue;
        }
        let remote = ctx.remote_path(rel);
        backend.ensure_dir(&remote).await?;
        if let Some(dir_perm) = ctx.cfg.dir_perm {
            let _ = backend.chmod(&remote, dir_perm).await;
        }
        let _ = local_dir;
    }
    for (local, rel) in files {
        if ctx.is_ignored(&rel, false) {
            continue;
        }
        if ctx.cancelled() {
            return Err(AppError::new("cancelled"));
        }
        let ws_path = WsPath::Local(local.to_string_lossy().into_owned());
        let target = ctx.remote_path(&rel);
        let result = upload_file_at_with_target(ctx, backend, &ws_path, &rel, &target, force).await;
        match result {
            Ok(()) => stats.0 += 1,
            Err(err) => {
                stats.1 += 1;
                ctx.state
                    .log("error", format!("upload {rel} failed: {err}"));
            }
        }
    }
    for (local, rel) in symlinks {
        if ctx.is_ignored(&rel, false) {
            continue;
        }
        if !backend.supports_symlink() {
            ctx.state.debug_log(format!(
                "skip symlink {rel}: protocol does not support symlinks"
            ));
            continue;
        }
        let target = ctx.remote_path(&rel);
        match std::fs::read_link(&local) {
            Ok(link_target) => {
                let link_target = link_target.to_string_lossy().into_owned();
                match backend.symlink(&link_target, &target).await {
                    Ok(()) => {
                        stats.0 += 1;
                        let local_ws = WsPath::Local(local.to_string_lossy().into_owned());
                        let local_rel = local_log_path(ctx, &local_ws);
                        ctx.state
                            .debug_log(format!("symlink {local_rel} -> {link_target}"));
                    }
                    Err(err) => {
                        // Ignore already-existing links like the original implementation.
                        ctx.state.debug_log(format!("symlink {rel} failed: {err}"));
                    }
                }
            }
            Err(err) => {
                stats.1 += 1;
                ctx.state
                    .log("error", format!("readlink {rel} failed: {err}"));
            }
        }
    }
    let _ = (concurrency, stream::empty::<()>());
    Ok(())
}

fn collect_local_tree(
    local_dir: &Path,
    rel_dir: &str,
    files: &mut Vec<(PathBuf, String)>,
    dirs: &mut Vec<(PathBuf, String, String)>,
    symlinks: &mut Vec<(PathBuf, String)>,
) -> Result<()> {
    let read = std::fs::read_dir(local_dir)?;
    for entry in read {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let rel = if rel_dir.is_empty() || rel_dir == "." {
            name.clone()
        } else {
            format!("{rel_dir}/{name}")
        };
        let meta = std::fs::symlink_metadata(&path)?;
        match kind_from_meta(&meta) {
            FileKind::Dir => {
                dirs.push((path.clone(), rel.clone(), String::new()));
                collect_local_tree(&path, &rel, files, dirs, symlinks)?;
            }
            FileKind::Symlink => symlinks.push((path, rel)),
            FileKind::File => files.push((path, rel)),
            FileKind::Other => {}
        }
    }
    Ok(())
}

async fn upload_file_at_with_target(
    ctx: &TransferContext,
    backend: &Arc<dyn RemoteBackend>,
    path: &WsPath,
    rel: &str,
    target: &str,
    force: bool,
) -> Result<()> {
    if !force && ctx.is_ignored(rel, false) {
        return Ok(());
    }
    let host = ctx.state.require_host()?;
    let data = wapi::read_file(&host, path, true).await?;
    let meta = local_metadata(path);
    let source_mode = meta.as_ref().and_then(mode_from_meta);
    let mtime = meta.as_ref().and_then(|m| m.modified().ok());
    let bytes = data.len();
    if let Some(parent) = target.rsplit_once('/').map(|(p, _)| p.to_string()) {
        if !parent.is_empty() {
            backend.ensure_dir(&parent).await?;
        }
    }
    write_remote_file(ctx, backend, target, &data, source_mode, mtime).await?;
    let local_rel = local_log_path(ctx, path);
    ctx.state
        .debug_log(format!("uploaded {local_rel} -> {target} ({bytes} bytes)"));
    Ok(())
}

/// High level upload for one path (file or local directory).
pub async fn upload_path(
    state: &Arc<AppState>,
    path: &WsPath,
    force: bool,
    allow_prompt: bool,
    quiet: bool,
) -> Result<(u64, u64)> {
    let ctx = context_for_path(state, path, allow_prompt).await?;
    if ctx.cfg.protocol == Protocol::Local && !force {
        // still permit uploads to local backend
    }
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let rel = rel_under_base(&ctx, path)?;
    let meta = local_metadata(path);
    let is_dir = meta.as_ref().is_some_and(|m| m.kind_from_meta_is_dir());
    let mut stats = (0u64, 0u64);
    if is_dir {
        let local_dir = match path {
            WsPath::Local(p) => PathBuf::from(p),
            WsPath::Remote { .. } => {
                return Err(AppError::new(
                    "folder upload is not supported in Winc SSH remote workspaces",
                ));
            }
        };
        let remote_dir = if rel == "." {
            ctx.remote_root.clone()
        } else {
            ctx.remote_path(&rel)
        };
        upload_dir_recursive(
            &ctx,
            &backend,
            &local_dir,
            &remote_dir,
            &rel,
            force,
            &mut stats,
            ctx.cfg.effective_concurrency(),
        )
        .await?;
    } else {
        match upload_file_at(&ctx, &backend, path, &rel, force).await {
            Ok(()) => stats.0 += 1,
            Err(err) => {
                if !quiet {
                    return Err(err);
                }
                stats.1 += 1;
                state.log("error", format!("upload {rel} failed: {err}"));
            }
        }
    }
    let local_rel = local_log_path(&ctx, path);
    state.debug_log(format!(
        "upload {local_rel}: {} ok, {} failed",
        stats.0, stats.1
    ));
    Ok(stats)
}

trait KindMetaExt {
    fn kind_from_meta_is_dir(&self) -> bool;
}
impl KindMetaExt for std::fs::Metadata {
    fn kind_from_meta_is_dir(&self) -> bool {
        self.file_type().is_dir()
    }
}

/// Local path for logs: prefer the path relative to the workspace (so multi-context
/// folders keep their directory prefix, e.g. `0.debian/config.sh`), then relative to
/// the context base, falling back to the full display path.
fn local_log_path(ctx: &TransferContext, path: &WsPath) -> String {
    if let Some(workspace) = ctx.state.workspace()
        && let Some(rel) = path.strip_root(&workspace)
    {
        return if rel.is_empty() { ".".to_owned() } else { rel };
    }
    if let Some(rel) = path.strip_root(&ctx.base) {
        return if rel.is_empty() { ".".to_owned() } else { rel };
    }
    path.display()
}

/// Download a single remote file to the local workspace path.
pub async fn download_file_to(
    ctx: &TransferContext,
    backend: &Arc<dyn RemoteBackend>,
    remote_rel: &str,
    local_path: &WsPath,
    force_overwrite: bool,
) -> Result<()> {
    if ctx.cancelled() {
        return Err(AppError::new("cancelled"));
    }
    if !force_overwrite && ctx.is_ignored(remote_rel, false) {
        return Ok(());
    }
    let remote = ctx.remote_path(remote_rel);
    let data = backend.read(&remote).await?;
    let bytes = data.len();
    let host = ctx.state.require_host()?;
    let identity = path_identity(local_path);
    // Detect unsaved editor changes before overwriting.
    if !force_overwrite {
        let disk = wapi::read_file(&host, local_path, false).await.ok();
        let buffer = wapi::read_file(&host, local_path, true).await.ok();
        if let (Some(disk), Some(buffer)) = (disk, buffer)
            && disk != buffer
        {
            return Err(AppError::new(format!(
                "local file has unsaved changes: {}",
                local_log_path(ctx, local_path)
            )));
        }
    }
    ctx.state
        .downloading
        .lock()
        .unwrap()
        .insert(identity.clone());
    let result = async {
        ensure_local_parent(local_path).await?;
        wapi::write_file(&host, local_path, &data).await?;
        if let WsPath::Local(p) = local_path {
            if let Ok(entry) = backend.lstat(&remote).await
                && let Some(mtime) = entry.mtime
            {
                let adjusted = adjust_remote_mtime(mtime, ctx.cfg.remote_time_offset_hours);
                let _ = set_local_times(Path::new(p), adjusted).await;
            }
        }
        Ok::<(), AppError>(())
    }
    .await;
    ctx.state.downloading.lock().unwrap().remove(&identity);
    result?;
    let local_rel = local_log_path(ctx, local_path);
    ctx.state.debug_log(format!(
        "downloaded {remote} -> {local_rel} ({bytes} bytes)"
    ));
    Ok(())
}

/// Recursively download a remote directory into a local directory.
async fn download_dir_recursive(
    ctx: &TransferContext,
    backend: &Arc<dyn RemoteBackend>,
    remote_dir: &str,
    local_dir: &WsPath,
    rel_dir: &str,
    force: bool,
    stats: &mut (u64, u64),
) -> Result<()> {
    match local_dir {
        WsPath::Local(p) => tokio::fs::create_dir_all(p).await?,
        WsPath::Remote { .. } => {
            return Err(AppError::new(
                "folder download is not supported in Winc SSH remote workspaces",
            ));
        }
    }
    let entries = backend.list(remote_dir).await?;
    for entry in entries {
        let rel = if rel_dir.is_empty() || rel_dir == "." {
            entry.name.clone()
        } else {
            format!("{rel_dir}/{}", entry.name)
        };
        let local_path = local_dir.join_rel(&entry.name);
        match entry.kind {
            FileKind::Dir => {
                if ctx.is_ignored(&rel, true) {
                    continue;
                }
                if let WsPath::Local(p) = &local_path {
                    tokio::fs::create_dir_all(p).await?;
                }
                Box::pin(download_dir_recursive(
                    ctx,
                    backend,
                    &entry.path,
                    &local_path,
                    &rel,
                    force,
                    stats,
                ))
                .await?;
            }
            FileKind::Symlink => {
                if !backend.supports_symlink() {
                    continue;
                }
                if ctx.is_ignored(&rel, false) {
                    continue;
                }
                match backend.readlink(&entry.path).await {
                    Ok(target) => {
                        if let WsPath::Local(p) = &local_path {
                            let _ = std::fs::remove_file(p);
                            #[cfg(unix)]
                            let _ = std::os::unix::fs::symlink(&target, p);
                            #[cfg(windows)]
                            let _ = std::os::windows::fs::symlink_file(&target, p);
                            stats.0 += 1;
                            ctx.state
                                .debug_log(format!("downloaded symlink {rel} -> {target}"));
                        }
                    }
                    Err(err) => ctx.state.debug_log(format!("readlink {rel}: {err}")),
                }
            }
            FileKind::File => {
                if ctx.is_ignored(&rel, false) {
                    continue;
                }
                match download_file_to(ctx, backend, &rel, &local_path, force).await {
                    Ok(()) => stats.0 += 1,
                    Err(err) => {
                        stats.1 += 1;
                        ctx.state
                            .log("error", format!("download {rel} failed: {err}"));
                    }
                }
            }
            FileKind::Other => {}
        }
    }
    Ok(())
}

/// High level download for one workspace path (file or folder).
pub async fn download_path(
    state: &Arc<AppState>,
    path: &WsPath,
    force: bool,
    allow_prompt: bool,
) -> Result<(u64, u64)> {
    let ctx = context_for_path(state, path, allow_prompt).await?;
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let rel = rel_under_base(&ctx, path)?;
    let remote = ctx.remote_path(&rel);
    let remote_entry = backend.lstat(&remote).await.ok();
    let is_dir = remote_entry
        .as_ref()
        .is_some_and(|e| e.kind == FileKind::Dir)
        || local_metadata(path).is_some_and(|m| m.file_type().is_dir());
    let mut stats = (0u64, 0u64);
    if is_dir {
        download_dir_recursive(&ctx, &backend, &remote, path, "", force, &mut stats).await?;
    } else {
        match download_file_to(&ctx, &backend, &rel, path, force).await {
            Ok(()) => stats.0 += 1,
            Err(err) => return Err(err),
        }
    }
    let local_rel = local_log_path(&ctx, path);
    state.debug_log(format!(
        "download {local_rel}: {} ok, {} failed",
        stats.0, stats.1
    ));
    Ok(stats)
}

/// Upload an entire config context directory (project upload).
pub async fn upload_entry(
    state: &Arc<AppState>,
    entry_index: usize,
    force: bool,
    allow_prompt: bool,
) -> Result<(u64, u64)> {
    let ctx = context_for_entry(state, entry_index, allow_prompt).await?;
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let local_dir = match &ctx.base {
        WsPath::Local(p) => PathBuf::from(p),
        WsPath::Remote { .. } => {
            return Err(AppError::new(
                "project/folder upload is not supported in Winc SSH remote workspaces",
            ));
        }
    };
    let mut stats = (0u64, 0u64);
    upload_dir_recursive(
        &ctx,
        &backend,
        &local_dir,
        &ctx.remote_root,
        "",
        force,
        &mut stats,
        ctx.cfg.effective_concurrency(),
    )
    .await?;
    Ok(stats)
}

pub async fn download_entry(
    state: &Arc<AppState>,
    entry_index: usize,
    force: bool,
    allow_prompt: bool,
) -> Result<(u64, u64)> {
    let ctx = context_for_entry(state, entry_index, allow_prompt).await?;
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let mut stats = (0u64, 0u64);
    download_dir_recursive(
        &ctx,
        &backend,
        &ctx.remote_root,
        &ctx.base,
        "",
        force,
        &mut stats,
    )
    .await?;
    Ok(stats)
}

// ---------------------------------------------------------------------------
// Sync planning and execution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDirection {
    LocalToRemote,
    RemoteToLocal,
    Both,
}

#[derive(Debug, Clone)]
struct TempEntry {
    name: String,
    rel: String,
    kind: FileKind,
    size: u64,
    mtime: Option<SystemTime>,
    mode: Option<u32>,
}

impl TempEntry {
    fn from_remote(entry: &FileEntry, rel: String, offset_hours: f64) -> Self {
        Self {
            name: entry.name.clone(),
            rel,
            kind: entry.kind,
            size: entry.size,
            mtime: entry.mtime.map(|t| adjust_remote_mtime(t, offset_hours)),
            mode: entry.mode,
        }
    }
}

fn list_local_entries(dir: &Path, rel_dir: &str, ignore: &IgnoreRules) -> Result<Vec<TempEntry>> {
    let mut out = Vec::new();
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(err) => return Err(err.into()),
    };
    for item in read {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        let rel = if rel_dir.is_empty() {
            name.clone()
        } else {
            format!("{rel_dir}/{name}")
        };
        let meta = std::fs::symlink_metadata(item.path())?;
        let kind = kind_from_meta(&meta);
        if ignore.is_ignored(&rel, kind == FileKind::Dir) {
            continue;
        }
        out.push(TempEntry {
            name,
            rel,
            kind,
            size: meta.len(),
            mtime: meta.modified().ok(),
            mode: mode_from_meta(&meta),
        });
    }
    Ok(out)
}

fn is_modified(a: &TempEntry, b: &TempEntry) -> bool {
    let secs = |t: Option<SystemTime>| {
        t.and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0)
    };
    secs(a.mtime) != secs(b.mtime) || a.size != b.size
}

#[derive(Debug, Clone)]
enum SyncAction {
    UploadFile { rel: String },
    DownloadFile { rel: String },
    UploadDir { rel: String },
    DownloadDir { rel: String },
    DeleteRemote { path: String, is_dir: bool },
    DeleteLocal { path: String, is_dir: bool },
}

struct SyncPlan {
    actions: Vec<SyncAction>,
    deletions: Vec<SyncAction>,
    stats: SyncCounts,
}

#[derive(Default, Debug, Clone)]
pub struct SyncCounts {
    pub uploaded: u64,
    pub downloaded: u64,
    pub deleted: u64,
    pub failed: u64,
}

fn plan_sync_dir<'a>(
    ctx: &'a TransferContext,
    backend: &'a Arc<dyn RemoteBackend>,
    local_dir: PathBuf,
    remote_dir: String,
    rel_dir: String,
    direction: SyncDirection,
    plan: &'a mut SyncPlan,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
    Box::pin(async move {
        let option = &ctx.cfg.sync_option;
        let local_entries = list_local_entries(&local_dir, &rel_dir, &ctx.ignore)?;
        let remote_list = backend.list(&remote_dir).await.unwrap_or_default();
        let local_map: BTreeMap<String, TempEntry> = local_entries
            .into_iter()
            .map(|e| (e.name.clone(), e))
            .collect();
        let mut remote_map: BTreeMap<String, TempEntry> = BTreeMap::new();
        for entry in remote_list {
            let rel = if rel_dir.is_empty() {
                entry.name.clone()
            } else {
                format!("{rel_dir}/{}", entry.name)
            };
            if ctx.ignore.is_ignored(&rel, entry.kind == FileKind::Dir) {
                continue;
            }
            remote_map.insert(
                entry.name.clone(),
                TempEntry::from_remote(&entry, rel, ctx.cfg.remote_time_offset_hours),
            );
        }

        for (name, local) in &local_map {
            if ctx.is_ignored(&local.rel, local.kind == FileKind::Dir) {
                continue;
            }
            if let Some(remote) = remote_map.remove(name) {
                match (local.kind, remote.kind) {
                    (FileKind::Dir, FileKind::Dir) => {
                        plan_sync_dir(
                            ctx,
                            backend,
                            local_dir.join(name),
                            remote_join(&remote_dir, name),
                            local.rel.clone(),
                            direction,
                            plan,
                        )
                        .await?;
                    }
                    (FileKind::File | FileKind::Symlink, FileKind::File | FileKind::Symlink)
                    | (FileKind::File, FileKind::Symlink)
                    | (FileKind::Symlink, FileKind::File) => {
                        if option.ignore_existing {
                            continue;
                        }
                        let (from_local, from, to) = match direction {
                            SyncDirection::LocalToRemote => (true, local, &remote),
                            SyncDirection::RemoteToLocal => (false, &remote, local),
                            SyncDirection::Both => {
                                if remote.mtime > local.mtime {
                                    (false, &remote, local)
                                } else {
                                    (true, local, &remote)
                                }
                            }
                        };
                        if option.update
                            && from.mtime.is_some()
                            && to.mtime.is_some()
                            && from.mtime <= to.mtime
                        {
                            continue;
                        }
                        if is_modified(from, to) {
                            if from_local {
                                if local.kind == FileKind::Dir {
                                    // unreachable
                                } else {
                                    plan.actions.push(SyncAction::UploadFile {
                                        rel: local.rel.clone(),
                                    });
                                }
                            } else {
                                plan.actions.push(SyncAction::DownloadFile {
                                    rel: remote.rel.clone(),
                                });
                            }
                        }
                    }
                    _ => {
                        // Type mismatch: delete target then transfer source.
                        if local.kind == FileKind::Dir {
                            plan.deletions.push(SyncAction::DeleteRemote {
                                path: remote_join(&remote_dir, name),
                                is_dir: false,
                            });
                            plan.actions.push(SyncAction::UploadDir {
                                rel: local.rel.clone(),
                            });
                            plan_sync_dir(
                                ctx,
                                backend,
                                local_dir.join(name),
                                remote_join(&remote_dir, name),
                                local.rel.clone(),
                                SyncDirection::LocalToRemote,
                                plan,
                            )
                            .await?;
                        } else {
                            plan.deletions.push(SyncAction::DeleteLocal {
                                path: local_dir.join(name).to_string_lossy().into_owned(),
                                is_dir: true,
                            });
                            plan.actions.push(SyncAction::DownloadFile {
                                rel: remote.rel.clone(),
                            });
                        }
                    }
                }
            } else {
                // only on local side
                match direction {
                    SyncDirection::RemoteToLocal => {
                        if option.delete {
                            plan.deletions.push(delete_local_action(local, &local_dir));
                        }
                    }
                    SyncDirection::LocalToRemote | SyncDirection::Both => {
                        if option.skip_create {
                            continue;
                        }
                        if local.kind == FileKind::Dir {
                            plan.actions.push(SyncAction::UploadDir {
                                rel: local.rel.clone(),
                            });
                            plan_sync_dir(
                                ctx,
                                backend,
                                local_dir.join(name),
                                remote_join(&remote_dir, name),
                                local.rel.clone(),
                                SyncDirection::LocalToRemote,
                                plan,
                            )
                            .await?;
                        } else {
                            plan.actions.push(SyncAction::UploadFile {
                                rel: local.rel.clone(),
                            });
                        }
                    }
                }
            }
        }

        for (name, remote) in remote_map {
            let local_path = local_dir.join(&name);
            if ctx.is_ignored(&remote.rel, remote.kind == FileKind::Dir) {
                continue;
            }
            match direction {
                SyncDirection::LocalToRemote => {
                    if option.delete {
                        plan.deletions.push(SyncAction::DeleteRemote {
                            path: remote_join(&remote_dir, &name),
                            is_dir: remote.kind == FileKind::Dir,
                        });
                    }
                }
                SyncDirection::RemoteToLocal | SyncDirection::Both => {
                    if option.skip_create {
                        continue;
                    }
                    if remote.kind == FileKind::Dir {
                        plan.actions.push(SyncAction::DownloadDir {
                            rel: remote.rel.clone(),
                        });
                        if let Err(err) = tokio::fs::create_dir_all(&local_path).await {
                            ctx.state.log(
                                "error",
                                format!("create dir {}: {err}", local_path.display()),
                            );
                            continue;
                        }
                        plan_sync_dir(
                            ctx,
                            backend,
                            local_path,
                            remote_join(&remote_dir, &name),
                            remote.rel.clone(),
                            SyncDirection::RemoteToLocal,
                            plan,
                        )
                        .await?;
                    } else {
                        plan.actions.push(SyncAction::DownloadFile {
                            rel: remote.rel.clone(),
                        });
                    }
                }
            }
        }
        Ok(())
    })
}

fn delete_local_action(local: &TempEntry, local_dir: &Path) -> SyncAction {
    SyncAction::DeleteLocal {
        path: local_dir.join(&local.name).to_string_lossy().into_owned(),
        is_dir: local.kind == FileKind::Dir,
    }
}

async fn remove_remote_tree(
    backend: &Arc<dyn RemoteBackend>,
    path: &str,
    is_dir: bool,
) -> Result<()> {
    if !is_dir {
        return backend.remove_file(path).await;
    }
    let entries = backend.list(path).await.unwrap_or_default();
    for entry in entries {
        Box::pin(remove_remote_tree(
            backend,
            &entry.path,
            entry.kind == FileKind::Dir,
        ))
        .await?;
    }
    backend.remove_dir(path).await
}

fn remove_local_tree(path: &Path, is_dir: bool) -> Result<()> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => return Ok(()),
    };
    let actually_dir = meta.file_type().is_dir();
    if actually_dir || is_dir {
        if actually_dir {
            std::fs::remove_dir_all(path)?;
        }
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// High level sync for all entries (or a single entry when given).
pub async fn sync_entries(
    state: &Arc<AppState>,
    entry_indices: Vec<usize>,
    direction: SyncDirection,
    allow_prompt: bool,
) -> Result<SyncCounts> {
    let mut total = SyncCounts::default();
    for entry_index in entry_indices {
        let ctx = context_for_entry(state, entry_index, allow_prompt).await?;
        let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
        let local_dir = match &ctx.base {
            WsPath::Local(p) => PathBuf::from(p),
            WsPath::Remote { .. } => {
                return Err(AppError::new(
                    "sync is not supported in Winc SSH remote workspaces",
                ));
            }
        };
        let mut plan = SyncPlan {
            actions: Vec::new(),
            deletions: Vec::new(),
            stats: SyncCounts::default(),
        };
        plan_sync_dir(
            &ctx,
            &backend,
            local_dir.clone(),
            ctx.remote_root.clone(),
            String::new(),
            direction,
            &mut plan,
        )
        .await?;
        state.debug_log(format!(
            "sync {direction:?}: {} transfer(s), {} deletion(s)",
            plan.actions.len(),
            plan.deletions.len()
        ));

        let mut perform_deletions = !plan.deletions.is_empty();
        if perform_deletions {
            let host = state.require_host()?;
            let count = plan.deletions.len();
            let delete_item = host
                .tr("sync.delete.item")
                .replace("{count}", &count.to_string());
            let items = vec![
                serde_json::json!({"label": delete_item, "detail": host.tr("sync.delete.confirm")}),
                serde_json::json!({"label": host.tr("sync.delete.cancel")}),
            ];
            let picked = wapi::show_pick(&host, host.tr("sync.delete.title"), items, "", 1).await;
            if picked != Some(0) {
                perform_deletions = false;
            }
        }

        for action in plan.actions {
            if ctx.cancelled() {
                return Err(AppError::new("cancelled"));
            }
            let result: Result<()> = match &action {
                SyncAction::UploadFile { rel } => {
                    let local = local_dir.join(rel);
                    match &ctx.base {
                        WsPath::Local(base) => {
                            let ws_path = local_path_to_ws(base, &local);
                            let target = ctx.remote_path(rel);
                            upload_file_at_with_target(&ctx, &backend, &ws_path, rel, &target, true)
                                .await
                        }
                        _ => Err(AppError::new("unsupported")),
                    }
                }
                SyncAction::DownloadFile { rel } => {
                    let ws_path = match &ctx.base {
                        WsPath::Local(base) => local_path_to_ws(base, &local_dir.join(rel)),
                        _ => return Err(AppError::new("unsupported")),
                    };
                    download_file_to(&ctx, &backend, rel, &ws_path, true).await
                }
                SyncAction::UploadDir { rel } => {
                    let _dir = local_dir.join(rel);
                    let remote = ctx.remote_path(rel);
                    backend.ensure_dir(&remote).await
                }
                SyncAction::DownloadDir { rel } => {
                    let dir = local_dir.join(rel);
                    tokio::fs::create_dir_all(&dir)
                        .await
                        .map_err(AppError::from)
                }
                _ => Ok(()),
            };
            match result {
                Ok(()) => {}
                Err(err) => {
                    plan.stats.failed += 1;
                    state.log("error", format!("sync failed: {err}"));
                }
            }
            match action {
                SyncAction::UploadFile { .. } | SyncAction::UploadDir { .. } => {
                    plan.stats.uploaded += 1
                }
                SyncAction::DownloadFile { .. } | SyncAction::DownloadDir { .. } => {
                    plan.stats.downloaded += 1
                }
                _ => {}
            }
        }

        if perform_deletions {
            for action in plan.deletions {
                let result = match &action {
                    SyncAction::DeleteRemote { path, is_dir } => {
                        remove_remote_tree(&backend, path, *is_dir).await
                    }
                    SyncAction::DeleteLocal { path, is_dir } => {
                        remove_local_tree(Path::new(path), *is_dir).map_err(AppError::from)
                    }
                    _ => Ok(()),
                };
                match result {
                    Ok(()) => {
                        plan.stats.deleted += 1;
                        match &action {
                            SyncAction::DeleteRemote { path, .. } => {
                                state.debug_log(format!("deleted remote {path}"));
                            }
                            SyncAction::DeleteLocal { path, .. } => {
                                state.debug_log(format!("deleted local {path}"));
                            }
                            _ => {}
                        }
                    }
                    Err(err) => {
                        plan.stats.failed += 1;
                        state.log("error", format!("sync delete failed: {err}"));
                    }
                }
            }
        }
        total.uploaded += plan.stats.uploaded;
        total.downloaded += plan.stats.downloaded;
        total.deleted += plan.stats.deleted;
        total.failed += plan.stats.failed;
    }
    state.debug_log(format!(
        "sync complete: uploaded {}, downloaded {}, deleted {}, failed {}",
        total.uploaded, total.downloaded, total.deleted, total.failed
    ));
    Ok(total)
}

fn local_path_to_ws(base: &str, local: &Path) -> WsPath {
    // The local path already contains the workspace-relative location.
    let _ = base;
    WsPath::Local(local.to_string_lossy().into_owned())
}

// ---------------------------------------------------------------------------
// Save auto-upload
// ---------------------------------------------------------------------------

/// Handle a saved workspace document: upload when it matches an armed SFTP config.
pub async fn handle_saved(state: &Arc<AppState>, path: &WsPath) {
    if state.workspace_is_remote() {
        return;
    }
    let ws_state = state.ws_state();
    if !ws_state.auto_upload_enabled() {
        return;
    }
    let loaded = match state.load_config(false).await {
        Ok(Some(loaded)) => loaded,
        _ => return,
    };
    let Some(workspace) = state.workspace() else {
        return;
    };
    let Some(rel_ws) = path.strip_root(&workspace) else {
        return;
    };
    let Some(index) = loaded.set.pick_entry(&rel_ws) else {
        return;
    };
    let cfg = match loaded.set.resolve_entry(index) {
        Ok(cfg) => cfg,
        Err(err) => {
            state.log("error", format!("invalid SFTP config: {err}"));
            return;
        }
    };
    if !cfg.upload_on_save {
        return;
    }
    if state
        .downloading
        .lock()
        .unwrap()
        .contains(&path_identity(path))
    {
        return;
    }
    let ctx = match context_from_cfg(state, workspace, cfg, false).await {
        Ok(ctx) => ctx,
        Err(err) => {
            state.log("error", format!("cannot prepare upload: {err}"));
            return;
        }
    };
    let rel = match ctx.base.clone() {
        WsPath::Local(_) | WsPath::Remote { .. } => match path.strip_root(&ctx.base) {
            Some(rel) => to_posix_rel(&rel),
            None => return,
        },
    };
    if ctx.is_ignored(&rel, false) {
        return;
    }
    let backend = match state.backend_for(&ctx.cfg, false).await {
        Ok(backend) => backend,
        Err(err) => {
            state.notify_failure("自动上传失败", "auto upload failed", &err);
            return;
        }
    };
    begin_op(state, "upload");
    match upload_file_at(&ctx, &backend, path, &rel, false).await {
        Ok(()) => {
            end_op(state, 1, 0);
            state.debug_log(format!("auto uploaded {rel}"));
        }
        Err(err) => {
            end_op(state, 0, 1);
            state.notify_failure(
                &format!("自动上传 {rel} 失败"),
                &format!("auto upload {rel} failed"),
                &err,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Watcher and Git changed files
// ---------------------------------------------------------------------------

pub async fn handle_watched_files(state: &Arc<AppState>, changed: Vec<WsPath>, rescan: bool) {
    if state.workspace_is_remote() {
        return;
    }
    let ws_state = state.ws_state();
    if !ws_state.auto_upload_enabled() {
        return;
    }
    let loaded = match state.load_config(false).await {
        Ok(Some(loaded)) => loaded,
        _ => return,
    };
    let Some(workspace) = state.workspace() else {
        return;
    };
    let mut to_upload: Vec<WsPath> = Vec::new();
    let mut to_delete: Vec<(TransferContext, String)> = Vec::new();
    for path in changed {
        let Some(rel_ws) = path.strip_root(&workspace) else {
            continue;
        };
        let Some(index) = loaded.set.pick_entry(&rel_ws) else {
            continue;
        };
        let cfg = match loaded.set.resolve_entry(index) {
            Ok(cfg) => cfg,
            Err(_) => continue,
        };
        let Some(watcher) = cfg.watcher.files.clone() else {
            continue;
        };
        let ctx = match context_from_cfg(state, workspace.clone(), cfg, false).await {
            Ok(ctx) => ctx,
            Err(_) => continue,
        };
        let rel = match path.strip_root(&ctx.base) {
            Some(rel) => to_posix_rel(&rel),
            None => continue,
        };
        let matched = globset::Glob::new(&watcher)
            .ok()
            .map(|glob| glob.compile_matcher().is_match(&rel))
            .unwrap_or(false);
        if !matched {
            continue;
        }
        if state
            .downloading
            .lock()
            .unwrap()
            .contains(&path_identity(&path))
        {
            continue;
        }
        let exists = match &path {
            WsPath::Local(p) => std::fs::symlink_metadata(p).is_ok(),
            WsPath::Remote { .. } => true,
        };
        if exists {
            if ctx.cfg.watcher.auto_upload {
                to_upload.push(path);
            }
        } else if ctx.cfg.watcher.auto_delete {
            to_delete.push((ctx, rel));
        }
    }
    if rescan {
        state.debug_log("watcher rescan requested; changed paths may be incomplete");
    }
    let host = match state.require_host() {
        Ok(host) => host,
        Err(_) => return,
    };
    let _ = host;
    for path in to_upload {
        begin_op(state, "upload");
        match upload_path(state, &path, false, false, true).await {
            Ok((ok, failed)) => end_op(state, ok, failed),
            Err(err) => {
                end_op(state, 0, 1);
                state.log("error", format!("watcher upload failed: {err}"));
            }
        }
    }
    for (ctx, rel) in to_delete {
        if let Ok(backend) = state.backend_for(&ctx.cfg, false).await {
            let path = ctx.remote_path(&rel);
            begin_op(state, "delete");
            match remove_remote_tree(&backend, &path, false).await {
                Ok(()) => {
                    end_op(state, 1, 0);
                    state.debug_log(format!("watcher deleted remote {rel}"));
                }
                Err(err) => {
                    end_op(state, 0, 1);
                    state.log("error", format!("watcher delete {rel} failed: {err}"));
                }
            }
        }
    }
}

/// Run `git` directly in a local workspace. The plugin only supports local
/// workspaces, so this avoids Winc `winc/run` process-permission grants while
/// keeping the `git` process permission declared in the manifest.
async fn run_git_local(
    args: Vec<String>,
    cwd: &WsPath,
    timeout_secs: u64,
) -> Result<serde_json::Value> {
    let WsPath::Local(dir) = cwd else {
        return Err(AppError::new(
            "git changes are only supported in local workspaces",
        ));
    };
    let dir = dir.clone();
    tokio::task::spawn_blocking(move || -> Result<serde_json::Value> {
        use std::io::Read;
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};

        let mut child = Command::new("git")
            .args(&args)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| AppError::new(format!("failed to start git: {err}")))?;
        let mut stdout_pipe = child
            .stdout
            .take()
            .ok_or_else(|| AppError::new("failed to capture git stdout"))?;
        let mut stderr_pipe = child
            .stderr
            .take()
            .ok_or_else(|| AppError::new("failed to capture git stderr"))?;
        let stdout_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout_pipe.read_to_end(&mut buf);
            buf
        });
        let stderr_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr_pipe.read_to_end(&mut buf);
            buf
        });
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child
                .try_wait()
                .map_err(|err| AppError::new(format!("waiting for git failed: {err}")))?
            {
                break Some(status);
            }
            if started.elapsed() >= Duration::from_secs(timeout_secs) {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        let stdout = stdout_thread.join().unwrap_or_default();
        let stderr = stderr_thread.join().unwrap_or_default();
        let stdout = String::from_utf8_lossy(&stdout).into_owned();
        let stderr = String::from_utf8_lossy(&stderr).into_owned();
        let (code, timed_out) = match status {
            Some(status) => (status.code().map(i64::from), false),
            None => (None, true),
        };
        Ok(serde_json::json!({
            "code": code,
            "stdout": stdout,
            "stderr": if timed_out && stderr.trim().is_empty() {
                format!("git timed out after {timeout_secs}s")
            } else {
                stderr
            },
            "timedOut": timed_out,
        }))
    })
    .await
    .map_err(|err| AppError::new(format!("git task failed: {err}")))?
}

/// Upload files reported by `git status --porcelain` restricted to a config's
/// local context directory. `entry_scope = None` traverses all configured entries.
pub async fn upload_git_changes(
    state: &Arc<AppState>,
    entry_scope: Option<usize>,
    allow_prompt: bool,
) -> Result<(u64, u64)> {
    let loaded = state
        .load_config(false)
        .await?
        .ok_or_else(|| AppError::new("SFTP configuration not found (.winc/sftp.json)"))?;
    let indices: Vec<usize> = match entry_scope {
        Some(index) => {
            if index >= loaded.set.entries.len() {
                return Err(AppError::new("invalid configuration index"));
            }
            vec![index]
        }
        None => (0..loaded.set.entries.len()).collect(),
    };
    if indices.is_empty() {
        return Err(AppError::new("SFTP configuration not found"));
    }
    let workspace = state
        .workspace()
        .ok_or_else(|| AppError::new("no workspace folder is open"))?;
    // `git status --porcelain` reports paths relative to the repository root even
    // when cwd is a subdirectory (common when the opened workspace is a subfolder
    // of a repo or a Samba/mapped drive folder). Only ask git for the cwd prefix
    // when a selected config uses the workspace root as its context; configs with
    // a non-empty context can strip leading repo components from each path
    // without invoking an extra git command.
    let needs_prefix = indices.iter().any(|&i| {
        let ctx = crate::path::normalize_context(&loaded.set.entries[i].context);
        ctx.is_empty() || ctx == "."
    });
    let prefix = if needs_prefix {
        match run_git_local(
            vec!["rev-parse".into(), "--show-prefix".into()],
            &workspace,
            60,
        )
        .await
        {
            Ok(output) if output.get("code").and_then(serde_json::Value::as_i64) == Some(0) => {
                output
                    .get("stdout")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .replace('\\', "/")
                    .trim_matches('/')
                    .to_owned()
            }
            _ => String::new(),
        }
    } else {
        String::new()
    };
    let mut total = (0u64, 0u64);
    for index in indices {
        let entry = &loaded.set.entries[index];
        // Keep git focused on the local context directory of this config.
        let context_rel = crate::path::normalize_context(&entry.context);
        let pathspec = if context_rel.is_empty() || context_rel == "." {
            ".".to_owned()
        } else {
            context_rel
        };
        let output = run_git_local(
            vec![
                "status".into(),
                "--porcelain=v1".into(),
                "-uall".into(),
                "--".into(),
                pathspec,
            ],
            &workspace,
            60,
        )
        .await?;
        let code = output.get("code").and_then(serde_json::Value::as_i64);
        let stdout = output
            .get("stdout")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let stderr = output
            .get("stderr")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if code != Some(0) {
            return Err(AppError::new(format!(
                "git status failed: {}",
                if stderr.trim().is_empty() {
                    format!("exit code {code:?}")
                } else {
                    stderr.trim().to_owned()
                }
            )));
        }
        for line in stdout.lines() {
            if line.len() < 4 {
                continue;
            }
            let status = &line[..2];
            let mut path = line[3..].trim().to_owned();
            if let Some((_, new_path)) = path.split_once(" -> ") {
                path = new_path.to_owned();
            }
            let mut candidate = path.trim_start_matches("./").to_owned();
            if !prefix.is_empty() {
                if let Some(stripped) = candidate.strip_prefix(&format!("{prefix}/")) {
                    candidate = stripped.to_owned();
                }
            }
            if loaded.set.pick_entry(&candidate) != Some(index) {
                // Fallback when `git rev-parse --show-prefix` was unavailable:
                // git status paths are relative to the repo root, which may be an
                // ancestor of the opened workspace. Strip leading components until
                // the path matches this config's context.
                let parts: Vec<&str> = candidate.split('/').collect();
                for start in 1..parts.len() {
                    let tail = parts[start..].join("/");
                    if loaded.set.pick_entry(&tail) == Some(index) {
                        candidate = tail;
                        break;
                    }
                }
            }
            let ws_path = workspace.join_rel(&candidate);
            // Guard against output paths outside this config's context.
            if loaded.set.pick_entry(&candidate) != Some(index) {
                continue;
            }
            if status.contains('D') {
                // Deleted: remove remote counterpart if mapped.
                match context_for_path(state, &ws_path, allow_prompt).await {
                    Ok(ctx) => {
                        if let Ok(rel) = rel_under_base(&ctx, &ws_path)
                            && let Ok(backend) = state.backend_for(&ctx.cfg, allow_prompt).await
                        {
                            let target = ctx.remote_path(&rel);
                            if remove_remote_tree(&backend, &target, false).await.is_ok() {
                                total.0 += 1;
                                state.debug_log(format!("deleted remote {target}"));
                            }
                        }
                    }
                    Err(_) => {}
                }
                continue;
            }
            match upload_path(state, &ws_path, false, allow_prompt, true).await {
                Ok((ok, failed)) => {
                    total.0 += ok;
                    total.1 += failed;
                }
                Err(err) => {
                    total.1 += 1;
                    state.log("error", format!("git upload {path} failed: {err}"));
                }
            }
        }
    }
    Ok(total)
}

/// Download a remote path that the Remote Explorer selected.
pub async fn download_remote_rel(
    state: &Arc<AppState>,
    remote_abs: &str,
    allow_prompt: bool,
    force: bool,
) -> Result<()> {
    let loaded = state
        .load_config(false)
        .await?
        .ok_or_else(|| AppError::new("SFTP configuration not found"))?;
    let workspace = state
        .workspace()
        .ok_or_else(|| AppError::new("no workspace folder is open"))?;
    let index = config_entry_for_remote(&loaded, state, remote_abs)?;
    let cfg = loaded.set.resolve_entry(index)?;
    let ctx = context_from_cfg(state, workspace, cfg, allow_prompt).await?;
    let rel = remote_relative(ctx.remote_root.as_str(), remote_abs)
        .ok_or_else(|| AppError::new("remote path is outside the configured remotePath"))?;
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let local = ctx.base.join_rel(&rel);
    let entry = backend.lstat(remote_abs).await.ok();
    if entry.as_ref().is_some_and(|e| e.kind == FileKind::Dir) {
        let mut stats = (0u64, 0u64);
        download_dir_recursive(&ctx, &backend, remote_abs, &local, &rel, force, &mut stats).await
    } else {
        download_file_to(&ctx, &backend, &rel, &local, force).await
    }
}

pub fn remote_relative(remote_root: &str, remote_path: &str) -> Option<String> {
    let root = crate::path::remote_normalize(remote_root);
    let path = crate::path::remote_normalize(remote_path);
    if root == "." || root == "/" {
        if root == "/" {
            return path.strip_prefix('/').map(str::to_owned);
        }
        return Some(path);
    }
    if path == root {
        return Some(String::new());
    }
    let prefix = if root.ends_with('/') {
        root.clone()
    } else {
        format!("{root}/")
    };
    path.strip_prefix(&prefix).map(str::to_owned)
}

fn config_entry_for_remote(
    loaded: &crate::state::LoadedConfig,
    state: &AppState,
    remote_abs: &str,
) -> Result<usize> {
    let workspace = state
        .workspace()
        .ok_or_else(|| AppError::new("no workspace"))?;
    let selected = state.active_entry_index(loaded);
    if let Ok(cfg) = loaded.set.resolve_entry(selected) {
        let root = state.remote_root(&workspace, &cfg);
        if remote_relative(&root, remote_abs).is_some() {
            return Ok(selected);
        }
    }
    let mut best: Option<(usize, usize)> = None;
    for (index, _entry) in loaded.set.entries.iter().enumerate() {
        let cfg = loaded.set.resolve_entry(index)?;
        let root = state.remote_root(&workspace, &cfg);
        if remote_relative(&root, remote_abs).is_some() {
            let len = crate::path::remote_normalize(&root).len();
            if best.is_none_or(|(_, best_len)| len > best_len) {
                best = Some((index, len));
            }
        }
    }
    best.map(|(index, _)| index)
        .ok_or_else(|| AppError::new("remote path does not match any configured remotePath"))
}

/// Open a remote file: download to workspace cache/mapped path and open in editor.
pub async fn open_remote_file(
    state: &Arc<AppState>,
    remote_abs: &str,
    force: bool,
) -> Result<WsPath> {
    let loaded = state
        .load_config(false)
        .await?
        .ok_or_else(|| AppError::new("SFTP configuration not found"))?;
    let workspace = state
        .workspace()
        .ok_or_else(|| AppError::new("no workspace folder is open"))?;
    let index = config_entry_for_remote(&loaded, state, remote_abs)?;
    let cfg = loaded.set.resolve_entry(index)?;
    let ctx = context_from_cfg(state, workspace.clone(), cfg, false).await?;
    let rel = remote_relative(&ctx.remote_root, remote_abs)
        .ok_or_else(|| AppError::new("remote path outside configured remotePath"))?;
    let backend = state.backend_for(&ctx.cfg, false).await?;
    let local = if force {
        ctx.base.join_rel(&rel)
    } else {
        cleanup_stale_cache();
        let hash = crate::path::stable_hash(&ctx.cfg.connection_identity());
        let cache = remote_cache_root().join(hash).join(&rel);
        WsPath::Local(cache.to_string_lossy().into_owned())
    };
    download_file_to(&ctx, &backend, &rel, &local, true).await?;
    Ok(local)
}

fn remote_cache_root() -> PathBuf {
    dirs::cache_dir()
        .or_else(dirs::data_local_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("winc-sftp")
        .join("cache")
}

fn cleanup_stale_cache() {
    let root = remote_cache_root();
    let cutoff = SystemTime::now().checked_sub(std::time::Duration::from_secs(24 * 60 * 60));
    fn clean(dir: &Path, cutoff: Option<SystemTime>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in read.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                clean(&path, cutoff);
                if std::fs::read_dir(&path).is_ok_and(|mut it| it.next().is_none()) {
                    let _ = std::fs::remove_dir(&path);
                }
            } else if cutoff.is_none_or(|cut| meta.modified().is_ok_and(|m| m < cut)) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    clean(&root, cutoff);
}

/// Convert downloaded cache path back to a remote path for upload-back on save.
pub async fn remote_path_for_cache(state: &Arc<AppState>, path: &WsPath) -> Option<String> {
    let WsPath::Local(local) = path else {
        return None;
    };
    let rel = Path::new(local)
        .strip_prefix(remote_cache_root())
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    let (hash, inner) = rel.split_once('/')?;
    let loaded = state.load_config(false).await.ok().flatten()?;
    for (index, _entry) in loaded.set.entries.iter().enumerate() {
        let cfg = loaded.set.resolve_entry(index).ok()?;
        let workspace = state.workspace()?;
        let root = state.remote_root(&workspace, &cfg);
        if crate::path::stable_hash(&cfg.connection_identity()) == hash {
            return Some(remote_join(&root, inner));
        }
    }
    None
}

/// Build the next remote explorer listing (used by UI helpers).
pub async fn list_remote(
    state: &Arc<AppState>,
    path: &str,
    allow_prompt: bool,
) -> Result<Vec<FileEntry>> {
    let loaded = state
        .load_config(false)
        .await?
        .ok_or_else(|| AppError::new("SFTP configuration not found"))?;
    let index = config_entry_for_remote(&loaded, state, path)?;
    let cfg = loaded.set.resolve_entry(index)?;
    let backend = state.backend_for(&cfg, allow_prompt).await?;
    let mut entries = backend.list(path).await?;
    if !cfg.remote_explorer_files_exclude.is_empty() {
        let globs: Vec<globset::GlobMatcher> = cfg
            .remote_explorer_files_exclude
            .iter()
            .filter_map(|pattern| {
                globset::Glob::new(pattern)
                    .ok()
                    .map(|glob| glob.compile_matcher())
            })
            .collect();
        entries.retain(|entry| !globs.iter().any(|matcher| matcher.is_match(&entry.name)));
    }
    entries.sort_by(
        |a, b| match (a.kind == FileKind::Dir, b.kind == FileKind::Dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        },
    );
    state.debug_log(format!("listed {path}: {} entries", entries.len()));
    Ok(entries)
}

/// Modify an entry in the remote explorer's UI state; helper exposed for tests.
pub fn sort_entries(entries: &mut [FileEntry]) {
    entries.sort_by(|a, b| a.name.cmp(&b.name));
}

/// Resolve the transfer context that owns an absolute remote path.
pub async fn context_for_remote(
    state: &Arc<AppState>,
    remote_abs: &str,
    allow_prompt: bool,
) -> Result<TransferContext> {
    let loaded = state
        .load_config(false)
        .await?
        .ok_or_else(|| AppError::new("SFTP configuration not found (.winc/sftp.json)"))?;
    let workspace = state
        .workspace()
        .ok_or_else(|| AppError::new("no workspace folder is open"))?;
    let index = config_entry_for_remote(&loaded, state, remote_abs)?;
    let cfg = loaded.set.resolve_entry(index)?;
    context_from_cfg(state, workspace, cfg, allow_prompt).await
}

/// Upload explicitly chosen/dropped local files and folders into a remote directory.
pub async fn upload_local_files_to_remote_dir(
    state: &Arc<AppState>,
    remote_dir: &str,
    file_paths: Vec<WsPath>,
    folder_paths: Vec<PathBuf>,
    allow_prompt: bool,
) -> Result<(u64, u64)> {
    let ctx = context_for_remote(state, remote_dir, allow_prompt).await?;
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let host = state.require_host()?;
    let mut stats = (0u64, 0u64);
    for file in file_paths {
        let name = match &file {
            WsPath::Local(p) => Path::new(p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            WsPath::Remote { path, .. } => remote_name(path),
        };
        if name.is_empty() {
            continue;
        }
        let target = remote_join(remote_dir, &name);
        let data = match wapi::read_file(&host, &file, true).await {
            Ok(data) => data,
            Err(err) => {
                stats.1 += 1;
                state.log("error", format!("read {name} failed: {err}"));
                continue;
            }
        };
        let meta = local_metadata(&file);
        let mode = meta.as_ref().and_then(mode_from_meta);
        let mtime = meta.as_ref().and_then(|m| m.modified().ok());
        let bytes = data.len();
        let local_rel = local_log_path(&ctx, &file);
        match write_remote_file(&ctx, &backend, &target, &data, mode, mtime).await {
            Ok(()) => {
                stats.0 += 1;
                state.debug_log(format!("uploaded {local_rel} -> {target} ({bytes} bytes)"));
            }
            Err(err) => {
                stats.1 += 1;
                state.log("error", format!("upload {name} failed: {err}"));
            }
        }
    }
    for folder in folder_paths {
        let Some(name) = folder.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let remote_folder = remote_join(remote_dir, &name);
        let (ok, failed) =
            upload_local_tree_to_remote(state, &ctx, &backend, &folder, &remote_folder).await?;
        stats.0 += ok;
        stats.1 += failed;
    }
    Ok(stats)
}

pub async fn upload_local_tree_to_remote(
    state: &Arc<AppState>,
    ctx: &TransferContext,
    backend: &Arc<dyn RemoteBackend>,
    local_dir: &Path,
    remote_dir: &str,
) -> Result<(u64, u64)> {
    let host = state.require_host()?;
    let mut stats = (0u64, 0u64);
    backend.ensure_dir(remote_dir).await?;
    let read = match std::fs::read_dir(local_dir) {
        Ok(read) => read,
        Err(err) => return Err(err.into()),
    };
    for entry in read {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        let target = remote_join(remote_dir, &name);
        match kind_from_meta(&meta) {
            FileKind::Dir => {
                let (ok, failed) = Box::pin(upload_local_tree_to_remote(
                    state, ctx, backend, &path, &target,
                ))
                .await?;
                stats.0 += ok;
                stats.1 += failed;
            }
            FileKind::Symlink => {
                if backend.supports_symlink() {
                    if let Ok(link) = std::fs::read_link(&path) {
                        let link = link.to_string_lossy().into_owned();
                        match backend.symlink(&link, &target).await {
                            Ok(()) => {
                                stats.0 += 1;
                                let local_ws = WsPath::Local(path.to_string_lossy().into_owned());
                                let local_rel = local_log_path(ctx, &local_ws);
                                state.debug_log(format!("symlink {local_rel} -> {link}"));
                            }
                            Err(err) => {
                                state.debug_log(format!("symlink failed for {name}: {err}"))
                            }
                        }
                    }
                }
            }
            FileKind::File => {
                let data = std::fs::read(&path)?;
                let mode = mode_from_meta(&meta);
                let mtime = meta.modified().ok();
                let bytes = data.len();
                let local_ws = WsPath::Local(path.to_string_lossy().into_owned());
                let local_rel = local_log_path(ctx, &local_ws);
                match write_remote_file(ctx, backend, &target, &data, mode, mtime).await {
                    Ok(()) => {
                        stats.0 += 1;
                        state
                            .debug_log(format!("uploaded {local_rel} -> {target} ({bytes} bytes)"));
                    }
                    Err(err) => {
                        stats.1 += 1;
                        state.log("error", format!("upload {name} failed: {err}"));
                    }
                }
            }
            FileKind::Other => {}
        }
    }
    let _ = host;
    Ok(stats)
}

pub async fn delete_remote_path_for_ui(
    state: &Arc<AppState>,
    remote_abs: &str,
    allow_prompt: bool,
) -> Result<()> {
    let ctx = context_for_remote(state, remote_abs, allow_prompt).await?;
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let is_dir = backend
        .lstat(remote_abs)
        .await
        .map(|e| e.kind == FileKind::Dir)
        .unwrap_or(false);
    remove_remote_tree(&backend, remote_abs, is_dir).await?;
    state.debug_log(format!("deleted remote {remote_abs}"));
    Ok(())
}

pub async fn create_remote_entry(
    state: &Arc<AppState>,
    parent_dir: &str,
    name: &str,
    is_dir: bool,
    allow_prompt: bool,
) -> Result<String> {
    let clean = name.trim();
    if clean.is_empty()
        || clean.contains('/')
        || clean.contains('\\')
        || clean == "."
        || clean == ".."
    {
        return Err(AppError::new("invalid file name"));
    }
    let ctx = context_for_remote(state, parent_dir, allow_prompt).await?;
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let target = remote_join(parent_dir, clean);
    if is_dir {
        backend.ensure_dir(&target).await?;
    } else {
        backend.ensure_dir(parent_dir).await?;
        backend.write(&target, b"").await?;
    }
    state.debug_log(format!(
        "created remote {} {target}",
        if is_dir { "folder" } else { "file" }
    ));
    Ok(target)
}

/// Read local and remote content for a diff view.
pub async fn diff_remote_file(
    state: &Arc<AppState>,
    remote_abs: &str,
    allow_prompt: bool,
) -> Result<(String, String, String, String)> {
    let ctx = context_for_remote(state, remote_abs, allow_prompt).await?;
    let backend = state.backend_for(&ctx.cfg, allow_prompt).await?;
    let rel = remote_relative(&ctx.remote_root, remote_abs)
        .ok_or_else(|| AppError::new("remote path outside configured remotePath"))?;
    let remote_bytes = backend.read(remote_abs).await?;
    let local_ws = ctx.base.join_rel(&rel);
    let host = state.require_host()?;
    let local_bytes = wapi::read_file(&host, &local_ws, true)
        .await
        .unwrap_or_default();
    let left_title = state.msg(format!("本地：{rel}"), format!("Local: {rel}"));
    let right_title = state.msg(
        format!("远程：{remote_abs}"),
        format!("Remote: {remote_abs}"),
    );
    Ok((
        left_title,
        String::from_utf8_lossy(&local_bytes).into_owned(),
        right_title,
        String::from_utf8_lossy(&remote_bytes).into_owned(),
    ))
}

/// Public wrapper used by tests to resolve the config entry for a remote path.
pub fn entry_for_remote_path(
    loaded: &crate::state::LoadedConfig,
    state: &AppState,
    remote_abs: &str,
) -> Result<usize> {
    config_entry_for_remote(loaded, state, remote_abs)
}

// Keep helper references used in tests / future code.
#[allow(dead_code)]
fn _unused(
    _: &SyncOptions,
    _: DownloadOnOpen,
    _: &HashSet<String>,
    _: &HashMap<String, String>,
    _: u64,
) {
    let _ = (DEFAULT_PAGE_SIZE, unix_now(), normalize_context(""));
}
