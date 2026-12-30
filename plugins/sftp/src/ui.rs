//! Page rendering and UI event handling for the remote explorer, log and actions pages.

use crate::backend::FileKind;
use crate::config::Config;
use crate::state::{AppState, DEFAULT_PAGE_SIZE, RemoteUiState};
use crate::transfer;
use crate::wapi;
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

fn op_summary(state: &AppState, ok: u64, failed: u64, zh: &str, en: &str) -> String {
    if failed > 0 {
        if state.is_zh() {
            format!("{zh}完成：成功 {ok} 项，失败 {failed} 项")
        } else {
            format!("{en}: {ok} ok, {failed} failed")
        }
    } else if state.is_zh() {
        format!("{zh}完成：{ok} 项")
    } else {
        format!("{en}: {ok} item(s)")
    }
}

fn icon_button(id: &str, icon: &str, tooltip: &str) -> Value {
    icon_button_state(id, icon, tooltip, false)
}

fn icon_button_state(id: &str, icon: &str, tooltip: &str, disabled: bool) -> Value {
    json!({
        "type": "button",
        "id": id,
        "icon": icon,
        "text": "",
        "compact": true,
        "subtle": true,
        "tooltip": tooltip,
        "disabled": disabled
    })
}

fn text_button(id: &str, text: &str, primary: bool, disabled: bool) -> Value {
    json!({
        "type": "button",
        "id": id,
        "text": text,
        "primary": primary,
        "disabled": disabled
    })
}

fn begin_remote_busy(state: &Arc<AppState>, label: impl Into<String>) {
    let mut ui = state.remote_ui.lock().unwrap();
    ui.busy_count += 1;
    ui.busy_label = label.into();
}

fn end_remote_busy(state: &Arc<AppState>) {
    let mut ui = state.remote_ui.lock().unwrap();
    ui.busy_count = ui.busy_count.saturating_sub(1);
    if ui.busy_count == 0 {
        ui.busy_label.clear();
    }
}

fn remote_busy_label(state: &AppState) -> Option<String> {
    let ui = state.remote_ui.lock().unwrap();
    (ui.busy_count > 0 && !ui.busy_label.is_empty()).then(|| ui.busy_label.clone())
}

fn is_remote_busy(state: &AppState) -> bool {
    state.remote_ui.lock().unwrap().busy_count > 0
}

fn remove_remote_cache_paths(ui: &mut RemoteUiState, paths: &[String]) {
    for path in paths {
        let prefix = format!("{path}/");
        for entries in ui.entries.values_mut() {
            entries.retain(|entry| entry.path != *path && !entry.path.starts_with(&prefix));
        }
        ui.entries
            .retain(|key, _| key != path && !key.starts_with(&prefix));
        ui.expanded
            .retain(|item| item != path && !item.starts_with(&prefix));
        ui.loading
            .retain(|item| item != path && !item.starts_with(&prefix));
        ui.pagination
            .retain(|item, _| item != path && !item.starts_with(&prefix));
        if ui
            .selected
            .as_deref()
            .is_some_and(|selected| selected == path || selected.starts_with(&prefix))
        {
            ui.selected = None;
        }
        if ui
            .pending_open
            .as_deref()
            .is_some_and(|open| open == path || open.starts_with(&prefix))
        {
            ui.pending_open = None;
        }
        if ui
            .pending_delete
            .as_deref()
            .is_some_and(|delete| delete == path || delete.starts_with(&prefix))
        {
            ui.pending_delete = None;
        }
    }
}

async fn reload_remote_dir(state: &Arc<AppState>, dir: &str) {
    match transfer::list_remote(state, dir, true).await {
        Ok(entries) => {
            let mut ui = state.remote_ui.lock().unwrap();
            ui.entries.insert(dir.to_owned(), entries);
            ui.error = None;
        }
        Err(err) => {
            state.log("error", format!("list {dir}: {}", err.0));
            let message = state.user_error(&err);
            let mut ui = state.remote_ui.lock().unwrap();
            ui.error = Some(message);
        }
    }
}

pub fn schedule_render_remote(state: &Arc<AppState>) {
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        render_remote(&state).await;
    });
}

fn spawn_load_dir(state: &Arc<AppState>, dir: String) {
    {
        let mut ui = state.remote_ui.lock().unwrap();
        if ui.loading.contains(&dir) {
            return;
        }
        ui.loading.insert(dir.clone());
    }
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        let result = transfer::list_remote(&state, &dir, true).await;
        {
            let mut ui = state.remote_ui.lock().unwrap();
            ui.loading.remove(&dir);
            match result {
                Ok(entries) => {
                    ui.entries.insert(dir.clone(), entries);
                    ui.error = None;
                }
                Err(err) => {
                    state.log("error", format!("list {dir}: {}", err.0));
                    ui.error = Some(state.user_error(&err));
                }
            }
        }
        render_remote(&state).await;
    });
}

