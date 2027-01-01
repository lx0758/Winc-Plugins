//! VS Code `sftp.json` compatible configuration parsing, defaults and ignore rules.

use crate::error::{AppError, Result};
use serde_json::{Map, Value};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Sftp,
    Ftp,
    Local,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sftp => "sftp",
            Self::Ftp => "ftp",
            Self::Local => "local",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecureMode {
    Off,
    Explicit,
    ControlOnly,
    Implicit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadOnOpen {
    Off,
    On,
    Confirm,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Passphrase {
    Text(String),
    Prompt,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InteractiveAuth {
    Off,
    Prompt,
    Answers(Vec<String>),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Algorithms {
    pub kex: Vec<String>,
    pub cipher: Vec<String>,
    pub hmac: Vec<String>,
    pub server_host_key: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SyncOptions {
    pub delete: bool,
    pub skip_create: bool,
    pub ignore_existing: bool,
    pub update: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WatcherConfig {
    pub files: Option<String>,
    pub auto_upload: bool,
    pub auto_delete: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SecureOptions {
    pub reject_unauthorized: bool,
    pub ca: Vec<String>,
}

impl Default for SecureOptions {
    fn default() -> Self {
        Self {
            reject_unauthorized: true,
            ca: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hop {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub private_key_path: Option<String>,
    pub passphrase: Option<Passphrase>,
    pub agent: Option<String>,
    pub interactive_auth: InteractiveAuth,
}

/// Fully resolved configuration (defaults applied).
#[derive(Debug, Clone)]
pub struct Config {
    pub name: Option<String>,
    pub context: String,
    pub protocol: Protocol,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub remote_path: String,
    pub file_perm: Option<u32>,
    pub dir_perm: Option<u32>,
    pub upload_on_save: bool,
    pub use_temp_file: bool,
    pub open_ssh: bool,
    pub download_on_open: DownloadOnOpen,
    pub concurrency: usize,
    pub connect_timeout_ms: u64,
    pub limit_open_files_on_remote: Option<u64>,
    pub ignore: Vec<String>,
    pub ignore_file: Option<String>,
    pub watcher: WatcherConfig,
    pub sync_option: SyncOptions,
    pub remote_time_offset_hours: f64,
    pub remote_explorer_files_exclude: Vec<String>,
    pub remote_explorer_order: i64,
    // SFTP
    pub agent: Option<String>,
    pub private_key_path: Option<String>,
    pub passphrase: Option<Passphrase>,
    pub interactive_auth: InteractiveAuth,
    pub algorithms: Option<Algorithms>,
    pub ssh_config_path: Option<String>,
    pub ssh_custom_params: Option<String>,
    pub hop: Vec<Hop>,
    // FTP / FTPS
    pub secure: SecureMode,
    pub secure_options: SecureOptions,
    pub passive: bool,
}

impl Config {
    pub fn is_sftp(&self) -> bool {
        self.protocol == Protocol::Sftp
    }

    pub fn effective_concurrency(&self) -> usize {
        match self.protocol {
            Protocol::Ftp => 1,
            _ => self.concurrency.max(1),
        }
    }

    pub fn effective_config_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.connect_timeout_ms.max(1000))
    }

    pub fn effective_limit_open_files(&self) -> usize {
        match self.limit_open_files_on_remote {
            Some(n) => n.max(127) as usize,
            None => 222,
        }
    }

    /// Identity string for connection caching and state keys (never includes secrets).
    pub fn connection_identity(&self) -> String {
        format!(
            "{}://{}@{}:{}/{}|{}",
            self.protocol.as_str(),
            self.username,
            self.host,
            self.port,
            self.remote_path,
            match self.secure {
                SecureMode::Off => "off",
                SecureMode::Explicit => "explicit",
                SecureMode::ControlOnly => "control",
                SecureMode::Implicit => "implicit",
            }
        )
    }
}

/// One root configuration item (single object or one item of the array).
#[derive(Debug, Clone)]
pub struct ConfigEntry {
    pub context: String,
    pub root: Value,
}

impl ConfigEntry {
    fn from_value(value: &Value) -> Result<Self> {
        let object = value
            .as_object()
            .ok_or_else(|| AppError::new("config item must be a JSON object"))?;
        if object.get("remote").is_some_and(|v| !v.is_null()) {
            return Err(AppError::new(
                "remote: external remotes (VS Code remotefs.remote) are not supported; use direct connection fields",
            ));
        }
        let context = object
            .get("context")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        validate_path_field("context", &context)?;
        Ok(Self {
            context,
            root: value.clone(),
        })
    }

    pub fn resolve(&self) -> Result<Config> {
        let mut cfg = parse_config(&self.root)?;
        cfg.context = self.context.clone();
        Ok(cfg)
    }
}

/// All configuration entries of a project (multi-config array stores several).
#[derive(Debug, Clone)]
pub struct ConfigSet {
    pub entries: Vec<ConfigEntry>,
}

impl ConfigSet {
    pub fn parse(text: &str) -> Result<Self> {
        let value: Value = serde_json::from_str(text)
            .map_err(|err| AppError::new(format!("invalid JSON: {err}")))?;
        let entries = match value {
            Value::Array(items) => {
                if items.is_empty() {
                    return Err(AppError::new("config array is empty"));
                }
                items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        ConfigEntry::from_value(item)
                            .map_err(|err| AppError::new(format!("config[{i}]: {err}")))
                    })
                    .collect::<Result<Vec<_>>>()?
            }
            Value::Object(_) => vec![ConfigEntry::from_value(&value)?],
            _ => return Err(AppError::new("config must be a JSON object or array")),
        };
        Ok(Self { entries })
    }

    /// Resolve the entry that owns `rel_path`.
    pub fn resolve_for_path(&self, rel_path: &str) -> Result<Config> {
        let index = self.pick_entry(rel_path).ok_or_else(|| {
            AppError::new(format!("no configuration context matches '{rel_path}'"))
        })?;
        self.resolve_entry(index)
    }

    pub fn resolve_entry(&self, index: usize) -> Result<Config> {
        let entry = self
            .entries
            .get(index)
            .ok_or_else(|| AppError::new("invalid configuration index"))?;
        entry.resolve()
    }

    /// Return the index of the entry whose `context` is the longest matching prefix.
    pub fn pick_entry(&self, rel_path: &str) -> Option<usize> {
        let rel = rel_path.trim_start_matches('/');
        let mut best: Option<(usize, usize)> = None;
        for (index, entry) in self.entries.iter().enumerate() {
            if crate::path::in_context(rel, &entry.context) {
                let len = crate::path::normalize_context(&entry.context).len();
                if best.is_none_or(|(_, best_len)| len > best_len) {
                    best = Some((index, len));
                }
            }
        }
        best.map(|(index, _)| index)
    }
}

fn bad(field: &str, message: impl Into<String>) -> AppError {
    AppError::new(format!("{field}: {}", message.into()))
}

fn contains_control(value: &str) -> bool {
    value.chars().any(|c| c.is_control())
}

fn contains_parent_segment(value: &str) -> bool {
    value.split(['/', '\\']).any(|part| part == "..")
}

fn validate_path_field(field: &str, value: &str) -> Result<()> {
    if contains_control(value) {
        return Err(bad(field, "control characters are not allowed"));
    }
    if contains_parent_segment(value) {
        return Err(bad(field, "'..' path segments are not allowed"));
    }
    Ok(())
}

fn opt_str(obj: &Map<String, Value>, key: &str) -> Result<Option<String>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(bad(key, "expected a string")),
    }
}

fn req_str(obj: &Map<String, Value>, key: &str) -> Result<String> {
    opt_str(obj, key)?.ok_or_else(|| bad(key, "required field is missing"))
}

fn opt_bool(obj: &Map<String, Value>, key: &str, default: bool) -> Result<bool> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(bad(key, "expected a boolean")),
    }
}

fn opt_u64(obj: &Map<String, Value>, key: &str) -> Result<Option<u64>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .map(Some)
            .ok_or_else(|| bad(key, "expected a non-negative integer")),
        Some(Value::String(s)) => s
            .parse::<u64>()
            .map(Some)
            .map_err(|_| bad(key, "expected an integer")),
        Some(_) => Err(bad(key, "expected a number")),
    }
}

