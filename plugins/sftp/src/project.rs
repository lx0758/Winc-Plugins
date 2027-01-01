//! Project-level orchestration: config discovery, SSH config, credential prompts
//! and backend connection management.

use crate::backend::RemoteBackend;
use crate::backend::ftp::{FtpBackend, FtpSettings};
use crate::backend::local::LocalBackend;
use crate::backend::sftp::{SftpBackend, SftpLink, SftpSettings};
use crate::config::{Config, ConfigEntry, ConfigSet, InteractiveAuth, Passphrase, Protocol};
use crate::error::{AppError, Result};
use crate::path::{WsPath, in_context, normalize_context};
use crate::state::{AppState, HostPrompter, LoadedConfig};
use crate::wapi;
use serde_json::{Value, json};
use std::sync::Arc;

pub const WINC_CONFIG_PATH: &str = ".winc/sftp.json";
pub const VSCODE_CONFIG_PATH: &str = ".vscode/sftp.json";

impl AppState {
    /// The plugin currently supports local Winc workspaces only.
    pub fn workspace_is_remote(&self) -> bool {
        matches!(self.workspace(), Some(WsPath::Remote { .. }))
    }

    /// Read and parse the project configuration from Winc workspace files.
    pub async fn load_config(self: &Arc<Self>, force: bool) -> Result<Option<LoadedConfig>> {
        if self.workspace_is_remote() {
            let mut guard = self.config.write().unwrap();
            guard.checked = true;
            guard.loaded = None;
            guard.error = None;
            return Ok(None);
        }
        if !force {
            let guard = self.config.read().unwrap();
            if guard.checked {
                if let Some(loaded) = &guard.loaded {
                    return Ok(Some(loaded.clone()));
                }
                if let Some(error) = &guard.error {
                    return Err(AppError::new(error.clone()));
                }
                return Ok(None);
            }
        }
        let Some(workspace) = self.workspace() else {
            let mut guard = self.config.write().unwrap();
            guard.checked = true;
            guard.loaded = None;
            guard.error = Some("no workspace folder is open".into());
            return Ok(None);
        };
        let host = self.require_host()?;
        let winc_path = workspace.join_rel(WINC_CONFIG_PATH);
        let vscode_path = workspace.join_rel(VSCODE_CONFIG_PATH);
        let (source, raw) = match wapi::read_file(&host, &winc_path, false).await {
            Ok(bytes) => (
                WINC_CONFIG_PATH,
                String::from_utf8_lossy(&bytes).into_owned(),
            ),
            Err(_) => match wapi::read_file(&host, &vscode_path, false).await {
                Ok(bytes) => (
                    VSCODE_CONFIG_PATH,
                    String::from_utf8_lossy(&bytes).into_owned(),
                ),
                Err(_) => {
                    let mut guard = self.config.write().unwrap();
                    guard.checked = true;
                    guard.loaded = None;
                    guard.error = None;
                    return Ok(None);
                }
            },
        };
        match ConfigSet::parse(&raw) {
            Ok(set) => {
                let loaded = LoadedConfig { set, source, raw };
                let mut guard = self.config.write().unwrap();
                guard.checked = true;
                guard.loaded = Some(loaded.clone());
                guard.error = None;
                Ok(Some(loaded))
            }
            Err(err) => {
                let message = format!("{source}: {err}");
                let mut guard = self.config.write().unwrap();
                guard.checked = true;
                guard.loaded = None;
                guard.error = Some(message.clone());
                Err(AppError::new(message))
            }
        }
    }

    /// Re-read config after workspace changes and update status/UI.
    pub async fn reload_workspace_config(self: &Arc<Self>) {
        if let Err(err) = self.load_config(true).await {
            self.log("error", format!("SFTP config: {}", err.0));
        }
        {
            let mut ui = self.remote_ui.lock().unwrap();
            ui.reset_for_config();
        }
        self.sync_watchers().await;
        self.update_status();
    }

