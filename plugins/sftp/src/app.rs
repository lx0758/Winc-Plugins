//! Winc code plugin entry: event dispatch and action commands.

use crate::config::{DownloadOnOpen, Protocol};
use crate::error::{AppError, Result};
use crate::path::{
    WsPath, remote_join, remote_name, remote_parent, ws_from_action_context,
    ws_paths_from_action_context,
};
use crate::state::{AppState, InitInfo};
use crate::transfer::{self, SyncDirection};
use crate::ui;
use crate::wapi;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use winc_plugin::{Call, Fault, Handler, Host, Messages, Plan, Reply, serve};

pub struct Plugin {
    state: Arc<AppState>,
    _runtime: tokio::runtime::Runtime,
}

impl Plugin {
    pub fn new() -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("winc-sftp")
            .enable_all()
            .build()
            .expect("create tokio runtime");
        let state = Arc::new(AppState::new(runtime.handle().clone()));
        Self {
            state,
            _runtime: runtime,
        }
    }
}

impl Default for Plugin {
    fn default() -> Self {
        Self::new()
    }
}

pub fn fault_key(fault: Fault) -> &'static str {
    match fault {
        Fault::Method => "fault.method",
        Fault::Cancelled => "fault.cancelled",
        _ => "fault.failed",
    }
}

pub fn main() {
    let messages = Messages::new(
        &[
            ("en-US", include_str!("../locales/en-US.json")),
            ("zh-CN", include_str!("../locales/zh-CN.json")),
        ],
        fault_key,
    );
    serve(messages, Plugin::new());
}

impl Handler for Plugin {
    fn notify(&self, host: &Host, method: &str, params: Value) {
        handle_notification(&self.state, host, method, params);
    }

    fn request(&self, _host: &Host, _call: &mut Call) -> Reply {
        Err(Fault::Method.into())
    }

    fn plan(&self, _method: &str) -> Plan {
        Plan::default()
    }
}

fn parse_place(value: &Value) -> Option<WsPath> {
    if let Some(path) = value.get("path").and_then(Value::as_str) {
        return Some(WsPath::Local(path.to_owned()));
    }
    let remote = value.get("remote")?;
    let host = remote.get("host")?.as_str()?;
    let path = remote.get("path")?.as_str()?;
    Some(WsPath::Remote {
        host: host.to_owned(),
        path: path.to_owned(),
    })
}

