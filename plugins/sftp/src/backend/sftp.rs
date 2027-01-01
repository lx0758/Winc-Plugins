//! SFTP backend built on `russh` + `russh-sftp`.

use super::{FileEntry, FileKind, Prompter, RemoteBackend};
use crate::config::{Algorithms, InteractiveAuth, Passphrase, Protocol};
use crate::error::{AppError, Result};
use async_trait::async_trait;
use russh::client::KeyboardInteractiveAuthResponse;
use russh::keys::agent::client::AgentClient;
use russh::keys::{PrivateKeyWithHashAlg, PublicKeyOrCertificate, decode_secret_key};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, FileType, OpenFlags};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
pub struct SftpLink {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: Option<String>,
    pub private_key_path: Option<String>,
    /// Preloaded key content for the first link/target (read via Winc file API
    /// because the local key may live outside the workspace).
    pub private_key_data: Option<String>,
    pub passphrase: Option<Passphrase>,
    pub agent: Option<String>,
    pub interactive_auth: InteractiveAuth,
}

#[derive(Clone)]
pub struct SftpSettings {
    pub target: SftpLink,
    pub hops: Vec<SftpLink>,
    pub connect_timeout_ms: u64,
    pub limit_open_files: usize,
    pub algorithms: Option<Algorithms>,
    pub prompt: Arc<dyn Prompter>,
    pub zh: bool,
}

impl std::fmt::Debug for SftpSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SftpSettings")
            .field("host", &self.target.host)
            .field("port", &self.target.port)
            .field("username", &self.target.username)
            .field("hops", &self.hops.len())
            .finish()
    }
}

#[derive(Clone)]
struct Client {
    host: String,
    port: u16,
    prompt: Arc<dyn Prompter>,
    zh: bool,
}

impl Client {
    fn new(link: &SftpLink, prompt: Arc<dyn Prompter>, zh: bool) -> Self {
        Self {
            host: link.host.clone(),
            port: link.port,
            prompt,
            zh,
        }
    }
}

impl russh::client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> std::result::Result<bool, Self::Error> {
        let key = server_public_key.public_key();
        match russh::keys::check_known_hosts(&self.host, self.port, &key) {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(err) => {
                self.prompt.log(&format!(
                    "SSH host key verification failed for {}:{}: {err}",
                    self.host, self.port
                ));
                return Ok(false);
            }
        }
        // Unknown host key: ask before trusting it.
        let fingerprint = key.fingerprint(russh::keys::HashAlg::Sha256);
        let title = if self.zh {
            format!("未知的 SSH 主机密钥：{}:{}", self.host, self.port)
        } else {
            format!("Unknown SSH host key: {}:{}", self.host, self.port)
        };
        let message = if self.zh {
            format!(
                "主机 {}:{} 的密钥指纹为 {fingerprint}。请核对后再决定是否信任；信任后会写入 ~/.ssh/known_hosts。",
                self.host, self.port
            )
        } else {
            format!(
                "The host {}:{} presented key fingerprint {fingerprint}. Verify it before trusting; trusted keys are saved to ~/.ssh/known_hosts.",
                self.host, self.port
            )
        };
        let yes = if self.zh {
            "信任并保存"
        } else {
            "Trust and save"
        };
        let no = if self.zh { "取消" } else { "Cancel" };
        if !self.prompt.confirm(&title, &message, yes, no).await {
            self.prompt.log(&format!(
                "SSH host key for {}:{} was not trusted",
                self.host, self.port
            ));
            return Ok(false);
        }
        match russh::keys::known_hosts::learn_known_hosts(&self.host, self.port, &key) {
            Ok(()) => Ok(true),
            Err(err) => {
                self.prompt.log(&format!(
                    "Failed to save SSH host key for {}:{}: {err}",
                    self.host, self.port
                ));
                Ok(false)
            }
        }
    }
}

struct Conn {
    sftp: Arc<SftpSession>,
    _handles: Vec<russh::client::Handle<Client>>,
}

pub struct SftpBackend {
    settings: SftpSettings,
    inner: Mutex<Option<Conn>>,
}

impl SftpBackend {
    pub fn new(settings: SftpSettings) -> Self {
        Self {
            settings,
            inner: Mutex::new(None),
        }
    }