fn opt_f64(obj: &Map<String, Value>, key: &str, default: f64) -> Result<f64> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => n.as_f64().ok_or_else(|| bad(key, "expected a number")),
        Some(_) => Err(bad(key, "expected a number")),
    }
}

fn str_array(obj: &Map<String, Value>, key: &str) -> Result<Vec<String>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| bad(key, "expected an array of strings"))
            })
            .collect(),
        Some(_) => Err(bad(key, "expected an array of strings")),
    }
}

fn octal_perm(value: &Value, key: &str) -> Result<u32> {
    let text = match value {
        Value::Number(n) => n
            .as_u64()
            .map(|n| n.to_string())
            .ok_or_else(|| bad(key, "expected a non-negative integer"))?,
        Value::String(s) => s.clone(),
        _ => return Err(bad(key, "expected a number or octal string")),
    };
    let trimmed = text.trim().trim_start_matches("0o");
    let parsed = u32::from_str_radix(trimmed, 8)
        .map_err(|_| bad(key, format!("invalid octal permission '{text}'")))?;
    if parsed > 0o7777 {
        return Err(bad(key, "permission out of range"));
    }
    Ok(parsed)
}

fn parse_config(value: &Value) -> Result<Config> {
    let obj = value
        .as_object()
        .ok_or_else(|| AppError::new("config must be a JSON object"))?;

    let protocol_raw = opt_str(obj, "protocol")?.unwrap_or_else(|| "sftp".to_owned());
    let protocol = match protocol_raw.as_str() {
        "sftp" => Protocol::Sftp,
        "ftp" => Protocol::Ftp,
        "ftps" => Protocol::Ftp,
        "local" => Protocol::Local,
        other => return Err(bad("protocol", format!("unsupported protocol '{other}'"))),
    };

    let secure_raw = obj.get("secure");
    let mut secure = SecureMode::Off;
    let mut secure_explicitly_set = false;
    match secure_raw {
        None | Some(Value::Null) => {}
        Some(Value::Bool(false)) => {
            secure_explicitly_set = true;
        }
        Some(Value::Bool(true)) => {
            secure = SecureMode::Explicit;
            secure_explicitly_set = true;
        }
        Some(Value::String(s)) if s == "control" => {
            secure = SecureMode::ControlOnly;
            secure_explicitly_set = true;
        }
        Some(Value::String(s)) if s == "implicit" => {
            secure = SecureMode::Implicit;
            secure_explicitly_set = true;
        }
        Some(_) => {
            return Err(bad(
                "secure",
                "expected false, true, \"control\" or \"implicit\"",
            ));
        }
    }
    if protocol == Protocol::Ftp && protocol_raw == "ftps" {
        if !secure_explicitly_set || secure == SecureMode::Off {
            secure = SecureMode::Explicit;
        }
    }

    let host = opt_str(obj, "host")?.unwrap_or_default();
    let username = opt_str(obj, "username")?.unwrap_or_default();
    let remote_path = opt_str(obj, "remotePath")?.unwrap_or_default();
    if contains_control(&host) {
        return Err(bad("host", "control characters are not allowed"));
    }
    if contains_control(&username) {
        return Err(bad("username", "control characters are not allowed"));
    }
    validate_path_field("remotePath", &remote_path)?;
    if protocol != Protocol::Local {
        if host.trim().is_empty() {
            return Err(bad("host", "required field is missing"));
        }
        if username.trim().is_empty() {
            return Err(bad("username", "required field is missing"));
        }
        if remote_path.trim().is_empty() {
            return Err(bad("remotePath", "required field is missing"));
        }
    }
    let remote_path = if remote_path.trim().is_empty() {
        ".".to_owned()
    } else {
        crate::path::remote_normalize(&remote_path)
    };

    let default_port = match protocol {
        Protocol::Local => 0,
        Protocol::Sftp => 22,
        Protocol::Ftp => {
            if secure == SecureMode::Implicit {
                990
            } else {
                21
            }
        }
    };
    let port = match opt_u64(obj, "port")? {
        Some(n) if (1..=65535).contains(&n) => n as u16,
        Some(_) => return Err(bad("port", "must be between 1 and 65535")),
        None => default_port,
    };

    let file_perm = match obj.get("filePerm") {
        None | Some(Value::Null) => None,
        Some(v) => Some(octal_perm(v, "filePerm")?),
    };
    let dir_perm = match obj.get("dirPerm") {
        None | Some(Value::Null) => None,
        Some(v) => Some(octal_perm(v, "dirPerm")?),
    };

    let download_on_open = match obj.get("downloadOnOpen") {
        None | Some(Value::Null) => DownloadOnOpen::Off,
        Some(Value::Bool(false)) => DownloadOnOpen::Off,
        Some(Value::Bool(true)) => DownloadOnOpen::On,
        Some(Value::String(s)) if s == "confirm" => DownloadOnOpen::Confirm,
        Some(_) => return Err(bad("downloadOnOpen", "expected boolean or \"confirm\"")),
    };

    let concurrency = opt_u64(obj, "concurrency")?.unwrap_or(4).max(1) as usize;
    let connect_timeout_ms = opt_u64(obj, "connectTimeout")?.unwrap_or(10_000).max(1000);

    let limit_open_files_on_remote = match obj.get("limitOpenFilesOnRemote") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => None,
        Some(Value::Bool(true)) => Some(222),
        Some(Value::Number(n)) => {
            let n = n
                .as_u64()
                .ok_or_else(|| bad("limitOpenFilesOnRemote", "expected a positive integer"))?;
            Some(n.max(127))
        }
        Some(Value::String(s)) => {
            let n = s
                .parse::<u64>()
                .map_err(|_| bad("limitOpenFilesOnRemote", "expected a positive integer"))?;
            Some(n.max(127))
        }
        Some(_) => {
            return Err(bad(
                "limitOpenFilesOnRemote",
                "expected a boolean or number",
            ));
        }
    };

    let ignore = str_array(obj, "ignore")?;
    let ignore_file = opt_str(obj, "ignoreFile")?;

    let watcher = match obj.get("watcher") {
        None | Some(Value::Null) => WatcherConfig::default(),
        Some(Value::Object(w)) => {
            let files = match w.get("files") {
                None | Some(Value::Null) | Some(Value::Bool(false)) => None,
                Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
                Some(Value::String(_)) => None,
                Some(_) => return Err(bad("watcher.files", "expected a string or false")),
            };
            WatcherConfig {
                files,
                auto_upload: opt_bool(w, "autoUpload", false)?,
                auto_delete: opt_bool(w, "autoDelete", false)?,
            }
        }
        Some(_) => return Err(bad("watcher", "expected an object")),
    };

    let sync_option = match obj.get("syncOption") {
        None | Some(Value::Null) => SyncOptions::default(),
        Some(Value::Object(s)) => SyncOptions {
            delete: opt_bool(s, "delete", false)?,
            skip_create: opt_bool(s, "skipCreate", false)?,
            ignore_existing: opt_bool(s, "ignoreExisting", false)?,
            update: opt_bool(s, "update", false)?,
        },
        Some(_) => return Err(bad("syncOption", "expected an object")),
    };

    let remote_time_offset_hours = opt_f64(obj, "remoteTimeOffsetInHours", 0.0)?;

    let (remote_explorer_files_exclude, remote_explorer_order) = match obj.get("remoteExplorer") {
        None | Some(Value::Null) => (Vec::new(), 0),
        Some(Value::Object(r)) => (
            str_array(r, "filesExclude")?,
            match r.get("order") {
                Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
                _ => 0,
            },
        ),
        Some(_) => return Err(bad("remoteExplorer", "expected an object")),
    };

    // SFTP fields
    let mut agent = opt_str(obj, "agent")?;
    if let Some(raw) = agent.clone()
        && let Some(var) = raw.strip_prefix('$')
    {
        let value = std::env::var(var)
            .map_err(|_| bad("agent", format!("environment variable '{var}' is not set")))?;
        if value.trim().is_empty() {
            return Err(bad(
                "agent",
                format!("environment variable '{var}' is empty"),
            ));
        }
        agent = Some(value);
    }
    let private_key_path = opt_str(obj, "privateKeyPath")?;
    let passphrase = match obj.get("passphrase") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(true)) => Some(Passphrase::Prompt),
        Some(Value::Bool(false)) => None,
        Some(Value::String(s)) => Some(Passphrase::Text(s.clone())),
        Some(_) => return Err(bad("passphrase", "expected a string or true")),
    };
    let interactive_auth = match obj.get("interactiveAuth") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => InteractiveAuth::Off,
        Some(Value::Bool(true)) => InteractiveAuth::Prompt,
        Some(Value::Array(items)) => {
            let answers = items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| bad("interactiveAuth", "expected strings"))
                })
                .collect::<Result<Vec<_>>>()?;
            if answers.is_empty() {
                InteractiveAuth::Prompt
            } else {
                InteractiveAuth::Answers(answers)
            }
        }
        Some(_) => {
            return Err(bad(
                "interactiveAuth",
                "expected a boolean or an array of strings",
            ));
        }
    };
    let algorithms = match obj.get("algorithms") {
        None | Some(Value::Null) => None,
        Some(Value::Object(a)) => Some(Algorithms {
            kex: str_array(a, "kex")?,
            cipher: str_array(a, "cipher")?,
            hmac: str_array(a, "hmac")?,
            server_host_key: str_array(a, "serverHostKey")?,
        }),
        Some(_) => return Err(bad("algorithms", "expected an object")),
    };
    let ssh_config_path = opt_str(obj, "sshConfigPath")?;
    let ssh_custom_params = opt_str(obj, "sshCustomParams")?;

    let hop = match obj.get("hop") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Object(_)) => vec![parse_hop(obj.get("hop").unwrap())?],
        Some(Value::Array(items)) => items.iter().map(parse_hop).collect::<Result<Vec<_>>>()?,
        Some(_) => return Err(bad("hop", "expected an object or array")),
    };

    // FTP / FTPS fields
    let secure_options = match obj.get("secureOptions") {
        None | Some(Value::Null) => SecureOptions::default(),
        Some(Value::Object(s)) => {
            let reject_unauthorized = opt_bool(s, "rejectUnauthorized", true)?;
            let mut ca = Vec::new();
            match s.get("ca") {
                None | Some(Value::Null) => {}
                Some(Value::String(text)) => ca.push(text.clone()),
                Some(Value::Array(items)) => {
                    for item in items {
                        if let Some(text) = item.as_str() {
                            ca.push(text.to_owned());
                        }
                    }
                }
                Some(_) => {}
            }
            SecureOptions {
                reject_unauthorized,
                ca,
            }
        }
        Some(_) => return Err(bad("secureOptions", "expected an object")),
    };
    let passive = opt_bool(obj, "passive", true)?;

    Ok(Config {
        name: opt_str(obj, "name")?,
        context: String::new(),
        protocol,
        host,
        port,
        username,
        password: opt_str(obj, "password")?,
        remote_path,
        file_perm,
        dir_perm,
        upload_on_save: opt_bool(obj, "uploadOnSave", false)?,
        use_temp_file: opt_bool(obj, "useTempFile", false)?,
        open_ssh: opt_bool(obj, "openSsh", false)?,
        download_on_open,
        concurrency,
        connect_timeout_ms,
        limit_open_files_on_remote,
        ignore,
        ignore_file,
        watcher,
        sync_option,
        remote_time_offset_hours,
        remote_explorer_files_exclude,
        remote_explorer_order,
        agent,
        private_key_path,
        passphrase,
        interactive_auth,
        algorithms,
        ssh_config_path,
        ssh_custom_params,
        hop,
        secure,
        secure_options,
        passive,
    })
}