/// Render the sidebar remote explorer page. The future is boxed with an
/// explicit `Send` bound so the load-render recursion through spawned tasks
/// type-checks without an opaque future cycle.
pub fn render_remote(state: &Arc<AppState>) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
    Box::pin(async move {
        let Some(host) = state.host() else {
            return;
        };
        let tab = state.remote_ui.lock().unwrap().tab;
        let nodes = build_remote_nodes(state).await;
        let mut params = json!({"page": "remote", "nodes": nodes});
        if let Some(tab) = tab {
            params["tab"] = json!(tab);
        }
        host.notify("winc/render", params);
    })
}

async fn build_remote_nodes(state: &Arc<AppState>) -> Vec<Value> {
    let host = match state.host() {
        Some(host) => host,
        None => {
            return vec![
                json!({"type":"text","text": state.msg("Winc 尚未就绪", "Winc not ready")}),
            ];
        }
    };
    if state.workspace_is_remote() {
        return vec![json!({"type":"box","gap":8,"children":[
            json!({"type":"heading","text":"SFTP"}),
            json!({"type":"text","muted":true,"text": state.msg(
                "SFTP 插件仅支持本地工作区，不支持 Winc SSH 远程工作区",
                "SFTP plugin only supports local workspaces, not Winc SSH remote workspaces"
            )})
        ]})];
    }
    let loaded = match state.load_config(false).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => {
            return vec![json!({"type":"box","gap":8,"children":[
                json!({"type":"heading","text":"SFTP"}),
                json!({"type":"text","muted":true,"text":host.tr("remote.no_config")})
            ]})];
        }
        Err(err) => {
            return vec![json!({"type":"box","gap":8,"children":[
                json!({"type":"heading","text":"SFTP"}),
                json!({"type":"text","tone":"error","text": state.msg(
                    format!("配置错误：{}", state.user_error(&err)),
                    format!("Config error: {}", state.user_error(&err)),
                )})
            ]})];
        }
    };
    let Some(workspace) = state.workspace() else {
        return vec![
            json!({"type":"text","tone":"error","text": state.msg("未打开工作区文件夹", "No workspace folder is open")}),
        ];
    };
    let entry_index = state.active_entry_index(&loaded);
    let cfg = match loaded.set.resolve_entry(entry_index) {
        Ok(cfg) => cfg,
        Err(err) => {
            return vec![json!({"type":"box","gap":8,"children":[
                json!({"type":"heading","text":"SFTP"}),
                json!({"type":"text","tone":"error","text": state.msg(
                    format!("配置错误：{}", state.user_error(&err)),
                    format!("Config error: {}", state.user_error(&err)),
                )})
            ]})];
        }
    };
    let root = state.remote_root(&workspace, &cfg);
    let entry_labels: Vec<String> = loaded
        .set
        .entries
        .iter()
        .map(crate::project::entry_label)
        .collect();

    let busy_label = remote_busy_label(state);
    let busy = busy_label.is_some();
    let mut head_children: Vec<Value> = Vec::new();
    if entry_labels.len() > 1 {
        head_children.push(json!({
            "type": "select",
            "id": "entry",
            "compact": true,
            "tooltip": host.tr("remote.entry"),
            "options": entry_labels,
            "value": entry_index
        }));
    }
    if entry_labels.len() <= 1 {
        let label = cfg
            .name
            .clone()
            .unwrap_or_else(|| format!("{}@{}", cfg.username, cfg.host));
        head_children.push(json!({"type":"text","mono":true,"text":label}));
    }
    head_children.push(icon_button_state(
        "tb-refresh",
        "winc:refresh",
        host.tr("remote.refresh"),
        busy,
    ));
    head_children.push(icon_button_state(
        "tb-upload",
        "winc:upload",
        host.tr("remote.upload"),
        busy,
    ));
    head_children.push(icon_button_state(
        "tb-newfile",
        "winc:file",
        host.tr("remote.new_file"),
        busy,
    ));
    head_children.push(icon_button_state(
        "tb-newfolder",
        "winc:folder",
        host.tr("remote.new_folder"),
        busy,
    ));
    let mut header_children = vec![
        json!({"type":"box","direction":"row","gap":6,"children":head_children}),
        json!({"type":"text","muted":true,"mono":true,"text":root}),
    ];
    if let Some(label) = &busy_label {
        header_children.push(json!({
            "type": "progress",
            "kind": "spinner",
            "text": label
        }));
    }
    let header = json!({"type":"box","gap":4,"children":header_children});

    // Load root entries if not cached yet.
    let need_root = {
        let mut ui = state.remote_ui.lock().unwrap();
        ui.entry_labels = entry_labels;
        if !ui.entries.contains_key(&root) && !ui.loading.contains(&root) {
            ui.loading.insert(root.clone());
            true
        } else {
            false
        }
    };
    if need_root {
        let state2 = state.clone();
        let dir = root.clone();
        let __rt = state.runtime.clone();

        __rt.spawn(async move {
            let result = transfer::list_remote(&state2, &dir, true).await;
            {
                let mut ui = state2.remote_ui.lock().unwrap();
                ui.loading.remove(&dir);
                match result {
                    Ok(entries) => {
                        ui.entries.insert(dir.clone(), entries);
                        ui.error = None;
                    }
                    Err(err) => {
                        state2.log("error", format!("list {dir}: {}", err.0));
                        ui.error = Some(state2.user_error(&err));
                    }
                }
            }
            render_remote(&state2).await;
        });
    }

    let mut body: Vec<Value> = Vec::new();
    let mut to_load: Vec<String> = Vec::new();
    {
        let mut ui = state.remote_ui.lock().unwrap();
        if ui.entries.contains_key(&root) {
            let items = build_tree_items(state, &host, &root, &mut ui, &mut to_load);
            body.push(json!({
                "type": "tree",
                "id": "remote-tree",
                "items": items,
                "selected": ui.selected
            }));
        } else {
            body.push(json!({
                "type": "text",
                "muted": true,
                "mono": true,
                "text": format!("… {}", host.tr("remote.loading"))
            }));
        }
    }
    for dir in to_load {
        spawn_load_dir(state, dir);
    }

    let selected = state.remote_ui.lock().unwrap().selected.clone();
    let (pending_open, pending_delete, error) = {
        let ui = state.remote_ui.lock().unwrap();
        (
            ui.pending_open.clone(),
            ui.pending_delete.clone(),
            ui.error.clone(),
        )
    };
    let mut footer: Vec<Value> = Vec::new();
    if let Some(path) = pending_open {
        footer.push(json!({"type":"box","direction":"row","gap":6,"children":[
            json!({"type":"text","text": format!("{}: {}", host.tr("remote.confirm_open"), path)}),
            text_button("ft-confirm-open", &host.tr("common.yes"), true, busy),
            text_button("ft-cancel-open", &host.tr("common.no"), false, busy)
        ]}));
    } else if let Some(path) = pending_delete {
        footer.push(json!({"type":"box","direction":"row","gap":6,"children":[
            json!({"type":"text","tone":"error","text": format!("{}: {}", host.tr("remote.confirm_delete"), path)}),
            text_button("ft-confirm-delete", &host.tr("common.delete"), true, busy),
            text_button("ft-cancel-delete", &host.tr("common.cancel"), false, busy)
        ]}));
    } else if let Some(path) = selected {
        let kind = entry_kind(state, &path);
        let is_dir = kind == Some(FileKind::Dir);
        let mut children: Vec<Value> = vec![json!({
            "type": "text",
            "muted": true,
            "mono": true,
            "text": format!("{}: {}", host.tr("remote.selected"), path)
        })];
        if is_dir {
            children.push(icon_button_state(
                "ft-sel-upload",
                "winc:upload",
                host.tr("remote.upload_here"),
                busy,
            ));
        } else {
            children.push(icon_button_state(
                "ft-sel-download",
                "winc:download",
                host.tr("remote.download"),
                busy,
            ));
            children.push(icon_button_state(
                "ft-sel-open",
                "winc:open",
                host.tr("remote.open"),
                busy,
            ));
            children.push(icon_button_state(
                "ft-sel-diff",
                "winc:diff",
                host.tr("remote.diff"),
                busy,
            ));
        }
        children.push(icon_button_state(
            "ft-sel-delete",
            "winc:delete",
            host.tr("common.delete"),
            busy,
        ));
        footer.push(json!({"type":"box","direction":"row","gap":6,"children":children}));
    }
    if let Some(error) = error {
        footer.push(json!({"type":"text","tone":"error","text": error}));
    }

    let dropzone = json!({
        "type": "box",
        "id": "dropzone",
        "drop": true,
        "grow": true,
        "gap": 2,
        "children": body
    });

    let mut page_children = vec![header, json!({"type":"separator"}), dropzone];
    if !footer.is_empty() {
        page_children.push(json!({"type":"separator"}));
        page_children.push(json!({"type":"box","gap":4,"children":footer}));
    }
    vec![json!({"type":"box","id":"remote-root","grow":true,"gap":8,"children":page_children})]
}