    async fn invalidate(&self) {
        let conn = self.inner.lock().await.take();
        if let Some(conn) = conn {
            let _ = conn.sftp.close().await;
        }
    }

    async fn session(&self) -> Result<Arc<SftpSession>> {
        {
            let guard = self.inner.lock().await;
            if let Some(conn) = guard.as_ref() {
                return Ok(conn.sftp.clone());
            }
        }
        let conn = self.open_connection().await?;
        let sftp = conn.sftp.clone();
        *self.inner.lock().await = Some(conn);
        Ok(sftp)
    }

    async fn open_connection(&self) -> Result<Conn> {
        let mut links: Vec<SftpLink> = self.settings.hops.clone();
        links.push(self.settings.target.clone());
        let total = links.len();
        let connect_timeout = Duration::from_millis(self.settings.connect_timeout_ms.max(1000));
        let mut handles: Vec<russh::client::Handle<Client>> = Vec::new();
        let mut prev_sftp: Option<Arc<SftpSession>> = None;

        for (index, link) in links.iter().enumerate() {
            let is_first = index == 0;
            let is_final = index + 1 == total;

            let mut key_data = link.private_key_data.clone();
            if key_data.is_none()
                && let Some(path) = &link.private_key_path
            {
                if let Some(prev) = &prev_sftp {
                    let bytes = prev.read(path).await.map_err(|err| {
                        AppError::new(format!(
                            "cannot read private key '{path}' from hop {}: {err}",
                            link.host
                        ))
                    })?;
                    key_data = Some(String::from_utf8_lossy(&bytes).into_owned());
                } else if is_first {
                    return Err(AppError::new(format!(
                        "private key '{path}' could not be read before connecting"
                    )));
                }
            }

            let interactive = !matches!(link.interactive_auth, InteractiveAuth::Off);
            let mut wait = connect_timeout;
            if interactive {
                wait = wait.max(Duration::from_secs(60));
            }

            let config = Arc::new(build_client_config(&self.settings.algorithms)?);
            let mut handle = if let Some(prev_handle) = handles.last() {
                let channel = tokio::time::timeout(
                    wait,
                    prev_handle.channel_open_direct_tcpip(
                        link.host.clone(),
                        u32::from(link.port),
                        "127.0.0.1",
                        0,
                    ),
                )
                .await
                .map_err(|_| AppError::new(format!("connection to {} timed out", link.host)))?
                .map_err(|err| {
                    AppError::new(format!("cannot open tunnel to {}: {err}", link.host))
                })?;
                let stream = channel.into_stream();
                let handler = Client::new(link, self.settings.prompt.clone(), self.settings.zh);
                let handshake_wait = if self.settings.prompt.allows_prompt() {
                    wait.max(Duration::from_secs(310))
                } else {
                    wait
                };
                tokio::time::timeout(
                    handshake_wait,
                    russh::client::connect_stream(config, stream, handler),
                )
                .await
                .map_err(|_| AppError::new(format!("connection to {} timed out", link.host)))?
                .map_err(|err| {
                    AppError::new(format!("SSH handshake with {} failed: {err}", link.host))
                })?
            } else {
                let addr = (link.host.as_str(), link.port);
                let stream = tokio::time::timeout(wait, tokio::net::TcpStream::connect(addr))
                    .await
                    .map_err(|_| AppError::new(format!("connection to {} timed out", link.host)))?
                    .map_err(|err| {
                        AppError::new(format!(
                            "cannot connect to {}:{}: {err}",
                            link.host, link.port
                        ))
                    })?;
                let _ = stream.set_nodelay(true);
                let handler = Client::new(link, self.settings.prompt.clone(), self.settings.zh);
                let handshake_wait = if self.settings.prompt.allows_prompt() {
                    wait.max(Duration::from_secs(310))
                } else {
                    wait
                };
                tokio::time::timeout(
                    handshake_wait,
                    russh::client::connect_stream(config, stream, handler),
                )
                .await
                .map_err(|_| AppError::new(format!("connection to {} timed out", link.host)))?
                .map_err(|err| {
                    AppError::new(format!("SSH handshake with {} failed: {err}", link.host))
                })?
            };

            authenticate(
                &mut handle,
                link,
                key_data,
                &self.settings.prompt,
                self.settings.zh,
            )
            .await?;

            let channel = handle
                .channel_open_session()
                .await
                .map_err(|err| AppError::new(format!("cannot open SSH session: {err}")))?;
            channel
                .request_subsystem(true, "sftp")
                .await
                .map_err(|err| AppError::new(format!("cannot start SFTP subsystem: {err}")))?;
            let sftp_config = russh_sftp::client::Config {
                max_concurrent_reads: 16,
                max_concurrent_writes: self.settings.limit_open_files.clamp(1, 64),
                ..Default::default()
            };
            let session = Arc::new(
                SftpSession::new_with_config(channel.into_stream(), sftp_config)
                    .await
                    .map_err(|err| AppError::new(format!("cannot start SFTP session: {err}")))?,
            );
            prev_sftp = Some(session);
            handles.push(handle);
            let _ = is_final;
        }

        let sftp = prev_sftp.ok_or_else(|| AppError::new("no SFTP target configured"))?;
        Ok(Conn {
            sftp,
            _handles: handles,
        })
    }