fn parse_hop(value: &Value) -> Result<Hop> {
    let obj = value
        .as_object()
        .ok_or_else(|| bad("hop", "each hop must be an object"))?;
    let host = req_str(obj, "host")?;
    if host.trim().is_empty() || contains_control(&host) {
        return Err(bad(
            "hop.host",
            "host is empty or contains control characters",
        ));
    }
    let port = match opt_u64(obj, "port")? {
        Some(n) if (1..=65535).contains(&n) => n as u16,
        Some(_) => return Err(bad("hop.port", "must be between 1 and 65535")),
        None => 22,
    };
    let username = opt_str(obj, "username")?.unwrap_or_default();
    let passphrase = match obj.get("passphrase") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(true)) => Some(Passphrase::Prompt),
        Some(Value::Bool(false)) => None,
        Some(Value::String(s)) => Some(Passphrase::Text(s.clone())),
        Some(_) => return Err(bad("hop.passphrase", "expected a string or true")),
    };
    let interactive_auth = match obj.get("interactiveAuth") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => InteractiveAuth::Off,
        Some(Value::Bool(true)) => InteractiveAuth::Prompt,
        Some(Value::Array(items)) => {
            let answers = items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| bad("hop.interactiveAuth", "expected strings"))
                })
                .collect::<Result<Vec<_>>>()?;
            if answers.is_empty() {
                InteractiveAuth::Prompt
            } else {
                InteractiveAuth::Answers(answers)
            }
        }
        Some(_) => return Err(bad("hop.interactiveAuth", "expected bool or array")),
    };
    let mut agent = opt_str(obj, "agent")?;
    if let Some(raw) = agent.clone()
        && let Some(var) = raw.strip_prefix('$')
        && let Ok(value) = std::env::var(var)
    {
        agent = Some(value);
    }
    Ok(Hop {
        host,
        port,
        username,
        password: opt_str(obj, "password")?,
        private_key_path: opt_str(obj, "privateKeyPath")?,
        passphrase,
        agent,
        interactive_auth,
    })
}