const TREE_MORE_PREFIX: &str = "__sftp_more__:";
const TREE_LOADING_PREFIX: &str = "__sftp_loading__:";

/// Build nested items for Winc's native `tree` node. Winc renders indentation,
/// folder icons, selection and keyboard navigation, so rows always align.
fn build_tree_items(
    state: &Arc<AppState>,
    host: &winc_plugin::Host,
    dir: &str,
    ui: &mut RemoteUiState,
    to_load: &mut Vec<String>,
) -> Vec<Value> {
    let entries = match ui.entries.get(dir) {
        Some(entries) => entries.clone(),
        None => return Vec::new(),
    };
    let limit = ui
        .pagination
        .get(dir)
        .copied()
        .unwrap_or(DEFAULT_PAGE_SIZE)
        .max(1);
    let mut items: Vec<Value> = Vec::new();
    for entry in entries.iter().take(limit) {
        let is_dir = entry.kind == FileKind::Dir;
        let icon = if is_dir {
            "winc:folder"
        } else if entry.kind == FileKind::Symlink {
            "winc:link"
        } else {
            "winc:file"
        };
        let mut item = json!({
            "id": entry.path,
            "text": entry.name,
            "icon": icon,
            "tooltip": entry.path
        });
        if is_dir {
            let expanded = ui.expanded.contains(&entry.path);
            item["expandable"] = json!(true);
            item["expanded"] = json!(expanded);
            if expanded {
                if ui.entries.contains_key(&entry.path) {
                    let children = build_tree_items(state, host, &entry.path, ui, to_load);
                    item["items"] = json!(children);
                } else {
                    item["items"] = json!([{
                        "id": format!("{TREE_LOADING_PREFIX}{}", entry.path),
                        "text": host.tr("remote.loading"),
                        "icon": "winc:file"
                    }]);
                    to_load.push(entry.path.clone());
                }
            }
        }
        items.push(item);
    }
    if entries.len() > limit {
        items.push(json!({
            "id": format!("{TREE_MORE_PREFIX}{dir}"),
            "text": format!("{} ({}/{})", host.tr("remote.show_more"), limit, entries.len())
        }));
    }
    items
}