    /// Register (or clear) the workspace file watch patterns with Winc for
    /// configs that enable `watcher.files`.
    pub async fn sync_watchers(self: &Arc<Self>) {
        if self.workspace_is_remote() {
            if let Ok(host) = self.require_host() {
                let _ = wapi::rpc_raw(
                    &host,
                    "winc/watchFiles",
                    json!({"patterns": Value::Null}),
                    std::time::Duration::from_secs(5),
                )
                .await;
            }
            return;
        }
        let mut patterns: Vec<String> = Vec::new();
        let mut invalid: Vec<(String, String)> = Vec::new();
        {
            let guard = self.config.read().unwrap();
            if let Some(loaded) = &guard.loaded {
                for entry in &loaded.set.entries {
                    let Some(raw) = entry
                        .root
                        .get("watcher")
                        .and_then(|w| w.get("files"))
                        .and_then(|f| f.as_str())
                    else {
                        continue;
                    };
                    let pattern = raw.trim().to_owned();
                    if pattern.is_empty() || patterns.contains(&pattern) {
                        continue;
                    }
                    match globset::Glob::new(&pattern) {
                        Ok(_) => patterns.push(pattern),
                        Err(err) => invalid.push((pattern, err.to_string())),
                    }
                }
            }
        }
        for (pattern, err) in invalid {
            self.log(
                "warn",
                format!("invalid watcher.files pattern '{pattern}': {err}"),
            );
        }
        let Ok(host) = self.require_host() else {
            return;
        };
        let has_config = self.config.read().unwrap().loaded.is_some();
        let params = if !has_config {
            json!({"patterns": Value::Null})
        } else {
            // A harmless pattern keeps the watch subscription active so Winc
            // does not idle-exit the plugin process; the status bar is now
            // used only to show active work.
            patterns.push(".winc/.sftp-keepalive".to_owned());
            json!({"patterns": patterns})
        };
        if let Err((_, message)) = crate::wapi::rpc_raw(
            &host,
            "winc/watchFiles",
            params,
            std::time::Duration::from_secs(10),
        )
        .await
        {
            self.log("warn", format!("winc/watchFiles failed: {message}"));
        }
    }

    /// Index of the currently selected configuration entry (multi-config array).
    pub fn active_entry_index(&self, loaded: &LoadedConfig) -> usize {
        let count = loaded.set.entries.len();
        if count == 0 {
            return 0;
        }
        self.ws_state()
            .active_entry
            .unwrap_or(0)
            .min(count.saturating_sub(1))
    }

    /// Build a connection backend for the given config, reusing cached connections.
    pub async fn backend_for(
        self: &Arc<Self>,
        cfg: &Config,
        allow_prompt: bool,
    ) -> Result<Arc<dyn RemoteBackend>> {
        let identity = cfg.connection_identity();
        {
            let connections = self.connections.lock().await;
            if let Some(existing) = connections.get(&identity) {
                return Ok(existing.clone());
            }
        }
        let backend: Arc<dyn RemoteBackend> = match cfg.protocol {
            Protocol::Local => Arc::new(LocalBackend::new()),
            Protocol::Ftp => {
                let password = self.resolve_ftp_password(cfg, allow_prompt).await?;
                let settings = FtpSettings {
                    host: cfg.host.clone(),
                    port: cfg.port,
                    username: cfg.username.clone(),
                    password,
                    secure: cfg.secure,
                    reject_unauthorized: cfg.secure_options.reject_unauthorized,
                    ca: cfg.secure_options.ca.clone(),
                    passive: cfg.passive,
                    timeout_ms: cfg.connect_timeout_ms,
                };
                Arc::new(FtpBackend::new(settings))
            }
            Protocol::Sftp => {
                let settings = self.build_sftp_settings(cfg, allow_prompt).await?;
                Arc::new(SftpBackend::new(settings))
            }
        };
        let mut connections = self.connections.lock().await;
        if let Some(existing) = connections.get(&identity) {
            return Ok(existing.clone());
        }
        connections.insert(identity, backend.clone());
        Ok(backend)
    }