fn handle_notification(state: &Arc<AppState>, host: &Host, method: &str, params: Value) {
    match method {
        "winc/initialize" => {
            state.set_host(host.clone());
            let workspace = params.get("workspace").and_then(parse_place);
            let folders = params
                .get("folders")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(parse_place).collect())
                .unwrap_or_default();
            let window = params.get("window").and_then(Value::as_u64).unwrap_or(0);
            let locale = params
                .get("locale")
                .and_then(Value::as_str)
                .unwrap_or("en-US")
                .to_owned();
            let requests: std::collections::HashSet<String> = params
                .get("capabilities")
                .and_then(|c| c.get("requests"))
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            *state.init.write().unwrap() = InitInfo {
                workspace,
                folders,
                window,
                locale,
                requests,
            };
            if let Some(settings) = params.get("settings") {
                *state.settings.write().unwrap() = settings.clone();
            }
            if let Some(revision) = params
                .get("capabilities")
                .and_then(|c| c.get("revision"))
                .and_then(Value::as_u64)
            {
                state.debug_log(format!(
                    "connected to Winc capabilities revision {revision}"
                ));
            }
            let state = state.clone();
            let __rt = state.runtime.clone();

            __rt.spawn(async move {
                state.reload_workspace_config().await;
            });
        }
        "winc/settingsChanged" => {
            if let Some(settings) = params.get("settings") {
                *state.settings.write().unwrap() = settings.clone();
                state.update_status();
                ui::schedule_render_remote(state);
            }
        }
        "winc/workspaceChanged" => {
            let workspace = parse_place(&params);
            state.init.write().unwrap().workspace = workspace;
            *state.active_file.lock().unwrap() = None;
            let state = state.clone();
            let __rt = state.runtime.clone();

            __rt.spawn(async move {
                state.invalidate_connections().await;
                state.reload_workspace_config().await;
                ui::render_remote(&state).await;
            });
        }
        "winc/foldersChanged" => {
            if let Some(items) = params.get("folders").and_then(Value::as_array) {
                let folders: Vec<WsPath> = items.iter().filter_map(parse_place).collect();
                state.init.write().unwrap().folders = folders;
            }
        }
        "winc/activeEditorChanged" => {
            if params.get("path").is_some_and(Value::is_null)
                && params.get("remote").is_some_and(Value::is_null)
            {
                *state.active_file.lock().unwrap() = None;
            } else if let Some(path) = parse_place(&params) {
                *state.active_file.lock().unwrap() = Some(path);
            }
            if let Some(page) = params.get("page").and_then(Value::as_str)
                && page == "remote"
            {
                ui::schedule_render_remote(state);
            }
        }
        "winc/pageOpened" => {
            let page = params.get("page").and_then(Value::as_str).unwrap_or("");
            let tab = params.get("tab").and_then(Value::as_u64).unwrap_or(0);
            match page {
                "remote" => {
                    state.remote_ui.lock().unwrap().tab = Some(tab);
                    ui::schedule_render_remote(state);
                    state.update_status();
                }
                "log" => {
                    let mut tabs = state.log_tabs.lock().unwrap();
                    if !tabs.contains(&tab) {
                        tabs.push(tab);
                    }
                    drop(tabs);
                    ui::render_log(state);
                }
                "actions" => {
                    let mut tabs = state.action_tabs.lock().unwrap();
                    if !tabs.contains(&tab) {
                        tabs.push(tab);
                    }
                    drop(tabs);
                    ui::render_actions(state);
                }
                _ => {}
            }
        }
        "winc/pageClosed" => {
            let tab = params.get("tab").and_then(Value::as_u64);
            if let Some(tab) = tab {
                state.log_tabs.lock().unwrap().retain(|t| *t != tab);
                state.action_tabs.lock().unwrap().retain(|t| *t != tab);
                let mut ui = state.remote_ui.lock().unwrap();
                if ui.tab == Some(tab) {
                    ui.tab = None;
                }
            }
        }
        "winc/pageResized" => {}
        "winc/click" => {
            let page = params.get("page").and_then(Value::as_str).unwrap_or("");
            let id = params.get("id").and_then(Value::as_str).unwrap_or("");
            let item = params.get("item").and_then(Value::as_str);
            match page {
                "remote" => ui::handle_remote_click(state, id, item),
                "log" => ui::handle_log_click(state, id),
                "actions" => {
                    if let Some(action) = ui::handle_actions_click(state, id) {
                        spawn_action(state.clone(), action, Value::Object(Default::default()));
                    }
                }
                _ => {}
            }
        }
        "winc/change" => {
            let page = params.get("page").and_then(Value::as_str).unwrap_or("");
            let id = params.get("id").and_then(Value::as_str).unwrap_or("");
            let property = params
                .get("property")
                .and_then(Value::as_str)
                .unwrap_or("value");
            let value = params.get("value").cloned().unwrap_or(Value::Null);
            let item = params.get("item").and_then(Value::as_str);
            if page == "remote" {
                ui::handle_remote_change(state, id, property, &value, item);
            }
        }
        "winc/drop" => {
            let page = params.get("page").and_then(Value::as_str).unwrap_or("");
            if page == "remote" {
                let id = params.get("id").and_then(Value::as_str).unwrap_or("");
                let paths = params
                    .get("paths")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                let folders = params
                    .get("folders")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                ui::handle_remote_drop(state, id, paths, folders);
            }
        }
        "winc/action" => {
            let action = params
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let context = params.get("context").cloned().unwrap_or(Value::Null);
            if !action.is_empty() {
                spawn_action(state.clone(), action, context);
            }
        }
        "winc/statusClicked" => {
            if state.workspace_is_remote() {
                return;
            }
            let id = params.get("id").and_then(Value::as_str).unwrap_or("sftp");
            if id == crate::state::STATUS_ID || id == crate::state::TRANSFER_STATUS_ID {
                let state = state.clone();
                let __rt = state.runtime.clone();

                __rt.spawn(async move {
                    if let Err(err) = show_remote_page(&state).await {
                        state.notify_failure(
                            "打开远程浏览器失败",
                            "open remote explorer failed",
                            &err,
                        );
                    }
                });
            }
        }
        "winc/documentSaved" => {
            if state.workspace_is_remote() {
                return;
            }
            if let Some(path) = parse_place(&params) {
                let state = state.clone();
                let __rt = state.runtime.clone();

                __rt.spawn(async move {
                    let rel_ws = path
                        .strip_root(&state.workspace().unwrap_or_else(|| path.clone()))
                        .unwrap_or_default();
                    if rel_ws.ends_with(".winc/sftp.json") || rel_ws.ends_with(".vscode/sftp.json")
                    {
                        let _ = state.load_config(true).await;
                        state.sync_watchers().await;
                        state.invalidate_connections().await;
                        state.update_status();
                        ui::render_remote(&state).await;
                        return;
                    }
                    // Upload-back for files opened from remote view cache.
                    if let Some(remote_abs) = transfer::remote_path_for_cache(&state, &path).await {
                        if let Err(err) = upload_cache_back(&state, &path, &remote_abs).await {
                            state.notify_failure("自动回传失败", "auto upload failed", &err);
                        }
                        return;
                    }
                    transfer::handle_saved(&state, &path).await;
                });
            }
        }
        "winc/filesChanged" => {
            if state.workspace_is_remote() {
                return;
            }
            let rescan = params
                .get("rescan")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let files: Vec<WsPath> = params
                .get("files")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(parse_place).collect())
                .unwrap_or_default();
            let state = state.clone();
            let __rt = state.runtime.clone();

            __rt.spawn(async move {
                transfer::handle_watched_files(&state, files, rescan).await;
            });
        }
        "winc/connectionChanged" => {
            state.debug_log("workspace connection changed");
            let state = state.clone();
            let __rt = state.runtime.clone();

            __rt.spawn(async move {
                state.invalidate_connections().await;
                state.update_status();
            });
        }
        "winc/exit" => {}
        other => {
            state.debug_log(format!("unhandled notification {other}"));
        }
    }
}