fn selected_dir(state: &AppState) -> Option<String> {
    let selected = state.remote_ui.lock().unwrap().selected.clone()?;
    (entry_kind(state, &selected) == Some(FileKind::Dir)).then_some(selected)
}

fn entry_kind(state: &AppState, path: &str) -> Option<FileKind> {
    let ui = state.remote_ui.lock().unwrap();
    for entries in ui.entries.values() {
        if let Some(entry) = entries.iter().find(|e| e.path == path) {
            return Some(entry.kind);
        }
    }
    None
}

/// Handle `winc/click` events for the remote explorer page.
pub fn handle_remote_click(state: &Arc<AppState>, id: &str, item: Option<&str>) {
    if state.workspace_is_remote() {
        return;
    }
    if id == "remote-tree" {
        let Some(item) = item else { return };
        if let Some(dir) = item.strip_prefix(TREE_MORE_PREFIX) {
            {
                let mut ui = state.remote_ui.lock().unwrap();
                let entry = ui
                    .pagination
                    .entry(dir.to_owned())
                    .or_insert(DEFAULT_PAGE_SIZE);
                *entry += DEFAULT_PAGE_SIZE;
            }
            schedule_render_remote(state);
            return;
        }
        if item.starts_with(TREE_LOADING_PREFIX) {
            return;
        }
        let path = item.to_owned();
        if entry_kind(state, &path) != Some(FileKind::Dir) {
            let now = std::time::Instant::now();
            let double = {
                let mut ui = state.remote_ui.lock().unwrap();
                let double = ui.last_click.as_ref().is_some_and(|(last, at)| {
                    last == &path && now.duration_since(*at) < std::time::Duration::from_millis(600)
                });
                if double {
                    ui.last_click = None;
                } else {
                    ui.last_click = Some((path.clone(), now));
                }
                double
            };
            if double {
                state.remote_ui.lock().unwrap().selected = Some(path.clone());
                spawn_open_request(state, path, false);
                return;
            }
        }
        {
            let mut ui = state.remote_ui.lock().unwrap();
            ui.selected = Some(path);
        }
        schedule_render_remote(state);
        return;
    }
    if is_remote_busy(state) && (id.starts_with("tb-") || id.starts_with("ft-")) {
        return;
    }
    if id == "tb-refresh" {
        {
            let mut ui = state.remote_ui.lock().unwrap();
            ui.entries.clear();
            ui.error = None;
        }
        schedule_render_remote(state);
        return;
    }
    if id == "tb-upload" {
        spawn_upload_to_dir(state, selected_dir(state));
        return;
    }
    if id == "tb-newfile" || id == "tb-newfolder" {
        spawn_new_entry(state, id == "tb-newfolder");
        return;
    }
    let selected = state.remote_ui.lock().unwrap().selected.clone();
    match id {
        "ft-sel-download" => {
            if let Some(path) = selected {
                spawn_download(state, path, false);
            }
        }
        "ft-sel-open" => {
            if let Some(path) = selected {
                spawn_open_request(state, path, false);
            }
        }
        "ft-sel-diff" => {
            if let Some(path) = selected {
                spawn_diff(state, path);
            }
        }
        "ft-sel-delete" => {
            if let Some(path) = selected {
                state.remote_ui.lock().unwrap().pending_delete = Some(path);
                schedule_render_remote(state);
            }
        }
        "ft-sel-upload" => {
            if let Some(path) = selected {
                spawn_upload_to_dir(state, Some(path));
            }
        }
        "ft-confirm-open" => {
            let path = state.remote_ui.lock().unwrap().pending_open.take();
            if let Some(path) = path {
                spawn_open_actual(state, path, false);
            }
        }
        "ft-cancel-open" => {
            state.remote_ui.lock().unwrap().pending_open = None;
            schedule_render_remote(state);
        }
        "ft-confirm-delete" => {
            let path = state.remote_ui.lock().unwrap().pending_delete.take();
            if let Some(path) = path {
                {
                    let mut ui = state.remote_ui.lock().unwrap();
                    if ui.selected.as_deref() == Some(path.as_str()) {
                        ui.selected = None;
                    }
                }
                spawn_delete(state, vec![path]);
            }
        }
        "ft-cancel-delete" => {
            state.remote_ui.lock().unwrap().pending_delete = None;
            schedule_render_remote(state);
        }
        _ => {}
    }
}

