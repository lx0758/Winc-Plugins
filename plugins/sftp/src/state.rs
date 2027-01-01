//! Shared plugin state, persisted workspace state and logging.

use crate::backend::{Prompter, RemoteBackend};
use crate::config::{Config, ConfigSet};
use crate::path::WsPath;
use crate::wapi;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use winc_plugin::Host;

#[derive(Debug, Clone, Default)]
pub struct InitInfo {
    pub workspace: Option<WsPath>,
    pub folders: Vec<WsPath>,
    pub window: u64,
    pub locale: String,
    pub requests: HashSet<String>,
}

#[derive(Debug, Clone)]
pub struct LoadedConfig {
    pub set: ConfigSet,
    pub source: &'static str,
    pub raw: String,
}

#[derive(Debug, Default)]
pub struct ConfigState {
    pub loaded: Option<LoadedConfig>,
    pub error: Option<String>,
    /// Whether a config load has been attempted; avoids re-reading a missing
    /// `.winc/sftp.json` on every action (which Winc logs as failed readFile).
    pub checked: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WsState {
    #[serde(default)]
    pub active_entry: Option<usize>,
}

#[derive(Debug, Default, Clone)]
pub struct TransferStats {
    pub active: usize,
    pub label: String,
    pub last_done: u64,
    pub last_failed: u64,
}

#[derive(Debug, Default)]
pub struct RemoteUiState {
    pub tab: Option<u64>,
    pub expanded: HashSet<String>,
    pub entries: HashMap<String, Vec<crate::backend::FileEntry>>,
    pub pagination: HashMap<String, usize>,
    pub selected: Option<String>,
    /// Last clicked tree item and time, used to detect double-click open on files.
    pub last_click: Option<(String, Instant)>,
    pub loading: HashSet<String>,
    pub error: Option<String>,
    pub entry_labels: Vec<String>,
    pub pending_open: Option<String>,
    pub pending_delete: Option<String>,
    /// Active remote-page operations (delete/download/upload/open/etc.).
    pub busy_count: usize,
    pub busy_label: String,
}

pub const DEFAULT_PAGE_SIZE: usize = 200;

impl RemoteUiState {
    pub fn reset_for_config(&mut self) {
        self.expanded.clear();
        self.entries.clear();
        self.pagination.clear();
        self.selected = None;
        self.last_click = None;
        self.loading.clear();
        self.error = None;
        self.pending_open = None;
        self.pending_delete = None;
    }
}

/// All mutable state shared between the synchronous Winc handler and async tasks.
pub struct AppState {
    pub host: RwLock<Option<Host>>,
    pub init: RwLock<InitInfo>,
    pub settings: RwLock<Value>,
    pub config: RwLock<ConfigState>,
    pub ws_states: Mutex<HashMap<String, WsState>>,
    pub secrets: Mutex<HashMap<String, String>>,
    pub connections: tokio::sync::Mutex<HashMap<String, Arc<dyn RemoteBackend>>>,
    pub remote_ui: Mutex<RemoteUiState>,
    pub transfer: Mutex<TransferStats>,
    pub cancel_generation: AtomicU64,
    pub save_debounce: Mutex<HashMap<String, u64>>,
    pub downloading: Mutex<HashSet<String>>,
    pub active_file: Mutex<Option<WsPath>>,
    pub prompt_lock: tokio::sync::Mutex<()>,
    pub runtime: tokio::runtime::Handle,
    state_path: PathBuf,
}

impl AppState {
    pub fn new(runtime: tokio::runtime::Handle) -> Self {
        let data_dir = dirs::data_local_dir()
            .or_else(dirs::config_dir)
            .unwrap_or_else(|| std::env::temp_dir())
            .join("winc-sftp");
        let state_path = data_dir.join("state.json");
        let ws_states = load_states(&state_path);
        Self {
            host: RwLock::new(None),
            init: RwLock::new(InitInfo::default()),
            settings: RwLock::new(Value::Object(Default::default())),
            config: RwLock::new(ConfigState::default()),
            ws_states: Mutex::new(ws_states),
            secrets: Mutex::new(HashMap::new()),
            connections: tokio::sync::Mutex::new(HashMap::new()),
            remote_ui: Mutex::new(RemoteUiState::default()),
            transfer: Mutex::new(TransferStats::default()),
            cancel_generation: AtomicU64::new(0),
            save_debounce: Mutex::new(HashMap::new()),
            downloading: Mutex::new(HashSet::new()),
            active_file: Mutex::new(None),
            prompt_lock: tokio::sync::Mutex::new(()),
            runtime,
            state_path,
        }
    }