    async fn resolve_ftp_password(
        self: &Arc<Self>,
        cfg: &Config,
        allow_prompt: bool,
    ) -> Result<String> {
        if let Some(password) = &cfg.password {
            return Ok(password.clone());
        }
        let cache_key = format!("{}|password", cfg.connection_identity());
        if let Some(password) = self.cached_secret(&cache_key) {
            return Ok(password);
        }
        if allow_prompt {
            let title = self.msg(
                format!("请输入 {}@{} 的密码", cfg.username, cfg.host),
                format!("Enter password for {}@{}", cfg.username, cfg.host),
            );
            if let Some(password) = self.prompt_password(&title, "", Some(cache_key)).await {
                return Ok(password);
            }
        }
        Err(AppError::new(format!(
            "password is required for {}@{}",
            cfg.username, cfg.host
        )))
    }

    async fn build_sftp_settings(
        self: &Arc<Self>,
        cfg: &Config,
        allow_prompt: bool,
    ) -> Result<SftpSettings> {
        let identity = cfg.connection_identity();
        let mut target_cfg = cfg.clone();

        // Merge matching ~/.ssh/config entry when available.
        let ssh_config_path = cfg
            .ssh_config_path
            .clone()
            .unwrap_or_else(|| "~/.ssh/config".to_owned());
        if let Ok(text) = self.read_local_text(&ssh_config_path).await
            && let Some(entry) = lookup_ssh_config(&text, &cfg.host)
        {
            if let Some(hostname) = entry.hostname {
                target_cfg.host = hostname;
            }
            if let Some(port) = entry.port
                && cfg.port == 22
            {
                target_cfg.port = port;
            }
            if target_cfg.private_key_path.is_none()
                && let Some(identity_file) = entry.identity_file
            {
                target_cfg.private_key_path = Some(identity_file);
            }
        }

        let prompter = Arc::new(HostPrompter {
            state: self.clone(),
            allow: allow_prompt,
        });

        let target = self
            .resolve_sftp_link(
                &target_cfg,
                &identity,
                true,
                allow_prompt,
                true,
                prompter.clone(),
            )
            .await?;
        let mut hops = Vec::new();
        for (index, hop) in cfg.hop.iter().enumerate() {
            let hop_cfg = Config {
                host: hop.host.clone(),
                port: hop.port,
                username: hop.username.clone(),
                password: hop.password.clone(),
                private_key_path: hop.private_key_path.clone(),
                passphrase: hop.passphrase.clone(),
                agent: hop.agent.clone(),
                interactive_auth: hop.interactive_auth.clone(),
                ..cfg.clone()
            };
            let hop_identity = format!("hop:{}@{}:{}", hop.host, hop.username, hop.port);
            let link = self
                .resolve_sftp_link(
                    &hop_cfg,
                    &hop_identity,
                    index == 0,
                    allow_prompt,
                    false,
                    prompter.clone(),
                )
                .await?;
            hops.push(link);
        }

        Ok(SftpSettings {
            target,
            hops,
            connect_timeout_ms: cfg.connect_timeout_ms,
            limit_open_files: cfg.effective_limit_open_files(),
            algorithms: cfg.algorithms.clone(),
            prompt: prompter,
            zh: self.is_zh(),
        })
    }