/// Handle `winc/change` events for the remote explorer page.
pub fn handle_remote_change(
    state: &Arc<AppState>,
    id: &str,
    property: &str,
    value: &Value,
    item: Option<&str>,
) {
    if state.workspace_is_remote() {
        return;
    }
    if id == "entry" {
        let index = value.as_u64().unwrap_or(0) as usize;
        state.update_ws_state(|ws| ws.active_entry = Some(index));
        {
            let mut ui = state.remote_ui.lock().unwrap();
            ui.reset_for_config();
        }
        state.update_status();
        schedule_render_remote(state);
        return;
    }
    if id == "remote-tree" {
        match property {
            "expanded" => {
                let Some(path) = item else { return };
                let open = value.as_bool().unwrap_or(false);
                let need_load = {
                    let mut ui = state.remote_ui.lock().unwrap();
                    if open {
                        ui.expanded.insert(path.to_owned());
                        !ui.entries.contains_key(path) && !ui.loading.contains(path)
                    } else {
                        ui.expanded.remove(path);
                        false
                    }
                };
                if need_load {
                    spawn_load_dir(state, path.to_owned());
                }
                schedule_render_remote(state);
            }
            "selected" => {
                let Some(path) = value.as_str() else { return };
                if path.starts_with(TREE_MORE_PREFIX) || path.starts_with(TREE_LOADING_PREFIX) {
                    return;
                }
                let changed = {
                    let mut ui = state.remote_ui.lock().unwrap();
                    if ui.selected.as_deref() == Some(path) {
                        false
                    } else {
                        ui.selected = Some(path.to_owned());
                        true
                    }
                };
                if changed {
                    schedule_render_remote(state);
                }
            }
            _ => {}
        }
    }
}

/// Handle `winc/drop` events on rows or the root drop zone.
pub fn handle_remote_drop(
    state: &Arc<AppState>,
    id: &str,
    mut paths: Vec<String>,
    mut folders: Vec<String>,
) {
    if state.workspace_is_remote() {
        return;
    }
    let target = if id == "dropzone" || id == "remote-root" {
        selected_dir(state)
    } else {
        None
    };
    // `paths` may contain both files and directories.
    let mut files = Vec::new();
    for path in paths.drain(..) {
        if std::path::Path::new(&path).is_dir() {
            folders.push(path);
        } else {
            files.push(WsPathLocal::from(path));
        }
    }
    let folder_paths: Vec<std::path::PathBuf> =
        folders.into_iter().map(std::path::PathBuf::from).collect();
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        let dir = match target {
            Some(path) => path,
            None => match transfer::context_for_entry(&state, 0, true).await {
                Ok(ctx) => ctx.remote_root,
                Err(err) => {
                    state.notify_failure("上传失败", "upload failed", &err);
                    return;
                }
            },
        };
        transfer::begin_op(&state, "upload");
        match transfer::upload_local_files_to_remote_dir(
            &state,
            &dir,
            files.into_iter().map(|p| p.0).collect(),
            folder_paths,
            true,
        )
        .await
        {
            Ok((ok, failed)) => {
                transfer::end_op(&state, ok, failed);
                let msg = op_summary(&state, ok, failed, "上传", "Upload complete");
                if failed > 0 {
                    state.notify_error(msg)
                } else {
                    state.notify_info(msg)
                }
            }
            Err(err) => {
                transfer::end_op(&state, 0, 1);
                state.notify_failure("上传失败", "upload failed", &err)
            }
        }
        render_remote(&state).await;
    });
}