    async fn with_session<T, F, Fut>(&self, op: F) -> Result<T>
    where
        F: FnOnce(Arc<SftpSession>) -> Fut,
        Fut: std::future::Future<Output = Result<T>>,
    {
        let sftp = self.session().await?;
        match op(sftp).await {
            Ok(value) => Ok(value),
            Err(err) => {
                if is_connection_error(&err.0) {
                    self.invalidate().await;
                }
                Err(err)
            }
        }
    }
}

fn is_connection_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "eof",
        "closed",
        "connection",
        "senderror",
        "channel",
        "broken pipe",
        "timed out",
        "timeout",
        "reset by peer",
        "unexpectedeof",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn build_client_config(algorithms: &Option<Algorithms>) -> Result<russh::client::Config> {
    let mut config = russh::client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(30));
    config.keepalive_max = 2;
    config.nodelay = true;
    if let Some(algorithms) = algorithms {
        let pref = &mut config.preferred;
        if !algorithms.kex.is_empty() {
            let mut list = Vec::new();
            for name in &algorithms.kex {
                let found = russh::kex::ALL_KEX_ALGORITHMS
                    .iter()
                    .find(|candidate| candidate.as_ref() == name)
                    .map(|candidate| **candidate)
                    .ok_or_else(|| AppError::new(format!("unknown SSH kex algorithm: {name}")))?;
                list.push(found);
            }
            pref.kex = std::borrow::Cow::Owned(list);
        }
        if !algorithms.cipher.is_empty() {
            let mut list = Vec::new();
            for name in &algorithms.cipher {
                let found = russh::cipher::ALL_CIPHERS
                    .iter()
                    .find(|candidate| candidate.as_ref() == name)
                    .map(|candidate| **candidate)
                    .ok_or_else(|| AppError::new(format!("unknown SSH cipher: {name}")))?;
                list.push(found);
            }
            pref.cipher = std::borrow::Cow::Owned(list);
        }
        if !algorithms.hmac.is_empty() {
            let mut list = Vec::new();
            for name in &algorithms.hmac {
                let found = russh::mac::ALL_MAC_ALGORITHMS
                    .iter()
                    .find(|candidate| candidate.as_ref() == name)
                    .map(|candidate| **candidate)
                    .ok_or_else(|| AppError::new(format!("unknown SSH MAC algorithm: {name}")))?;
                list.push(found);
            }
            pref.mac = std::borrow::Cow::Owned(list);
        }
        if !algorithms.server_host_key.is_empty() {
            let mut list = Vec::new();
            for name in &algorithms.server_host_key {
                let algorithm: russh::keys::Algorithm = name.parse().map_err(|_| {
                    AppError::new(format!("unknown SSH host key algorithm: {name}"))
                })?;
                list.push(algorithm);
            }
            pref.key = std::borrow::Cow::Owned(list);
        }
    }
    Ok(config)
}