async fn upload_cache_back(state: &Arc<AppState>, local: &WsPath, remote_abs: &str) -> Result<()> {
    let ctx = transfer::context_for_remote(state, remote_abs, false).await?;
    let backend = state.backend_for(&ctx.cfg, false).await?;
    let host = state.require_host()?;
    let data = wapi::read_file(&host, local, false).await?;
    let bytes = data.len();
    transfer::write_remote_file(&ctx, &backend, remote_abs, &data, None, None).await?;
    let local_rel = state
        .workspace()
        .and_then(|ws| local.strip_root(&ws))
        .filter(|rel| !rel.is_empty())
        .unwrap_or_else(|| local.display());
    state.debug_log(format!(
        "uploaded cache {local_rel} -> {remote_abs} ({bytes} bytes)"
    ));
    Ok(())
}

async fn show_remote_page(state: &Arc<AppState>) -> Result<()> {
    if state.workspace_is_remote() {
        return Err(AppError::new("SFTP plugin only supports local workspaces"));
    }
    let host = state.require_host()?;
    if !state.supports_request("winc/showPage") {
        return Err(AppError::new(
            "this Winc version does not support winc/showPage; upgrade to v0.4.1-nightly.4 or later",
        ));
    }
    let has_config = matches!(state.load_config(false).await, Ok(Some(_)));
    if !has_config {
        let _ = state.load_config(true).await;
    }
    wapi::rpc(
        &host,
        "winc/showPage",
        json!({"page": "remote", "focus": true}),
        std::time::Duration::from_secs(10),
    )
    .await?;
    Ok(())
}

fn is_zh(state: &AppState) -> bool {
    state
        .init
        .read()
        .unwrap()
        .locale
        .to_ascii_lowercase()
        .starts_with("zh")
}