struct WsPathLocal(crate::path::WsPath);
impl From<String> for WsPathLocal {
    fn from(path: String) -> Self {
        Self(crate::path::WsPath::Local(path))
    }
}

fn spawn_download(state: &Arc<AppState>, path: String, force: bool) {
    begin_remote_busy(
        state,
        state.msg(
            format!("正在下载 {}…", crate::path::remote_name(&path)),
            format!("Downloading {}…", crate::path::remote_name(&path)),
        ),
    );
    schedule_render_remote(state);
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        transfer::begin_op(&state, "download");
        match transfer::download_remote_rel(&state, &path, true, force).await {
            Ok(()) => {
                transfer::end_op(&state, 1, 0);
                state.notify_info(state.msg(
                    format!("下载完成：{}", crate::path::remote_name(&path)),
                    format!("Download complete: {}", crate::path::remote_name(&path)),
                ))
            }
            Err(err) => {
                transfer::end_op(&state, 0, 1);
                state.notify_failure("下载失败", "download failed", &err)
            }
        }
        end_remote_busy(&state);
        render_remote(&state).await;
    });
}

fn spawn_delete(state: &Arc<AppState>, paths: Vec<String>) {
    begin_remote_busy(state, state.msg("正在删除…", "Deleting…"));
    schedule_render_remote(state);
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        transfer::begin_op(&state, "delete");
        let mut ok = 0u64;
        let mut failed = 0u64;
        let mut deleted: Vec<String> = Vec::new();
        let mut parents: std::collections::HashSet<String> = std::collections::HashSet::new();
        for path in paths {
            match transfer::delete_remote_path_for_ui(&state, &path, true).await {
                Ok(()) => {
                    ok += 1;
                    deleted.push(path);
                }
                Err(err) => {
                    failed += 1;
                    state.log("error", format!("delete {path} failed: {err}"));
                }
            }
        }
        transfer::end_op(&state, ok, failed);
        for path in &deleted {
            parents.insert(crate::path::remote_parent(path));
        }
        if !deleted.is_empty() {
            let mut ui = state.remote_ui.lock().unwrap();
            remove_remote_cache_paths(&mut ui, &deleted);
        }
        // Render immediately so the removed rows disappear even before reload.
        render_remote(&state).await;
        for parent in parents {
            reload_remote_dir(&state, &parent).await;
        }
        end_remote_busy(&state);
        let msg = op_summary(&state, ok, failed, "删除", "Delete complete");
        if failed > 0 {
            state.notify_error(msg)
        } else {
            state.notify_info(msg)
        }
        render_remote(&state).await;
    });
}

fn spawn_open_request(state: &Arc<AppState>, path: String, _force: bool) {
    begin_remote_busy(state, state.msg("正在打开…", "Opening…"));
    schedule_render_remote(state);
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        let cfg = match resolve_remote_cfg(&state, &path).await {
            Ok(cfg) => cfg,
            Err(err) => {
                state.notify_failure("打开失败", "open failed", &err);
                end_remote_busy(&state);
                render_remote(&state).await;
                return;
            }
        };
        if cfg.download_on_open == crate::config::DownloadOnOpen::Confirm {
            state.remote_ui.lock().unwrap().pending_open = Some(path);
            end_remote_busy(&state);
            render_remote(&state).await;
            return;
        }
        open_actual(&state, &path, &cfg).await;
        end_remote_busy(&state);
        render_remote(&state).await;
    });
}

fn spawn_open_actual(state: &Arc<AppState>, path: String, _view_only: bool) {
    begin_remote_busy(state, state.msg("正在打开…", "Opening…"));
    schedule_render_remote(state);
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        let cfg = match resolve_remote_cfg(&state, &path).await {
            Ok(cfg) => cfg,
            Err(err) => {
                state.notify_failure("打开失败", "open failed", &err);
                end_remote_busy(&state);
                render_remote(&state).await;
                return;
            }
        };
        open_actual(&state, &path, &cfg).await;
        end_remote_busy(&state);
        render_remote(&state).await;
    });
}

async fn resolve_remote_cfg(
    state: &Arc<AppState>,
    path: &str,
) -> Result<Config, crate::error::AppError> {
    let ctx = transfer::context_for_remote(state, path, false).await?;
    Ok(ctx.cfg)
}