async fn authenticate(
    handle: &mut russh::client::Handle<Client>,
    link: &SftpLink,
    key_data: Option<String>,
    prompt: &Arc<dyn Prompter>,
    zh: bool,
) -> Result<()> {
    let user = link.username.clone();
    let mut tried = false;
    let mut last_error: Option<String> = None;

    if let Some(password) = &link.password {
        tried = true;
        match handle
            .authenticate_password(user.clone(), password.clone())
            .await
        {
            Ok(result) if result.success() => return Ok(()),
            Ok(_) => last_error = Some("password authentication failed".into()),
            Err(err) => last_error = Some(format!("password authentication error: {err}")),
        }
    }

    if let Some(data) = key_data {
        tried = true;
        let passphrase = match &link.passphrase {
            None => None,
            Some(Passphrase::Text(text)) => Some(text.clone()),
            Some(Passphrase::Prompt) => {
                let title = if zh {
                    format!("[{}]：请输入私钥口令", link.host)
                } else {
                    format!("[{}]: Enter your passphrase", link.host)
                };
                Some(
                    prompt
                        .ask(&title, "", true)
                        .await
                        .ok_or_else(|| AppError::new("passphrase prompt cancelled"))?,
                )
            }
        };
        let key = decode_secret_key(&data, passphrase.as_deref())
            .map_err(|err| AppError::new(format!("cannot load private key: {err}")))?;
        let rsa_hash = handle
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten();
        let key = PrivateKeyWithHashAlg::new(Arc::new(key), rsa_hash);
        match handle.authenticate_publickey(user.clone(), key).await {
            Ok(result) if result.success() => return Ok(()),
            Ok(_) => last_error = Some("public key authentication failed".into()),
            Err(err) => last_error = Some(format!("public key authentication error: {err}")),
        }
    }

    if let Some(agent_path) = &link.agent {
        tried = true;
        match agent_authenticate(handle, agent_path, &user).await {
            Ok(true) => return Ok(()),
            Ok(false) => last_error = Some("ssh-agent authentication failed".into()),
            Err(err) => last_error = Some(format!("ssh-agent error: {err}")),
        }
    }

    if !matches!(link.interactive_auth, InteractiveAuth::Off) {
        tried = true;
        match keyboard_interactive(handle, link, prompt, zh).await {
            Ok(true) => return Ok(()),
            Ok(false) => last_error = Some("keyboard-interactive authentication failed".into()),
            Err(err) => last_error = Some(format!("keyboard-interactive error: {err}")),
        }
    }

    if !tried {
        // Only a username was configured: ask for a password.
        let title = if zh {
            format!("[{}]：请输入 {} 的密码", link.host, link.username)
        } else {
            format!("[{}]: Enter password for {}", link.host, link.username)
        };
        let password = prompt
            .ask(&title, "", true)
            .await
            .ok_or_else(|| AppError::new("password prompt cancelled"))?;
        match handle.authenticate_password(user, password).await {
            Ok(result) if result.success() => return Ok(()),
            Ok(_) => return Err(AppError::new("password authentication failed")),
            Err(err) => return Err(AppError::new(format!("authentication error: {err}"))),
        }
    }

    Err(AppError::new(
        last_error.unwrap_or_else(|| "authentication failed".to_owned()),
    ))
}

async fn agent_auth_loop<S>(
    handle: &mut russh::client::Handle<Client>,
    agent: &mut AgentClient<S>,
    user: &str,
) -> Result<bool>
where
    S: russh::keys::agent::client::AgentStream + Unpin + Send,
{
    let identities = agent
        .request_identities()
        .await
        .map_err(|err| AppError::new(format!("cannot list ssh-agent identities: {err}")))?;
    for identity in identities {
        let public = identity.public_key().into_owned();
        match handle
            .authenticate_publickey_with(user.to_owned(), public, None, agent)
            .await
        {
            Ok(result) if result.success() => return Ok(true),
            Ok(_) => continue,
            Err(err) => return Err(AppError::new(err.to_string())),
        }
    }
    Ok(false)
}

#[cfg(unix)]
async fn agent_authenticate(
    handle: &mut russh::client::Handle<Client>,
    agent_path: &str,
    user: &str,
) -> Result<bool> {
    let mut agent = AgentClient::connect_uds(agent_path).await.map_err(|err| {
        AppError::new(format!("cannot connect to ssh-agent '{agent_path}': {err}"))
    })?;
    agent_auth_loop(handle, &mut agent, user).await
}