    async fn resolve_sftp_link(
        self: &Arc<Self>,
        cfg: &Config,
        identity: &str,
        preload_key: bool,
        allow_prompt: bool,
        is_target: bool,
        _prompter: Arc<HostPrompter>,
    ) -> Result<SftpLink> {
        let mut password = cfg.password.clone();
        let has_other_auth = cfg.private_key_path.is_some()
            || cfg.agent.is_some()
            || !matches!(cfg.interactive_auth, InteractiveAuth::Off);
        let password_cache_key = format!("{identity}|password");
        if password.is_none() && !has_other_auth {
            if let Some(cached) = self.cached_secret(&password_cache_key) {
                password = Some(cached);
            } else if allow_prompt {
                let title = self.msg(
                    format!("请输入 {}@{} 的密码", cfg.username, cfg.host),
                    format!("Enter password for {}@{}", cfg.username, cfg.host),
                );
                password = self
                    .prompt_password(&title, "", Some(password_cache_key))
                    .await;
                if password.is_none() {
                    return Err(AppError::new("password prompt cancelled"));
                }
            }
        }

        let mut passphrase = cfg.passphrase.clone();
        if matches!(passphrase, Some(Passphrase::Prompt)) {
            let cache_key = format!("{identity}|passphrase");
            if let Some(cached) = self.cached_secret(&cache_key) {
                passphrase = Some(Passphrase::Text(cached));
            } else if allow_prompt {
                let title = self.msg(
                    format!("[{}]：请输入私钥口令", cfg.host),
                    format!("[{}]: Enter your passphrase", cfg.host),
                );
                let value = self
                    .prompt_password(&title, "", Some(cache_key))
                    .await
                    .ok_or_else(|| AppError::new("passphrase prompt cancelled"))?;
                passphrase = Some(Passphrase::Text(value));
            } else {
                return Err(AppError::new(format!(
                    "passphrase for {} requires interactive input",
                    cfg.host
                )));
            }
        }

        let mut private_key_data = None;
        if preload_key && let Some(path) = &cfg.private_key_path {
            let data = self.read_key_text(path).await.map_err(|err| {
                AppError::new(format!(
                    "cannot read private key '{}' for {}: {err}",
                    path,
                    if is_target { &cfg.host } else { "hop" }
                ))
            })?;
            private_key_data = Some(data);
        }

        Ok(SftpLink {
            host: cfg.host.clone(),
            port: cfg.port,
            username: cfg.username.clone(),
            password,
            private_key_path: cfg.private_key_path.clone(),
            private_key_data,
            passphrase,
            agent: cfg.agent.clone(),
            interactive_auth: cfg.interactive_auth.clone(),
        })
    }