async fn open_actual(state: &Arc<AppState>, path: &str, cfg: &Config) {
    let host = match state.require_host() {
        Ok(host) => host,
        Err(err) => {
            state.notify_failure("操作失败", "operation failed", &err);
            return;
        }
    };
    let view_only = state.download_when_open_in_remote_explorer()
        || cfg.download_on_open == crate::config::DownloadOnOpen::Off;
    let mapped = transfer::open_remote_file(state, path, !view_only).await;
    let local = match mapped {
        Ok(local) => local,
        Err(err) => {
            state.notify_failure("打开失败", "open failed", &err);
            return;
        }
    };
    match wapi::open_file(&host, &local, None, view_only).await {
        Ok(()) => state.debug_log(format!("opened remote file {path}")),
        Err(err) => state.notify_failure("打开失败", "open failed", &err),
    }
}

fn spawn_diff(state: &Arc<AppState>, path: String) {
    begin_remote_busy(state, state.msg("正在对比…", "Comparing…"));
    schedule_render_remote(state);
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        let host = match state.require_host() {
            Ok(host) => host,
            Err(err) => {
                state.notify_failure("对比失败", "diff failed", &err);
                end_remote_busy(&state);
                render_remote(&state).await;
                return;
            }
        };
        match transfer::diff_remote_file(&state, &path, false).await {
            Ok((left_title, left, right_title, right)) => {
                let title = state.msg(
                    format!("对比：{}", crate::path::remote_name(&path)),
                    format!("Diff: {}", crate::path::remote_name(&path)),
                );
                if let Err(err) =
                    wapi::show_diff(&host, &title, &left_title, &left, &right_title, &right).await
                {
                    let err = crate::error::AppError::new(err.0);
                    state.notify_failure("对比失败", "diff failed", &err);
                }
            }
            Err(err) => state.notify_failure("对比失败", "diff failed", &err),
        }
        end_remote_busy(&state);
        render_remote(&state).await;
    });
}

fn spawn_upload_to_dir(state: &Arc<AppState>, target_dir: Option<String>) {
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        let host = match state.require_host() {
            Ok(host) => host,
            Err(err) => {
                state.notify_failure("上传失败", "upload failed", &err);
                return;
            }
        };
        let dir = match target_dir {
            Some(dir) => dir,
            None => match transfer::context_for_entry(&state, 0, true).await {
                Ok(ctx) => ctx.remote_root,
                Err(err) => {
                    state.notify_failure("上传失败", "upload failed", &err);
                    return;
                }
            },
        };
        let paths = wapi::choose_files(&host, host.tr("dialog.choose_upload"), true).await;
        if paths.is_empty() {
            return;
        }
        begin_remote_busy(&state, state.msg("正在上传…", "Uploading…"));
        render_remote(&state).await;
        let files: Vec<crate::path::WsPath> =
            paths.into_iter().map(crate::path::WsPath::Local).collect();
        transfer::begin_op(&state, "upload");
        match transfer::upload_local_files_to_remote_dir(&state, &dir, files, Vec::new(), true)
            .await
        {
            Ok((ok, failed)) => {
                transfer::end_op(&state, ok, failed);
                let msg = op_summary(&state, ok, failed, "上传", "Upload complete");
                if failed > 0 {
                    state.notify_error(msg)
                } else {
                    state.notify_info(msg)
                }
            }
            Err(err) => {
                transfer::end_op(&state, 0, 1);
                state.notify_failure("上传失败", "upload failed", &err)
            }
        }
        end_remote_busy(&state);
        render_remote(&state).await;
    });
}

fn spawn_new_entry(state: &Arc<AppState>, is_dir: bool) {
    let state = state.clone();
    let __rt = state.runtime.clone();

    __rt.spawn(async move {
        let host = match state.require_host() {
            Ok(host) => host,
            Err(err) => {
                state.notify_failure("对比失败", "diff failed", &err);
                return;
            }
        };
        let ctx = match transfer::context_for_entry(&state, 0, true).await {
            Ok(ctx) => ctx,
            Err(err) => {
                state.notify_failure("新建失败", "create failed", &err);
                return;
            }
        };
        let selected = state.remote_ui.lock().unwrap().selected.clone();
        let parent = selected
            .filter(|path| entry_kind(&state, path) == Some(FileKind::Dir))
            .unwrap_or(ctx.remote_root.clone());
        let title = host.tr(if is_dir {
            "dialog.new_folder_title"
        } else {
            "dialog.new_file_title"
        });
        let placeholder = host.tr("dialog.name_placeholder");
        let value = wapi::show_input(&host, title, placeholder, false).await;
        let Some(name) = value else {
            return;
        };
        begin_remote_busy(
            &state,
            state.msg(
                if is_dir {
                    "正在新建文件夹…"
                } else {
                    "正在新建文件…"
                },
                if is_dir {
                    "Creating folder…"
                } else {
                    "Creating file…"
                },
            ),
        );
        render_remote(&state).await;
        match transfer::create_remote_entry(&state, &parent, &name, is_dir, true).await {
            Ok(path) => state
                .notify_info(state.msg(format!("创建完成：{path}"), format!("Created: {path}"))),
            Err(err) => state.notify_failure("新建失败", "create failed", &err),
        }
        reload_remote_dir(&state, &parent).await;
        end_remote_busy(&state);
        render_remote(&state).await;
    });
}