    pub fn set_host(&self, host: Host) {
        *self.host.write().unwrap() = Some(host);
    }

    pub fn host(&self) -> Option<Host> {
        self.host.read().unwrap().clone()
    }

    pub fn require_host(&self) -> Result<Host, crate::error::AppError> {
        self.host()
            .ok_or_else(|| crate::error::AppError::new("Winc connection is not initialized yet"))
    }

    pub fn supports_request(&self, method: &str) -> bool {
        self.init.read().unwrap().requests.contains(method)
    }

    pub fn is_zh(&self) -> bool {
        self.init
            .read()
            .unwrap()
            .locale
            .to_ascii_lowercase()
            .starts_with("zh")
    }

    pub fn msg(&self, zh: impl Into<String>, en: impl Into<String>) -> String {
        if self.is_zh() { zh.into() } else { en.into() }
    }

    pub fn workspace(&self) -> Option<WsPath> {
        self.init.read().unwrap().workspace.clone()
    }

    pub fn workspace_key(&self) -> String {
        self.workspace()
            .map(|ws| ws.identity())
            .unwrap_or_else(|| "none".to_owned())
    }

    pub fn ws_state(&self) -> WsState {
        let key = self.workspace_key();
        self.ws_states
            .lock()
            .unwrap()
            .get(&key)
            .cloned()
            .unwrap_or_default()
    }

    pub fn update_ws_state(&self, edit: impl FnOnce(&mut WsState)) {
        let key = self.workspace_key();
        let snapshot = {
            let mut map = self.ws_states.lock().unwrap();
            let entry = map.entry(key).or_default();
            edit(entry);
            map.clone()
        };
        save_states(&self.state_path, &snapshot);
    }