fn pick(state: &AppState, zh: &str, en: &str) -> String {
    if is_zh(state) {
        zh.to_owned()
    } else {
        en.to_owned()
    }
}

fn action_context_path(context: &Value) -> Option<WsPath> {
    ws_paths_from_action_context(context).into_iter().next()
}

fn is_workspace_root(state: &AppState, path: &WsPath) -> bool {
    state
        .workspace()
        .is_some_and(|workspace| &workspace == path)
}

fn context_paths(state: &AppState, context: &Value) -> Vec<WsPath> {
    let mut paths = ws_paths_from_action_context(context);
    if paths.is_empty() {
        if let Some(path) = state.active_file.lock().unwrap().clone() {
            paths.push(path);
        }
    }
    paths
}

fn parent_ws(path: &WsPath) -> Option<WsPath> {
    match path {
        WsPath::Local(p) => Path::new(p)
            .parent()
            .map(|parent| WsPath::Local(parent.to_string_lossy().into_owned())),
        WsPath::Remote { host, path } => Some(WsPath::Remote {
            host: host.clone(),
            path: remote_parent(path),
        }),
    }
}

fn summary_text(state: &AppState, ok: u64, failed: u64) -> String {
    if failed > 0 {
        pick(
            state,
            &format!("完成：成功 {ok} 项，失败 {failed} 项"),
            &format!("Done: {ok} ok, {failed} failed"),
        )
    } else {
        pick(
            state,
            &format!("完成：{ok} 项"),
            &format!("Done: {ok} item(s)"),
        )
    }
}

pub fn spawn_action(state: Arc<AppState>, action: String, context: Value) {
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        match run_action(&state, &action, &context).await {
            Ok(Some(message)) => state.notify_info(message),
            Ok(None) => {}
            Err(err) => {
                let label = {
                    let key = format!("action.{action}");
                    state
                        .host()
                        .map(|host| {
                            let title = host.tr(&key);
                            if title == key {
                                String::new()
                            } else {
                                title.to_owned()
                            }
                        })
                        .unwrap_or_default()
                };
                if label.is_empty() {
                    state.notify_failure("操作失败", "Action failed", &err);
                } else {
                    state.notify_failure(&label, &label, &err);
                }
            }
        }
        state.update_status();
    });
}

fn all_entry_indices(state: &AppState) -> Vec<usize> {
    let guard = state.config.read().unwrap();
    guard
        .loaded
        .as_ref()
        .map(|loaded| (0..loaded.set.entries.len()).collect())
        .unwrap_or_default()
}