// ---------------------------------------------------------------------------
// Log page and actions page
// ---------------------------------------------------------------------------

fn format_time(seconds: u64) -> String {
    let rem = seconds % 86_400;
    format!("{:02}:{:02}:{:02}", rem / 3600, (rem % 3600) / 60, rem % 60)
}

pub fn render_log(state: &Arc<AppState>) {
    let Some(host) = state.host() else {
        return;
    };
    let tabs = state.log_tabs.lock().unwrap().clone();
    let entries = state.log.lock().unwrap().clone();
    let mut lines: Vec<Value> = Vec::new();
    if entries.is_empty() {
        lines.push(json!({"type":"text","muted":true,"text":host.tr("log.empty")}));
    }
    for entry in entries.iter().rev().take(300).rev() {
        lines.push(json!({
            "type": "text",
            "mono": true,
            "tone": if entry.level == "error" { "error" } else if entry.level == "warn" { "warning" } else { "default" },
            "text": format!("{} [{}] {}", format_time(entry.seconds), entry.level, entry.message)
        }));
    }
    let nodes = vec![json!({
        "type": "box",
        "id": "log-root",
        "grow": true,
        "gap": 8,
        "children": [
            json!({"type":"box","direction":"row","gap":6,"children":[
                json!({"type":"heading","text": host.tr("page.log")}),
                json!({"type":"button","id":"log-refresh","icon":"winc:refresh","compact":true,"subtle":true,"text":"","tooltip": host.tr("log.refresh")}),
                json!({"type":"button","id":"log-clear","icon":"winc:delete","compact":true,"subtle":true,"text":"","tooltip": host.tr("log.clear")})
            ]}),
            json!({"type":"separator"}),
            json!({"type":"box","gap":2,"children":lines})
        ]
    })];
    for tab in tabs {
        host.notify("winc/render", json!({"page":"log","tab":tab,"nodes":nodes}));
    }
}

pub fn render_actions(state: &Arc<AppState>) {
    let Some(host) = state.host() else {
        return;
    };
    let tabs = state.action_tabs.lock().unwrap().clone();
    if state.workspace_is_remote() {
        let nodes = vec![json!({
            "type": "box",
            "id": "actions-root",
            "gap": 8,
            "children": [
                json!({"type":"heading","text": host.tr("page.actions")}),
                json!({"type":"text","muted":true,"text": state.msg(
                    "SFTP 插件仅支持本地工作区，不支持 Winc SSH 远程工作区",
                    "SFTP plugin only supports local workspaces, not Winc SSH remote workspaces"
                )})
            ]
        })];
        for tab in tabs {
            host.notify(
                "winc/render",
                json!({"page":"actions","tab":tab,"nodes":nodes}),
            );
        }
        return;
    }
    let actions: &[&str] = &[
        "config",
        "upload-active-file",
        "download-active-file",
        "upload-active-folder",
        "download-active-folder",
        "upload-project",
        "download-project",
        "force-upload",
        "force-download",
        "upload-changed-files",
        "sync-local-to-remote",
        "sync-remote-to-local",
        "sync-both-directions",
        "cancel-all-transfers",
        "toggle-auto-upload",
        "refresh-remote",
    ];
    let mut buttons = Vec::new();
    for action in actions {
        let key = format!("action.{action}");
        let label = host.tr(&key);
        let text = if label == key {
            (*action).to_owned()
        } else {
            label.to_owned()
        };
        buttons.push(json!({
            "type": "button",
            "id": format!("act-{action}"),
            "text": text,
            "subtle": true
        }));
    }
    let nodes = vec![json!({
        "type": "box",
        "id": "actions-root",
        "grow": true,
        "gap": 10,
        "children": [
            json!({"type":"heading","text": host.tr("page.actions")}),
            json!({"type":"text","muted":true,"text": host.tr("actions.hint")}),
            json!({"type":"separator"}),
            json!({"type":"box","gap":6,"children":buttons})
        ]
    })];
    for tab in tabs {
        host.notify(
            "winc/render",
            json!({"page":"actions","tab":tab,"nodes":nodes}),
        );
    }
}

pub fn handle_log_click(state: &Arc<AppState>, id: &str) {
    match id {
        "log-refresh" => render_log(state),
        "log-clear" => {
            state.log.lock().unwrap().clear();
            render_log(state);
        }
        _ => {}
    }
}

pub fn handle_actions_click(state: &Arc<AppState>, id: &str) -> Option<String> {
    let action = id.strip_prefix("act-")?;
    let _ = state;
    Some(action.to_owned())
}