    /// Read a key file via Winc's file API (works with file permission `all`).
    pub async fn read_key_text(self: &Arc<Self>, path: &str) -> Result<String> {
        let host = self.require_host()?;
        let place = self.resolve_local_file_path(path);
        let bytes = wapi::read_file(&host, &place, false).await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub async fn read_local_text(self: &Arc<Self>, path: &str) -> Result<String> {
        let host = self.require_host()?;
        let place = self.resolve_local_file_path(path);
        let bytes = wapi::read_file(&host, &place, false).await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn resolve_local_file_path(&self, path: &str) -> WsPath {
        let expanded = expand_home(path);
        if let Some(ws) = self.workspace()
            && !is_absolute_path(&expanded)
        {
            return ws.join_rel(&expanded);
        }
        WsPath::Local(expanded)
    }

    /// Compute the ignore matcher (including ignoreFile) for a config entry.
    pub async fn ignore_rules_for(
        self: &Arc<Self>,
        workspace: &WsPath,
        cfg: &Config,
    ) -> Result<crate::config::IgnoreRules> {
        let mut patterns = cfg.ignore.clone();
        if let Some(ignore_file) = &cfg.ignore_file {
            let place = if is_absolute_path(ignore_file) {
                WsPath::Local(expand_home(ignore_file))
            } else {
                workspace.join_rel(ignore_file)
            };
            let host = self.require_host()?;
            if let Ok(bytes) = wapi::read_file(&host, &place, false).await {
                let text = String::from_utf8_lossy(&bytes);
                for line in text.lines() {
                    let line = line.trim();
                    if !line.is_empty() && !line.starts_with('#') {
                        patterns.push(line.to_owned());
                    }
                }
            } else {
                self.log(
                    "warn",
                    format!("ignoreFile not found or unreadable: {ignore_file}"),
                );
            }
        }
        crate::config::IgnoreRules::build(&patterns)
    }

    pub async fn invalidate_connections(&self) {
        let mut connections = self.connections.lock().await;
        for (_, backend) in connections.drain() {
            backend.disconnect().await;
        }
    }

    /// Update the bottom status bar work-state indicator:
    /// idle / uploading / downloading / syncing / deleting.
    pub fn update_status(&self) {
        let Some(host) = self.host() else {
            return;
        };
        let has_config = self.config.read().unwrap().loaded.is_some();
        if self.workspace_is_remote() || !has_config {
            wapi::set_status(&host, crate::state::STATUS_ID, None, "");
            return;
        }
        let (active, label) = {
            let t = self.transfer.lock().unwrap();
            (t.active, t.label.clone())
        };
        let state_text = if active > 0 && !label.is_empty() {
            label
        } else if active > 0 {
            self.msg("处理中", "working")
        } else {
            self.msg("空闲", "idle")
        };
        let text = format!("SFTP {}", state_text);
        let tooltip = format!("{} · {}", host.tr("plugin.name"), state_text);
        wapi::set_status(&host, crate::state::STATUS_ID, Some(&text), &tooltip);
    }

    pub fn notify_error(&self, message: impl AsRef<str>) {
        if let Some(host) = self.host() {
            wapi::notify(&host, message.as_ref(), true);
        }
        self.log("error", message.as_ref());
    }

    /// Short, localized description of a failure for notifications.
    pub fn user_error(&self, err: &AppError) -> String {
        let raw = err.0.trim();
        let lower = raw.to_ascii_lowercase();
        if err.is_context_mismatch() {
            return self.msg(
                "所选路径不在 SFTP 配置的 context 范围内",
                "selected path is outside the configured contexts",
            );
        }
        if lower.contains("configuration not found") {
            return self.msg(
                "未找到 SFTP 配置文件（请先执行「SFTP：配置」）",
                "SFTP configuration not found (run SFTP: Config)",
            );
        }
        if lower.contains("prompt cancelled")
            || lower.contains("requires interactive input")
            || lower.contains("password is required")
        {
            return self.msg(
                "缺少登录凭据或已取消输入",
                "missing credentials or input cancelled",
            );
        }
        if lower.contains("cannot read private key") {
            return self.msg("无法读取私钥文件", "cannot read private key");
        }
        if lower.contains("timed out") {
            return self.msg("连接超时", "connection timed out");
        }
        if lower.contains("cannot connect") || lower.contains("connection refused") {
            return self.msg("无法连接服务器", "cannot connect to server");
        }
        if lower.contains("host key")
            || lower.contains("unknownkey")
            || lower.contains("unknown server key")
            || lower.contains("key verification")
        {
            return self.msg(
                "SSH 主机密钥校验失败，请核对 known_hosts",
                "SSH host key verification failed; check known_hosts",
            );
        }
        if lower.contains("unsafe ssh")
            || lower.contains("sshcustomparams")
            || lower.contains("not allowed in sshcustomparams")
        {
            return self.msg(
                "SSH 配置包含不安全的选项或主机名",
                "SSH configuration contains an unsafe option or host",
            );
        }
        if lower.contains("unsafe remote")
            || lower.contains("not allowed to contain '..'")
            || lower.contains("protected path")
        {
            return self.msg("远程路径不安全，已拒绝操作", "unsafe remote path rejected");
        }
        if lower.contains("authentication failed") || lower.contains("auth failed") {
            return self.msg("认证失败", "authentication failed");
        }
        if lower.contains("permission denied")
            || lower.contains(" denied")
            || lower.contains("没有执行此请求的权限")
            || lower.contains("没有权限")
            || lower.contains("not allowed")
        {
            return self.msg(
                "权限不足或未授权，请在 Winc 插件设置中检查或重新批准权限",
                "permission denied; check or re-approve the plugin permissions in Winc settings",
            );
        }
        if lower.contains("does not support symbolic links") {
            return self.msg(
                "当前协议不支持符号链接",
                "symbolic links are not supported by this protocol",
            );
        }
        if lower.contains("only supports local workspaces") {
            return self.msg(
                "SFTP 插件仅支持本地工作区，不支持 Winc SSH 远程工作区",
                "SFTP plugin only supports local workspaces, not Winc SSH remote workspaces",
            );
        }
        if lower.contains("open ssh terminal requires an sftp configuration") {
            return self.msg(
                "当前配置不是 SFTP 协议，无法打开 SSH 终端",
                "current configuration is not SFTP; cannot open SSH terminal",
            );
        }
        if lower.contains("does not support winc/showpage") {
            return self.msg(
                "当前 Winc 版本不支持该操作，请升级 Winc",
                "this Winc version lacks winc/showPage; upgrade Winc",
            );
        }
        self.msg(
            "操作失败，详情见插件输出",
            "operation failed (see plugin output)",
        )
    }

    /// Report a failed operation: a short localized notification for the user
    /// and the full technical detail in the plugin output log. Paths outside all
    /// configured contexts (方案 A) get only a quiet, concise hint.
    pub fn notify_failure(&self, zh_title: &str, en_title: &str, err: &AppError) {
        // Technical detail always goes to the plugin output log (stderr -> Winc output).
        self.log("error", format!("{en_title}: {}", err.0));
        if err.is_context_mismatch() {
            let hint = self.msg(
                "无法操作：所选路径不在已配置的 context 范围内",
                "Cannot run: selected path is outside the configured contexts",
            );
            if let Some(host) = self.host() {
                wapi::notify(&host, &hint, false);
            }
            return;
        }
        let title = self.msg(zh_title, en_title);
        let sep = if self.is_zh() { "：" } else { ": " };
        let detail = self.user_error(err);
        let message = format!("{title}{sep}{detail}");
        if let Some(host) = self.host() {
            wapi::notify(&host, &message, true);
        }
    }

    pub fn notify_info(&self, message: impl AsRef<str>) {
        if let Some(host) = self.host() {
            wapi::notify(&host, message.as_ref(), false);
        }
        self.log("info", message.as_ref());
    }

    /// Resolve the context base (workspace directory mapped by context) and remote root.
    pub fn context_base(&self, workspace: &WsPath, cfg: &Config) -> WsPath {
        let context = normalize_context(&cfg.context);
        if context.is_empty() {
            workspace.clone()
        } else {
            workspace.join_rel(&context)
        }
    }

    /// Local filesystem root used by directory operations for a config entry.
    pub fn local_context_dir(
        &self,
        workspace: &WsPath,
        cfg: &Config,
    ) -> Result<std::path::PathBuf> {
        let base = self.context_base(workspace, cfg);
        match base {
            WsPath::Local(path) => Ok(std::path::PathBuf::from(path)),
            WsPath::Remote { .. } => Err(AppError::new(
                "folder operations are not supported in Winc SSH remote workspaces; use single-file upload/download",
            )),
        }
    }

    /// Effective remote root path for a config (resolves local protocol relative roots).
    pub fn remote_root(&self, workspace: &WsPath, cfg: &Config) -> String {
        if cfg.protocol == Protocol::Local && !is_absolute_path(&cfg.remote_path) {
            if let WsPath::Local(base) = workspace {
                let joined = workspace.join_rel(&cfg.remote_path);
                let hint = base.is_empty();
                let _ = hint;
                if let WsPath::Local(path) = joined {
                    return path;
                }
            }
        }
        cfg.remote_path.clone()
    }

    /// Whether a workspace file path belongs to the given config context.
    pub fn relative_under_context(
        &self,
        workspace: &WsPath,
        cfg: &Config,
        path: &WsPath,
    ) -> Option<String> {
        let rel_to_ws = path.strip_root(workspace)?;
        if !in_context(&rel_to_ws, &cfg.context) {
            return None;
        }
        let base = self.context_base(workspace, cfg);
        path.strip_root(&base)
    }

    pub fn context_relative(
        &self,
        workspace: &WsPath,
        cfg: &Config,
        path: &WsPath,
    ) -> Option<String> {
        if path.strip_root(workspace).is_some() {
            return self.relative_under_context(workspace, cfg, path);
        }
        // Paths outside workspace (e.g. single chosen files) map by basename.
        None
    }
}

fn is_absolute_path(path: &str) -> bool {
    if path.starts_with('/') {
        return true;
    }
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\')
}

/// Human readable label for a multi-config entry (name, or context@host).
pub fn entry_label(entry: &ConfigEntry) -> String {
    if let Some(name) = entry.root.get("name").and_then(Value::as_str)
        && !name.trim().is_empty()
    {
        return name.to_owned();
    }
    let context = normalize_context(&entry.context);
    let host = entry.root.get("host").and_then(Value::as_str).unwrap_or("");
    if !context.is_empty() {
        if host.is_empty() {
            context
        } else {
            format!("{context} ({host})")
        }
    } else if !host.is_empty() {
        host.to_owned()
    } else {
        "default".to_owned()
    }
}

pub fn expand_home(path: &str) -> String {
    if path == "~" || path.starts_with("~/") || path.starts_with("~\\") {
        if let Some(home) = dirs::home_dir() {
            let rest = path.trim_start_matches('~').trim_start_matches(['/', '\\']);
            return home.join(rest).to_string_lossy().into_owned();
        }
    }
    path.to_owned()
}

#[derive(Debug, Default)]
struct SshHostEntry {
    hostname: Option<String>,
    port: Option<u16>,
    identity_file: Option<String>,
}

/// Minimal `~/.ssh/config` Host matching with HostName / Port / IdentityFile.
fn lookup_ssh_config(text: &str, host: &str) -> Option<SshHostEntry> {
    let mut entries: Vec<(Vec<String>, SshHostEntry)> = Vec::new();
    let mut current: Option<(Vec<String>, SshHostEntry)> = None;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let key = parts.next().unwrap_or("").to_ascii_lowercase();
        let value = parts.next().unwrap_or("").trim();
        if key == "host" {
            if let Some(entry) = current.take() {
                entries.push(entry);
            }
            let patterns: Vec<String> = value
                .split_whitespace()
                .map(|p| p.to_ascii_lowercase())
                .collect();
            current = Some((patterns, SshHostEntry::default()));
            continue;
        }
        let Some((_, entry)) = current.as_mut() else {
            continue;
        };
        match key.as_str() {
            "hostname" => entry.hostname = Some(value.trim_matches('"').to_owned()),
            "port" => entry.port = value.parse::<u16>().ok(),
            "identityfile" => entry.identity_file = Some(expand_home(value.trim_matches('"'))),
            _ => {}
        }
    }
    if let Some(entry) = current.take() {
        entries.push(entry);
    }
    let host_lower = host.to_ascii_lowercase();
    // Later matching blocks override earlier ones (like OpenSSH first-match is more
    // nuanced; exact match wins and the first exact match is used).
    for (patterns, entry) in &entries {
        if patterns
            .iter()
            .any(|p| p == &host_lower && !p.contains('*') && !p.contains('?'))
        {
            return Some(SshHostEntry {
                hostname: entry.hostname.clone(),
                port: entry.port,
                identity_file: entry.identity_file.clone(),
            });
        }
    }
    for (patterns, entry) in &entries {
        if patterns.iter().any(|p| glob_match(p, &host_lower)) {
            return Some(SshHostEntry {
                hostname: entry.hostname.clone(),
                port: entry.port,
                identity_file: entry.identity_file.clone(),
            });
        }
    }
    None
}

fn glob_match(pattern: &str, text: &str) -> bool {
    // Tiny glob supporting '*' and '?'.
    fn inner(p: &[u8], t: &[u8]) -> bool {
        match (p.first(), t.first()) {
            (None, None) => true,
            (Some(b'*'), _) => inner(&p[1..], t) || (!t.is_empty() && inner(p, &t[1..])),
            (Some(b'?'), Some(_)) => inner(&p[1..], &t[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => inner(&p[1..], &t[1..]),
            _ => false,
        }
    }
    inner(pattern.as_bytes(), text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_config_lookup() {
        let text = r#"
Host alias
  HostName real.example.com
  Port 2222
  User alice
  IdentityFile ~/.ssh/id_ed25519

Host *.internal
  User bob
"#;
        let entry = lookup_ssh_config(text, "alias").unwrap();
        assert_eq!(entry.hostname.as_deref(), Some("real.example.com"));
        assert_eq!(entry.port, Some(2222));
        assert!(entry.identity_file.unwrap().ends_with(".ssh/id_ed25519"));
        assert!(lookup_ssh_config(text, "x.internal").is_some());
        assert!(lookup_ssh_config(text, "other").is_none());
    }

    #[test]
    fn home_expansion() {
        let expanded = expand_home("~/foo");
        assert!(!expanded.starts_with('~') || dirs::home_dir().is_none());
    }
}