/// Last-modified comparison helper honoring the configured remote clock offset.
pub fn adjust_remote_mtime(mtime: SystemTime, offset_hours: f64) -> SystemTime {
    let shift = std::time::Duration::from_secs_f64(offset_hours.abs() * 3600.0);
    if offset_hours >= 0.0 {
        mtime.checked_sub(shift).unwrap_or(mtime)
    } else {
        mtime.checked_add(shift).unwrap_or(mtime)
    }
}

/// Gitignore-style matcher for `ignore` / `ignoreFile` rules relative to `context`.
#[derive(Debug, Clone)]
pub struct IgnoreRules {
    matcher: ignore::gitignore::Gitignore,
}

impl IgnoreRules {
    pub fn build(patterns: &[String]) -> Result<Self> {
        let mut builder = ignore::gitignore::GitignoreBuilder::new("/");
        for pattern in patterns {
            let line = pattern.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            builder.add_line(None, line).map_err(|err| {
                AppError::new(format!("invalid ignore pattern '{pattern}': {err}"))
            })?;
        }
        let matcher = builder
            .build()
            .map_err(|err| AppError::new(format!("invalid ignore rules: {err}")))?;
        Ok(Self { matcher })
    }

    /// Path is relative to the config `context`.
    pub fn is_ignored(&self, rel_path: &str, is_dir: bool) -> bool {
        let rel = rel_path.trim_start_matches('/');
        if rel.is_empty() {
            return false;
        }
        let path = std::path::Path::new("/").join(rel);
        self.matcher
            .matched_path_or_any_parents(&path, is_dir)
            .is_ignore()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_config_with_defaults() {
        let set =
            ConfigSet::parse(r#"{"host":"example.com","username":"u","remotePath":"/var/www"}"#)
                .unwrap();
        let cfg = set.resolve_entry(0).unwrap();
        assert_eq!(cfg.protocol, Protocol::Sftp);
        assert_eq!(cfg.port, 22);
        assert_eq!(cfg.concurrency, 4);
        assert_eq!(cfg.connect_timeout_ms, 10_000);
        assert_eq!(cfg.remote_path, "/var/www");
        assert!(!cfg.upload_on_save);
        assert_eq!(cfg.secure, SecureMode::Off);
    }

    #[test]
    fn parses_ftps_modes_and_alias() {
        let set = ConfigSet::parse(
            r#"[
              {"host":"a","username":"u","remotePath":"/","protocol":"ftp","secure":"control"},
              {"host":"b","username":"u","remotePath":"/","protocol":"ftps"},
              {"host":"c","username":"u","remotePath":"/","protocol":"ftp","secure":"implicit"}
            ]"#,
        )
        .unwrap();
        assert_eq!(
            set.resolve_entry(0).unwrap().secure,
            SecureMode::ControlOnly
        );
        let b = set.resolve_entry(1).unwrap();
        assert_eq!(b.secure, SecureMode::Explicit);
        assert_eq!(b.port, 21);
        let c = set.resolve_entry(2).unwrap();
        assert_eq!(c.secure, SecureMode::Implicit);
        assert_eq!(c.port, 990);
    }

    #[test]
    fn profiles_and_default_profile_are_removed_and_ignored() {
        let set = ConfigSet::parse(
            r#"{
              "host":"root","username":"u","remotePath":"/","ignore":[".git"],
              "defaultProfile":"dev",
              "profiles":{
                "dev":{"host":"dev.local","ignore":["*.log"],"context":"ignored"},
                "prod":{"host":"prod.local","uploadOnSave":true}
              }
            }"#,
        )
        .unwrap();
        let cfg = set.resolve_entry(0).unwrap();
        assert_eq!(cfg.host, "root");
        assert_eq!(cfg.ignore, vec![".git".to_owned()]);
        assert!(!cfg.upload_on_save);
        assert_eq!(set.entries[0].context, "");
    }