    pub fn debug_enabled(&self) -> bool {
        self.settings
            .read()
            .unwrap()
            .get("debug")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn download_when_open_in_remote_explorer(&self) -> bool {
        self.settings
            .read()
            .unwrap()
            .get("downloadWhenOpenInRemoteExplorer")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    /// Write a log line to stderr; Winc captures plugin stderr per process run
    /// and exposes it in the built-in read-only plugin output tab.
    pub fn log(&self, level: &'static str, message: impl Into<String>) {
        let message = message.into();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let rem = now % 86_400;
        eprintln!(
            "[sftp] {:02}:{:02}:{:02} [{}] {}",
            rem / 3600,
            (rem % 3600) / 60,
            rem % 60,
            level,
            message
        );
    }

    pub fn debug_log(&self, message: impl Into<String>) {
        if self.debug_enabled() {
            self.log("debug", message);
        }
    }

    pub fn current_cancel_generation(&self) -> u64 {
        self.cancel_generation.load(Ordering::SeqCst)
    }

    pub fn cancel_all(&self) {
        self.cancel_generation.fetch_add(1, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self, generation: u64) -> bool {
        self.cancel_generation.load(Ordering::SeqCst) != generation
    }

    pub fn cached_secret(&self, key: &str) -> Option<String> {
        self.secrets.lock().unwrap().get(key).cloned()
    }

    pub fn cache_secret(&self, key: String, value: String) {
        self.secrets.lock().unwrap().insert(key, value);
    }

    pub async fn prompt_password(
        self: &Arc<Self>,
        title: &str,
        placeholder: &str,
        cache_key: Option<String>,
    ) -> Option<String> {
        let host = self.host()?;
        let _guard = self.prompt_lock.lock().await;
        let value = wapi::show_input(&host, title, placeholder, true).await?;
        if let Some(key) = cache_key {
            self.cache_secret(key, value.clone());
        }
        Some(value)
    }
}

/// Prompter implementation passed to backends. When `allow` is false (background
/// tasks such as auto-upload) prompts are refused because Winc only allows
/// interactive dialogs shortly after a real user action.
pub struct HostPrompter {
    pub state: Arc<AppState>,
    pub allow: bool,
}

#[async_trait]
impl Prompter for HostPrompter {
    async fn ask(&self, title: &str, placeholder: &str, password: bool) -> Option<String> {
        if !self.allow {
            return None;
        }
        let host = self.state.host()?;
        let _guard = self.state.prompt_lock.lock().await;
        wapi::show_input(&host, title, placeholder, password).await
    }

    async fn confirm(&self, title: &str, message: &str, yes: &str, no: &str) -> bool {
        if !self.allow {
            return false;
        }
        let Some(host) = self.state.host() else {
            return false;
        };
        let _guard = self.state.prompt_lock.lock().await;
        let items = vec![
            serde_json::json!({"label": yes, "detail": message}),
            serde_json::json!({"label": no}),
        ];
        // Default to the safe choice (no) so an accidental Enter never trusts a key.
        wapi::show_pick(&host, title, items, message, 1).await == Some(0)
    }

    fn allows_prompt(&self) -> bool {
        self.allow
    }

    fn log(&self, message: &str) {
        self.state.log("error", message.to_owned());
    }
}

fn state_file_path() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| std::env::temp_dir())
        .join("winc-sftp")
        .join("state.json")
}

fn load_states(path: &PathBuf) -> HashMap<String, WsState> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    serde_json::from_str::<HashMap<String, WsState>>(&text).unwrap_or_default()
}

fn save_states(path: &PathBuf, states: &HashMap<String, WsState>) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(states) {
        let _ = std::fs::write(path, text);
    }
}

/// Helper to resolve a specific configuration entry.
pub fn resolve_config(
    state: &AppState,
    entry_index: usize,
) -> Result<Config, crate::error::AppError> {
    let guard = state.config.read().unwrap();
    let loaded = guard
        .loaded
        .as_ref()
        .ok_or_else(|| crate::error::AppError::new("no SFTP configuration found"))?;
    loaded.set.resolve_entry(entry_index)
}

/// Resolve config for a workspace-relative file path.
pub fn resolve_config_for_rel(
    state: &AppState,
    rel_path: &str,
) -> Result<(usize, Config), crate::error::AppError> {
    let guard = state.config.read().unwrap();
    let loaded = guard
        .loaded
        .as_ref()
        .ok_or_else(|| crate::error::AppError::new("no SFTP configuration found"))?;
    let index = loaded
        .set
        .pick_entry(rel_path)
        .ok_or_else(|| crate::error::AppError::new("no SFTP configuration matches this path"))?;
    let config = loaded.set.resolve_entry(index)?;
    Ok((index, config))
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn status_refresh_pending() {
    // Placeholder for tests / callers that schedule status updates.
}

pub const TRANSFER_STATUS_ID: &str = "transfer";
pub const STATUS_ID: &str = "sftp";
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_for_config_clears_pending_confirmations() {
        let mut ui = RemoteUiState::default();
        ui.pending_open = Some("/a".into());
        ui.pending_delete = Some("/b".into());
        ui.selected = Some("/c".into());
        ui.reset_for_config();
        assert!(ui.pending_open.is_none());
        assert!(ui.pending_delete.is_none());
        assert!(ui.selected.is_none());
    }
}