async fn run_action(
    state: &Arc<AppState>,
    action: &str,
    context: &Value,
) -> Result<Option<String>> {
    if state.workspace_is_remote() && action != "cancel-all-transfers" {
        return Err(AppError::new("SFTP plugin only supports local workspaces"));
    }
    match action {
        "cancel-all-transfers" => {
            state.cancel_all();
            Ok(Some(pick(
                state,
                "已取消：所有传输",
                "Cancelled all transfers",
            )))
        }
        "toggle-auto-upload" => {
            let enabled = !state.ws_state().auto_upload_enabled();
            state.update_ws_state(|ws| ws.auto_upload_enabled = Some(enabled));
            state.update_status();
            Ok(Some(if enabled {
                pick(state, "自动上传：已启用", "Auto upload: enabled")
            } else {
                pick(state, "自动上传：已停用", "Auto upload: disabled")
            }))
        }
        "config" => {
            let host = state.require_host()?;
            let workspace = state
                .workspace()
                .ok_or_else(|| AppError::new("no workspace folder is open"))?;
            let loaded = state.load_config(true).await.ok().flatten();
            let (path, content) = match loaded {
                Some(loaded) => (loaded.source.to_owned(), None),
                None => {
                    let template = json!({
                        "name": "My Server",
                        "host": "localhost",
                        "protocol": "sftp",
                        "port": 22,
                        "username": "username",
                        "remotePath": "/",
                        "uploadOnSave": false,
                        "useTempFile": false,
                        "openSsh": false
                    });
                    (
                        crate::project::WINC_CONFIG_PATH.to_owned(),
                        Some(serde_json::to_string_pretty(&template).unwrap_or_default()),
                    )
                }
            };
            let place = workspace.join_rel(&path);
            if let Some(content) = content {
                wapi::write_file(&host, &place, content.as_bytes()).await?;
                let _ = state.load_config(true).await;
                state.sync_watchers().await;
            }
            wapi::open_file(&host, &place, None, false).await?;
            Ok(Some(
                state.msg(format!("已打开：{path}"), format!("Opened: {path}")),
            ))
        }
        "test-connection" => {
            let path =
                action_context_path(context).ok_or_else(|| AppError::new("no folder selected"))?;
            let ctx = transfer::context_for_path(state, &path, true).await?;
            let backend = state.backend_for(&ctx.cfg, true).await?;
            let entries = backend.list(&ctx.remote_root).await?;
            Ok(Some(if is_zh(state) {
                format!(
                    "连接成功：{}@{}，目录包含 {} 项",
                    ctx.cfg.username,
                    ctx.cfg.host,
                    entries.len()
                )
            } else {
                format!(
                    "Connected: {}@{} ({} entries)",
                    ctx.cfg.username,
                    ctx.cfg.host,
                    entries.len()
                )
            }))
        }
        "open-ssh-terminal" => {
            let path =
                action_context_path(context).ok_or_else(|| AppError::new("no folder selected"))?;
            let (_entry_index, cfg) = transfer::config_for_path(state, &path).await?;
            if cfg.protocol != Protocol::Sftp {
                return Err(AppError::new(
                    "open SSH terminal requires an SFTP configuration",
                ));
            }
            let host = state.require_host()?;
            let mut argv: Vec<String> = vec!["ssh".into()];
            if cfg.port != 22 {
                argv.push("-p".into());
                argv.push(cfg.port.to_string());
            }
            if !cfg.username.is_empty() {
                argv.push("-l".into());
                argv.push(cfg.username.clone());
            }
            if let Some(key) = &cfg.private_key_path {
                argv.push("-i".into());
                argv.push(crate::project::expand_home(key));
            }
            if let Some(extra) = &cfg.ssh_custom_params {
                argv.extend(extra.split_whitespace().map(str::to_owned));
            }
            argv.push(cfg.host.clone());
            let workspace = state.workspace();
            wapi::open_terminal(
                &host,
                argv,
                &format!("SSH {}", cfg.host),
                workspace.as_ref(),
            )
            .await?;
            Ok(None)
        }
        "open-remote-explorer" => {
            let path =
                action_context_path(context).ok_or_else(|| AppError::new("no folder selected"))?;
            let (entry_index, _cfg) = transfer::config_for_path(state, &path).await?;
            state.update_ws_state(|ws| ws.active_entry = Some(entry_index));
            {
                let mut ui = state.remote_ui.lock().unwrap();
                ui.reset_for_config();
            }
            state.update_status();
            ui::render_remote(state).await;
            show_remote_page(state).await?;
            Ok(None)
        }
        "refresh-remote" => {
            let _ = state.load_config(true).await;
            {
                let mut ui = state.remote_ui.lock().unwrap();
                ui.entries.clear();
                ui.error = None;
            }
            ui::schedule_render_remote(state);
            Ok(None)
        }
        "diff-active-file" | "diff-file" => {
            let active = if action == "diff-active-file" {
                state
                    .active_file
                    .lock()
                    .unwrap()
                    .clone()
                    .ok_or_else(|| AppError::new("no active file"))?
            } else {
                context_paths(state, context)
                    .into_iter()
                    .next()
                    .ok_or_else(|| AppError::new("no file selected"))?
            };
            let host = state.require_host()?;
            let ctx = transfer::context_for_path(state, &active, true).await?;
            let rel = active
                .strip_root(&ctx.base)
                .ok_or_else(|| AppError::new("active file is outside the SFTP context"))?;
            let remote_abs = ctx.remote_path(&crate::path::to_posix_rel(&rel));
            let (left_title, left, right_title, right) =
                transfer::diff_remote_file(state, &remote_abs, true).await?;
            wapi::show_diff(
                &host,
                &state.msg(
                    format!("对比：{}", remote_name(&remote_abs)),
                    format!("Diff: {}", remote_name(&remote_abs)),
                ),
                &left_title,
                &left,
                &right_title,
                &right,
            )
            .await?;
            Ok(None)
        }
        "upload-active-file" | "upload-file" | "force-upload" => {
            let force = action == "force-upload";
            let paths = if action == "upload-active-file" {
                state
                    .active_file
                    .lock()
                    .unwrap()
                    .clone()
                    .into_iter()
                    .collect()
            } else {
                context_paths(state, context)
            };
            if paths.is_empty() {
                return Err(AppError::new("no file selected"));
            }
            transfer::begin_op(state, "upload");
            let result: Result<(u64, u64)> = async {
                let mut total = (0u64, 0u64);
                for path in paths {
                    let (ok, failed) =
                        transfer::upload_path(state, &path, force, true, false).await?;
                    total.0 += ok;
                    total.1 += failed;
                }
                Ok(total)
            }
            .await;
            match &result {
                Ok((ok, failed)) => transfer::end_op(state, *ok, *failed),
                Err(_) => transfer::end_op(state, 0, 1),
            }
            ui::schedule_render_remote(state);
            result.map(|(ok, failed)| Some(summary_text(state, ok, failed)))
        }
        "upload-active-folder" | "upload-folder" => {
            let paths: Vec<WsPath> = if action == "upload-active-folder" {
                state
                    .active_file
                    .lock()
                    .unwrap()
                    .clone()
                    .and_then(|path| parent_ws(&path))
                    .into_iter()
                    .collect()
            } else {
                context_paths(state, context)
            };
            if paths.is_empty() {
                return Err(AppError::new("no folder selected"));
            }
            transfer::begin_op(state, "upload");
            let result: Result<(u64, u64)> = async {
                let mut total = (0u64, 0u64);
                for path in paths {
                    let (ok, failed) =
                        transfer::upload_path(state, &path, false, true, false).await?;
                    total.0 += ok;
                    total.1 += failed;
                }
                Ok(total)
            }
            .await;
            match &result {
                Ok((ok, failed)) => transfer::end_op(state, *ok, *failed),
                Err(_) => transfer::end_op(state, 0, 1),
            }
            ui::schedule_render_remote(state);
            result.map(|(ok, failed)| Some(summary_text(state, ok, failed)))
        }
        "upload-project" => {
            let indices = all_entry_indices(state);
            transfer::begin_op(state, "upload project");
            let result: Result<(u64, u64)> = async {
                let mut total = (0u64, 0u64);
                for index in indices {
                    let (ok, failed) = transfer::upload_entry(state, index, false, true).await?;
                    total.0 += ok;
                    total.1 += failed;
                }
                Ok(total)
            }
            .await;
            match &result {
                Ok((ok, failed)) => transfer::end_op(state, *ok, *failed),
                Err(_) => transfer::end_op(state, 0, 1),
            }
            ui::schedule_render_remote(state);
            result.map(|(ok, failed)| Some(summary_text(state, ok, failed)))
        }
        "download-active-file" | "download-file" | "force-download" => {
            let force = action == "force-download";
            let paths = if action == "download-active-file" {
                state
                    .active_file
                    .lock()
                    .unwrap()
                    .clone()
                    .into_iter()
                    .collect()
            } else {
                context_paths(state, context)
            };
            if paths.is_empty() {
                return Err(AppError::new("no file selected"));
            }
            transfer::begin_op(state, "download");
            let result: Result<(u64, u64)> = async {
                let mut total = (0u64, 0u64);
                for path in paths {
                    let (ok, failed) = transfer::download_path(state, &path, force, true).await?;
                    total.0 += ok;
                    total.1 += failed;
                }
                Ok(total)
            }
            .await;
            match &result {
                Ok((ok, failed)) => transfer::end_op(state, *ok, *failed),
                Err(_) => transfer::end_op(state, 0, 1),
            }
            result.map(|(ok, failed)| Some(summary_text(state, ok, failed)))
        }
        "download-active-folder" | "download-folder" => {
            let paths: Vec<WsPath> = if action == "download-active-folder" {
                state
                    .active_file
                    .lock()
                    .unwrap()
                    .clone()
                    .and_then(|path| parent_ws(&path))
                    .into_iter()
                    .collect()
            } else {
                context_paths(state, context)
            };
            if paths.is_empty() {
                return Err(AppError::new("no folder selected"));
            }
            transfer::begin_op(state, "download");
            let result: Result<(u64, u64)> = async {
                let mut total = (0u64, 0u64);
                for path in paths {
                    let (ok, failed) = transfer::download_path(state, &path, false, true).await?;
                    total.0 += ok;
                    total.1 += failed;
                }
                Ok(total)
            }
            .await;
            match &result {
                Ok((ok, failed)) => transfer::end_op(state, *ok, *failed),
                Err(_) => transfer::end_op(state, 0, 1),
            }
            result.map(|(ok, failed)| Some(summary_text(state, ok, failed)))
        }
        "download-project" => {
            let indices = all_entry_indices(state);
            transfer::begin_op(state, "download project");
            let result: Result<(u64, u64)> = async {
                let mut total = (0u64, 0u64);
                for index in indices {
                    let (ok, failed) = transfer::download_entry(state, index, false, true).await?;
                    total.0 += ok;
                    total.1 += failed;
                }
                Ok(total)
            }
            .await;
            match &result {
                Ok((ok, failed)) => transfer::end_op(state, *ok, *failed),
                Err(_) => transfer::end_op(state, 0, 1),
            }
            result.map(|(ok, failed)| Some(summary_text(state, ok, failed)))
        }
        "upload-changed-files" => {
            let scope = match action_context_path(context) {
                Some(path) if !is_workspace_root(state, &path) => {
                    let (index, _cfg) = transfer::config_for_path(state, &path).await?;
                    Some(index)
                }
                _ => None,
            };
            transfer::begin_op(state, "git changes");
            let result = transfer::upload_git_changes(state, scope, true).await;
            match &result {
                Ok((ok, failed)) => transfer::end_op(state, *ok, *failed),
                Err(_) => transfer::end_op(state, 0, 1),
            }
            result.map(|(ok, failed)| Some(summary_text(state, ok, failed)))
        }
        "sync-local-to-remote" | "sync-remote-to-local" | "sync-both-directions" => {
            let direction = match action {
                "sync-local-to-remote" => SyncDirection::LocalToRemote,
                "sync-remote-to-local" => SyncDirection::RemoteToLocal,
                _ => SyncDirection::Both,
            };
            let indices = match action_context_path(context) {
                Some(path) if !is_workspace_root(state, &path) => {
                    let (index, _cfg) = transfer::config_for_path(state, &path).await?;
                    vec![index]
                }
                _ => all_entry_indices(state),
            };
            if indices.is_empty() {
                return Err(AppError::new("SFTP configuration not found"));
            }
            transfer::begin_op(state, "sync");
            let result = transfer::sync_entries(state, indices, direction, true).await;
            match &result {
                Ok(counts) => transfer::end_op(
                    state,
                    counts.uploaded + counts.downloaded + counts.deleted,
                    counts.failed,
                ),
                Err(_) => transfer::end_op(state, 0, 1),
            }
            ui::schedule_render_remote(state);
            result.map(|counts| {
                let message = if is_zh(state) {
                    format!(
                        "同步完成：上传 {}，下载 {}，删除 {}，失败 {}",
                        counts.uploaded, counts.downloaded, counts.deleted, counts.failed
                    )
                } else {
                    format!(
                        "Sync complete: {} up, {} down, {} deleted, {} failed",
                        counts.uploaded, counts.downloaded, counts.deleted, counts.failed
                    )
                };
                Some(message)
            })
        }
        _ => Err(AppError::new(format!("unknown action '{action}'"))),
    }
}

// Suppress unused import warnings for helpers referenced conditionally.
#[allow(dead_code)]
fn _keep_imports() {
    let _ = (
        DownloadOnOpen::Off,
        remote_join("", ""),
        ws_from_action_context,
    );
}