    #[test]
    fn missing_required_fields_are_errors() {
        let set = ConfigSet::parse(r#"{"username":"u","remotePath":"/"}"#).unwrap();
        let err = set.resolve_entry(0).unwrap_err();
        assert!(err.0.contains("host"));
        let set = ConfigSet::parse(r#"{"host":"h","remotePath":"/"}"#).unwrap();
        assert!(set.resolve_entry(0).unwrap_err().0.contains("username"));
        let set = ConfigSet::parse(r#"{"host":"h","username":"u"}"#).unwrap();
        assert!(set.resolve_entry(0).unwrap_err().0.contains("remotePath"));
    }

    #[test]
    fn parses_all_extension_fields() {
        let set = ConfigSet::parse(
            r#"{
              "host":"h","username":"u","remotePath":"./www/",
              "filePerm":644,"dirPerm":"755","concurrency":8,
              "downloadOnOpen":"confirm","useTempFile":true,"openSsh":true,
              "passive":false,"limitOpenFilesOnRemote":150,
              "ignore":["/.git"],"watcher":{"files":"dist/*.{js,css}","autoUpload":true,"autoDelete":true},
              "syncOption":{"delete":true,"skipCreate":true,"ignoreExisting":true,"update":true},
              "remoteExplorer":{"filesExclude":["*.log"],"order":2},
              "remoteTimeOffsetInHours":6,
              "secureOptions":{"rejectUnauthorized":false},
              "interactiveAuth":["code1","code2"],
              "passphrase":true,
              "algorithms":{"kex":["curve25519-sha256"],"cipher":["aes256-gcm@openssh.com"],"hmac":["hmac-sha2-256"],"serverHostKey":["ssh-ed25519"]},
              "hop":{"host":"jump","username":"ju"}
            }"#,
        )
        .unwrap();
        let cfg = set.resolve_entry(0).unwrap();
        assert_eq!(cfg.remote_path, "www");
        assert_eq!(cfg.file_perm, Some(0o644));
        assert_eq!(cfg.dir_perm, Some(0o755));
        assert_eq!(cfg.concurrency, 8);
        assert_eq!(cfg.download_on_open, DownloadOnOpen::Confirm);
        assert!(cfg.use_temp_file && cfg.open_ssh);
        assert!(!cfg.passive);
        assert_eq!(cfg.limit_open_files_on_remote, Some(150));
        assert_eq!(cfg.watcher.files.as_deref(), Some("dist/*.{js,css}"));
        assert!(
            cfg.sync_option.delete
                && cfg.sync_option.skip_create
                && cfg.sync_option.ignore_existing
                && cfg.sync_option.update
        );
        assert_eq!(cfg.remote_explorer_files_exclude, vec!["*.log".to_owned()]);
        assert_eq!(cfg.remote_time_offset_hours, 6.0);
        assert!(!cfg.secure_options.reject_unauthorized);
        assert_eq!(
            cfg.interactive_auth,
            InteractiveAuth::Answers(vec!["code1".into(), "code2".into()])
        );
        assert_eq!(cfg.passphrase, Some(Passphrase::Prompt));
        assert!(cfg.algorithms.is_some());
        assert_eq!(cfg.hop.len(), 1);
        assert_eq!(cfg.hop[0].host, "jump");
        // FTP concurrency is forced to 1 at runtime
        let ftp = ConfigSet::parse(
            r#"{"host":"h","username":"u","remotePath":"/","protocol":"ftp","concurrency":8}"#,
        )
        .unwrap();
        assert_eq!(ftp.resolve_entry(0).unwrap().effective_concurrency(), 1);
    }

    #[test]
    fn supports_local_protocol_and_multi_context() {
        let set = ConfigSet::parse(
            r#"[
              {"protocol":"local","remotePath":"/tmp/a","context":"app"},
              {"host":"h","username":"u","remotePath":"/srv/app","context":"app2"}
            ]"#,
        )
        .unwrap();
        assert_eq!(set.resolve_for_path("app2/src/x.rs").unwrap().host, "h");
        assert_eq!(
            set.resolve_for_path("app/src/x.rs").unwrap().protocol,
            Protocol::Local
        );
        assert!(set.resolve_for_path("other/x.rs").is_err());
    }

    #[test]
    fn rejects_unsafe_paths_and_hop_fields() {
        assert!(
            ConfigSet::parse(r#"{"host":"h","username":"u","remotePath":"/srv/../etc"}"#)
                .unwrap()
                .resolve_entry(0)
                .is_err()
        );
        assert!(
            ConfigSet::parse(r#"{"host":"h","username":"u","remotePath":"/srv\n"}"#)
                .unwrap()
                .resolve_entry(0)
                .is_err()
        );
        assert!(
            ConfigSet::parse(
                r#"[{"host":"h","username":"u","remotePath":"/","context":"../out"}]"#
            )
            .is_err()
        );
        assert!(
            ConfigSet::parse(
                r#"{"host":"h","username":"u","remotePath":"/","hop":{"host":"j","port":70000}}"#
            )
            .unwrap()
            .resolve_entry(0)
            .is_err()
        );
        assert!(
            ConfigSet::parse(
                r#"{"host":"h","username":"u","remotePath":"/","hop":{"host":"j","interactiveAuth":[1]}}"#
            )
            .unwrap()
            .resolve_entry(0)
            .is_err()
        );
    }

    #[test]
    fn unknown_protocol_and_fields() {
        assert!(
            ConfigSet::parse(r#"{"host":"h","username":"u","remotePath":"/","protocol":"s3"}"#)
                .unwrap()
                .resolve_entry(0)
                .is_err()
        );
        let set =
            ConfigSet::parse(r#"{"host":"h","username":"u","remotePath":"/","unknownField":42}"#)
                .unwrap();
        assert!(set.resolve_entry(0).is_ok());
        // `remote` references external VS Code remote settings and is rejected.
        assert!(
            ConfigSet::parse(r#"{"host":"h","username":"u","remotePath":"/","remote":"dev"}"#)
                .is_err()
        );
    }

    #[test]
    fn ignore_rules_gitignore_style() {
        let rules = IgnoreRules::build(&["/.git".into(), "*.log".into(), "dist/".into()]).unwrap();
        assert!(rules.is_ignored(".git/config", false));
        assert!(rules.is_ignored("app.log", false));
        assert!(rules.is_ignored("sub/app.log", false));
        assert!(rules.is_ignored("dist/index.js", false));
        assert!(!rules.is_ignored("src/main.rs", false));
        assert!(!rules.is_ignored("gitignore.txt", false));
    }

    #[test]
    fn mtime_adjustment() {
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(10_000);
        let adjusted = adjust_remote_mtime(t, 1.0);
        assert_eq!(adjusted, t - std::time::Duration::from_secs(3600));
        let adjusted = adjust_remote_mtime(t, -1.0);
        assert_eq!(adjusted, t + std::time::Duration::from_secs(3600));
    }
}