#[cfg(windows)]
async fn agent_authenticate(
    handle: &mut russh::client::Handle<Client>,
    agent_path: &str,
    user: &str,
) -> Result<bool> {
    if agent_path.eq_ignore_ascii_case("pageant") {
        let mut agent = AgentClient::connect_pageant()
            .await
            .map_err(|err| AppError::new(format!("cannot connect to pageant: {err}")))?;
        agent_auth_loop(handle, &mut agent, user).await
    } else {
        let mut agent = AgentClient::connect_named_pipe(agent_path)
            .await
            .map_err(|err| {
                AppError::new(format!("cannot connect to ssh-agent '{agent_path}': {err}"))
            })?;
        agent_auth_loop(handle, &mut agent, user).await
    }
}

#[cfg(not(any(unix, windows)))]
async fn agent_authenticate(
    _handle: &mut russh::client::Handle<Client>,
    _agent_path: &str,
    _user: &str,
) -> Result<bool> {
    Err(AppError::new("ssh-agent is not supported on this platform"))
}

async fn keyboard_interactive(
    handle: &mut russh::client::Handle<Client>,
    link: &SftpLink,
    prompt: &Arc<dyn Prompter>,
    zh: bool,
) -> Result<bool> {
    let mut response = handle
        .authenticate_keyboard_interactive_start(link.username.clone(), None::<String>)
        .await
        .map_err(|err| AppError::new(format!("keyboard-interactive start failed: {err}")))?;
    let mut answer_index = 0usize;
    loop {
        match response {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let mut answers = Vec::with_capacity(prompts.len());
                for item in prompts {
                    let answer = match &link.interactive_auth {
                        InteractiveAuth::Answers(list) => {
                            let value = list.get(answer_index).cloned().unwrap_or_default();
                            answer_index += 1;
                            value
                        }
                        _ => {
                            let title = if zh {
                                format!("[{}]：{}", link.host, item.prompt)
                            } else {
                                format!("[{}]: {}", link.host, item.prompt)
                            };
                            prompt
                                .ask(&title, "", !item.echo)
                                .await
                                .ok_or_else(|| AppError::new("authentication prompt cancelled"))?
                        }
                    };
                    answers.push(answer);
                }
                response = handle
                    .authenticate_keyboard_interactive_respond(answers)
                    .await
                    .map_err(|err| {
                        AppError::new(format!("keyboard-interactive response failed: {err}"))
                    })?;
            }
        }
    }
}

fn file_kind(kind: FileType) -> FileKind {
    if kind.is_dir() {
        FileKind::Dir
    } else if kind.is_file() {
        FileKind::File
    } else if kind.is_symlink() {
        FileKind::Symlink
    } else {
        FileKind::Other
    }
}

fn entry_from_attrs(name: String, path: String, attrs: &FileAttributes) -> FileEntry {
    let mtime = attrs
        .mtime
        .map(|seconds| UNIX_EPOCH + Duration::from_secs(u64::from(seconds)));
    FileEntry {
        name,
        path,
        kind: file_kind(attrs.file_type()),
        size: attrs.len(),
        mtime,
        mode: attrs.permissions.map(|mode| mode & 0o7777),
    }
}

fn sftp_err(context: &str, err: impl std::fmt::Display) -> AppError {
    AppError::new(format!("{context}: {err}"))
}

#[async_trait]
impl RemoteBackend for SftpBackend {
    fn protocol(&self) -> Protocol {
        Protocol::Sftp
    }

    async fn list(&self, dir: &str) -> Result<Vec<FileEntry>> {
        let dir_owned = dir.to_owned();
        self.with_session(|sftp| async move {
            let mut entries = Vec::new();
            let iter = sftp
                .read_dir(&dir_owned)
                .await
                .map_err(|err| sftp_err("list directory", err))?;
            for entry in iter {
                let name = entry.file_name().to_string();
                if name == "." || name == ".." || name.is_empty() {
                    continue;
                }
                let attrs = entry.metadata();
                let path = entry.path().to_string();
                entries.push(entry_from_attrs(name, path, &attrs));
            }
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(entries)
        })
        .await
    }

    async fn lstat(&self, path: &str) -> Result<FileEntry> {
        let path = path.to_owned();
        self.with_session(|sftp| async move {
            let attrs = sftp
                .symlink_metadata(&path)
                .await
                .map_err(|err| sftp_err("stat", err))?;
            let name = crate::path::remote_name(&path);
            Ok(entry_from_attrs(name, path, &attrs))
        })
        .await
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>> {
        let path = path.to_owned();
        self.with_session(|sftp| async move {
            let mut file = sftp
                .open(&path)
                .await
                .map_err(|err| sftp_err("open file", err))?;
            let mut data = Vec::new();
            file.read_to_end(&mut data)
                .await
                .map_err(|err| sftp_err("read file", err))?;
            let _ = file.close().await;
            Ok(data)
        })
        .await
    }

    async fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        let path = path.to_owned();
        let data = data.to_vec();
        self.with_session(|sftp| async move {
            let mut file = sftp
                .open_with_flags(
                    &path,
                    OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
                )
                .await
                .map_err(|err| sftp_err("open file for writing", err))?;
            file.write_all(&data)
                .await
                .map_err(|err| sftp_err("write file", err))?;
            file.flush()
                .await
                .map_err(|err| sftp_err("flush file", err))?;
            file.close()
                .await
                .map_err(|err| sftp_err("close file", err))?;
            Ok(())
        })
        .await
    }

    async fn mkdir(&self, path: &str) -> Result<()> {
        let path = path.to_owned();
        self.with_session(|sftp| async move {
            sftp.create_dir(&path)
                .await
                .map_err(|err| sftp_err("create directory", err))
        })
        .await
    }

    async fn remove_file(&self, path: &str) -> Result<()> {
        let path = path.to_owned();
        self.with_session(|sftp| async move {
            sftp.remove_file(&path)
                .await
                .map_err(|err| sftp_err("remove file", err))
        })
        .await
    }

    async fn remove_dir(&self, path: &str) -> Result<()> {
        let path = path.to_owned();
        self.with_session(|sftp| async move {
            sftp.remove_dir(&path)
                .await
                .map_err(|err| sftp_err("remove directory", err))
        })
        .await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let from = from.to_owned();
        let to = to.to_owned();
        self.with_session(|sftp| async move {
            sftp.rename(&from, &to)
                .await
                .map_err(|err| sftp_err("rename", err))
        })
        .await
    }

    async fn rename_atomic(&self, from: &str, to: &str) -> Result<bool> {
        let from = from.to_owned();
        let to = to.to_owned();
        self.with_session(|sftp| async move {
            sftp.posix_rename(&from, &to)
                .await
                .map_err(|err| sftp_err("atomic rename", err))
        })
        .await
    }

    async fn chmod(&self, path: &str, mode: u32) -> Result<()> {
        let path = path.to_owned();
        self.with_session(|sftp| async move {
            let attrs = FileAttributes {
                permissions: Some(mode & 0o7777),
                ..Default::default()
            };
            sftp.set_metadata(&path, attrs)
                .await
                .map_err(|err| sftp_err("chmod", err))
        })
        .await
    }

    async fn set_times(&self, path: &str, atime: SystemTime, mtime: SystemTime) -> Result<()> {
        let path = path.to_owned();
        let atime = atime
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as u32)
            .unwrap_or(0);
        let mtime = mtime
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as u32)
            .unwrap_or(0);
        self.with_session(|sftp| async move {
            let attrs = FileAttributes {
                atime: Some(atime),
                mtime: Some(mtime),
                ..Default::default()
            };
            sftp.set_metadata(&path, attrs)
                .await
                .map_err(|err| sftp_err("set times", err))
        })
        .await
    }

    async fn readlink(&self, path: &str) -> Result<String> {
        let path = path.to_owned();
        self.with_session(|sftp| async move {
            let link = sftp
                .read_link(&path)
                .await
                .map_err(|err| sftp_err("readlink", err))?;
            Ok(link.to_string())
        })
        .await
    }

    async fn symlink(&self, target: &str, link: &str) -> Result<()> {
        let target = target.to_owned();
        let link = link.to_owned();
        self.with_session(|sftp| async move {
            // russh-sftp follows OpenSSH's de-facto argument order: first arg is
            // the existing target, second is the new symlink path.
            sftp.symlink(&target, &link)
                .await
                .map_err(|err| sftp_err("symlink", err))
        })
        .await
    }

    async fn disconnect(&self) {
        self.invalidate().await;
    }
}
