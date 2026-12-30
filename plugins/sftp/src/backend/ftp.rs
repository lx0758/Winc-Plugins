//! FTP/FTPS backend built on `suppaftp` (sync API, executed on a dedicated
//! worker thread so the control channel is naturally serialized).

use super::{FileEntry, FileKind, RemoteBackend};
use crate::config::{Protocol, SecureMode};
use crate::error::{AppError, Result};
use async_trait::async_trait;
use std::io::Cursor;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use suppaftp::list::{ListParser, PosixPexQuery};
use suppaftp::rustls::ClientConfig;
use suppaftp::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use suppaftp::types::FileType;
use suppaftp::{RustlsConnector, RustlsFtpStream, Status};
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Clone)]
pub struct FtpSettings {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub secure: SecureMode,
    pub reject_unauthorized: bool,
    pub ca: Vec<String>,
    pub passive: bool,
    pub timeout_ms: u64,
}

enum FtpCmd {
    List {
        dir: String,
        reply: oneshot::Sender<Result<Vec<FileEntry>>>,
    },
    Lstat {
        path: String,
        reply: oneshot::Sender<Result<FileEntry>>,
    },
    Read {
        path: String,
        reply: oneshot::Sender<Result<Vec<u8>>>,
    },
    Write {
        path: String,
        data: Vec<u8>,
        reply: oneshot::Sender<Result<()>>,
    },
    Mkdir {
        path: String,
        reply: oneshot::Sender<Result<()>>,
    },
    RemoveFile {
        path: String,
        reply: oneshot::Sender<Result<()>>,
    },
    RemoveDir {
        path: String,
        reply: oneshot::Sender<Result<()>>,
    },
    Rename {
        from: String,
        to: String,
        reply: oneshot::Sender<Result<()>>,
    },
    Chmod {
        path: String,
        mode: u32,
        reply: oneshot::Sender<Result<()>>,
    },
    SetTimes {
        path: String,
        mtime: SystemTime,
        reply: oneshot::Sender<Result<()>>,
    },
    Disconnect {
        reply: oneshot::Sender<()>,
    },
}

struct FtpConn {
    stream: RustlsFtpStream,
    mfmt_supported: bool,
}

pub struct FtpBackend {
    tx: mpsc::UnboundedSender<FtpCmd>,
}

impl FtpBackend {
    pub fn new(settings: FtpSettings) -> Self {
        let (tx, mut rx) = mpsc::unbounded_channel::<FtpCmd>();
        std::thread::Builder::new()
            .name(format!("winc-sftp-ftp-{}", settings.host))
            .spawn(move || {
                let mut conn: Option<FtpConn> = None;
                while let Some(cmd) = rx.blocking_recv() {
                    if matches!(cmd, FtpCmd::Disconnect { .. }) {
                        if let Some(mut current) = conn.take() {
                            let _ = current.stream.quit();
                        }
                        if let FtpCmd::Disconnect { reply } = cmd {
                            let _ = reply.send(());
                        }
                        continue;
                    }
                    if let Err(err) = ensure_connected(&mut conn, &settings) {
                        reply_error(cmd, err);
                        continue;
                    }
                    let current = conn.as_mut().expect("connection established");
                    if let Err(err) = handle_command(current, cmd) {
                        if is_connection_error(&err.0) {
                            conn = None;
                        }
                    }
                }
            })
            .expect("spawn ftp worker thread");
        Self { tx }
    }

    async fn call<T>(&self, make: impl FnOnce(oneshot::Sender<Result<T>>) -> FtpCmd) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(make(tx))
            .map_err(|_| AppError::new("FTP worker is not running"))?;
        rx.await
            .map_err(|_| AppError::new("FTP worker dropped the request"))?
    }
}

fn reply_error(cmd: FtpCmd, err: AppError) {
    let message = err;
    match cmd {
        FtpCmd::List { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::Lstat { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::Read { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::Write { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::Mkdir { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::RemoveFile { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::RemoveDir { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::Rename { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::Chmod { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::SetTimes { reply, .. } => {
            let _ = reply.send(Err(message));
        }
        FtpCmd::Disconnect { reply } => {
            let _ = reply.send(());
        }
    }
}

fn handle_command(conn: &mut FtpConn, cmd: FtpCmd) -> Result<()> {
    match cmd {
        FtpCmd::List { dir, reply } => {
            let _ = reply.send(list_dir(conn, &dir));
        }
        FtpCmd::Lstat { path, reply } => {
            let _ = reply.send(lstat(conn, &path));
        }
        FtpCmd::Read { path, reply } => {
            let result = conn
                .stream
                .retr_as_buffer(&path)
                .map(|cursor| cursor.into_inner())
                .map_err(|err| AppError::new(format!("FTP read '{path}': {err}")));
            let _ = reply.send(result);
        }
        FtpCmd::Write { path, data, reply } => {
            let mut cursor = Cursor::new(data);
            let result = conn
                .stream
                .put_file(&path, &mut cursor)
                .map(|_| ())
                .map_err(|err| AppError::new(format!("FTP write '{path}': {err}")));
            let _ = reply.send(result);
        }
        FtpCmd::Mkdir { path, reply } => {
            let result = conn
                .stream
                .mkdir(&path)
                .map_err(|err| AppError::new(format!("FTP mkdir '{path}': {err}")));
            let _ = reply.send(result);
        }
        FtpCmd::RemoveFile { path, reply } => {
            let result = conn
                .stream
                .rm(&path)
                .map_err(|err| AppError::new(format!("FTP delete '{path}': {err}")));
            let _ = reply.send(result);
        }
        FtpCmd::RemoveDir { path, reply } => {
            let result = conn
                .stream
                .rmdir(&path)
                .map_err(|err| AppError::new(format!("FTP rmdir '{path}': {err}")));
            let _ = reply.send(result);
        }
        FtpCmd::Rename { from, to, reply } => {
            let result = conn
                .stream
                .rename(&from, &to)
                .map_err(|err| AppError::new(format!("FTP rename '{from}' -> '{to}': {err}")));
            let _ = reply.send(result);
        }
        FtpCmd::Chmod { path, mode, reply } => {
            let command = format!("CHMOD {:o} {path}", mode & 0o7777);
            let result = conn
                .stream
                .site(command)
                .map(|_| ())
                .map_err(|err| AppError::new(format!("FTP SITE CHMOD failed: {err}")));
            let _ = reply.send(result);
        }
        FtpCmd::SetTimes { path, mtime, reply } => {
            if !conn.mfmt_supported {
                let _ = reply.send(Ok(()));
                return Ok(());
            }
            let stamp = utc_timestamp(mtime);
            let command = format!("MFMT {stamp} {path}");
            let result = conn
                .stream
                .custom_command(command, &[Status::File, Status::CommandOk])
                .map(|_| ())
                .map_err(|err| {
                    conn.mfmt_supported = false;
                    AppError::new(format!("FTP MFMT unsupported or failed: {err}"))
                });
            let _ = reply.send(result);
        }
        FtpCmd::Disconnect { reply } => {
            let _ = reply.send(());
        }
    }
    Ok(())
}

fn ensure_connected(conn: &mut Option<FtpConn>, settings: &FtpSettings) -> Result<()> {
    if conn.is_some() {
        return Ok(());
    }
    let connection = connect(settings)?;
    *conn = Some(connection);
    Ok(())
}

fn connect(settings: &FtpSettings) -> Result<FtpConn> {
    let timeout = Duration::from_millis(settings.timeout_ms.max(1000));
    let addresses: Vec<SocketAddr> = (settings.host.as_str(), settings.port)
        .to_socket_addrs()
        .map_err(|err| AppError::new(format!("cannot resolve {}: {err}", settings.host)))?
        .collect();
    if addresses.is_empty() {
        return Err(AppError::new(format!(
            "no address found for {}",
            settings.host
        )));
    }
    let mut last_error = None;
    let mut tcp = None;
    for addr in addresses {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => {
                tcp = Some(stream);
                break;
            }
            Err(err) => last_error = Some(err),
        }
    }
    let tcp = tcp.ok_or_else(|| {
        AppError::new(format!(
            "cannot connect to {}:{}: {}",
            settings.host,
            settings.port,
            last_error
                .map(|err| err.to_string())
                .unwrap_or_else(|| "unknown error".into())
        ))
    })?;
    let _ = tcp.set_nodelay(true);

    let mut stream = match settings.secure {
        SecureMode::Implicit => {
            let config = build_tls_config(settings)?;
            RustlsFtpStream::connect_secure_implicit_with_stream(
                tcp,
                RustlsConnector::from(Arc::new(config)),
                &settings.host,
            )
            .map_err(|err| AppError::new(format!("FTPS implicit handshake failed: {err}")))?
        }
        mode => {
            let plain = RustlsFtpStream::connect_with_stream(tcp)
                .map_err(|err| AppError::new(format!("FTP connect failed: {err}")))?;
            match mode {
                SecureMode::Off => plain,
                SecureMode::Explicit => {
                    let config = build_tls_config(settings)?;
                    plain
                        .into_secure(RustlsConnector::from(Arc::new(config)), &settings.host)
                        .map_err(|err| AppError::new(format!("FTPS AUTH TLS failed: {err}")))?
                }
                SecureMode::ControlOnly => {
                    let config = build_tls_config(settings)?;
                    plain
                        .into_secure_control_only(
                            RustlsConnector::from(Arc::new(config)),
                            &settings.host,
                        )
                        .map_err(|err| {
                            AppError::new(format!("FTPS control-only AUTH TLS failed: {err}"))
                        })?
                }
                SecureMode::Implicit => unreachable!(),
            }
        }
    };
    if !settings.passive {
        stream = stream.active_mode(timeout);
    }
    stream
        .login(settings.username.as_str(), settings.password.as_str())
        .map_err(|err| {
            AppError::new(format!(
                "FTP authentication failed for {}@{}: {err}",
                settings.username, settings.host
            ))
        })?;
    stream
        .transfer_type(FileType::Binary)
        .map_err(|err| AppError::new(format!("FTP TYPE I failed: {err}")))?;
    Ok(FtpConn {
        stream,
        mfmt_supported: true,
    })
}

fn build_tls_config(settings: &FtpSettings) -> Result<ClientConfig> {
    let provider_value = suppaftp::rustls::crypto::ring::default_provider();
    let _ = provider_value.clone().install_default();
    let provider = Arc::new(provider_value);
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|err| AppError::new(format!("TLS config error: {err}")))?;
    if !settings.reject_unauthorized {
        return Ok(builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(NoCertificateVerification { provider }))
            .with_no_client_auth());
    }
    let mut roots = suppaftp::rustls::RootCertStore::empty();
    for cert in rustls_native_certs::load_native_certs().certs {
        let _ = roots.add(cert);
    }
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    for pem in &settings.ca {
        let mut cursor = Cursor::new(pem.as_bytes());
        for cert in rustls_pemfile::certs(&mut cursor) {
            if let Ok(cert) = cert {
                let _ = roots.add(cert);
            }
        }
    }
    Ok(builder.with_root_certificates(roots).with_no_client_auth())
}

#[derive(Debug)]
struct NoCertificateVerification {
    provider: Arc<suppaftp::rustls::crypto::CryptoProvider>,
}

impl suppaftp::rustls::client::danger::ServerCertVerifier for NoCertificateVerification {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<
        suppaftp::rustls::client::danger::ServerCertVerified,
        suppaftp::rustls::Error,
    > {
        Ok(suppaftp::rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &suppaftp::rustls::DigitallySignedStruct,
    ) -> std::result::Result<
        suppaftp::rustls::client::danger::HandshakeSignatureValid,
        suppaftp::rustls::Error,
    > {
        suppaftp::rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &suppaftp::rustls::DigitallySignedStruct,
    ) -> std::result::Result<
        suppaftp::rustls::client::danger::HandshakeSignatureValid,
        suppaftp::rustls::Error,
    > {
        suppaftp::rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<suppaftp::rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn parse_line(line: &str, mlsd: bool) -> Option<suppaftp::list::File> {
    if line.trim().is_empty() || line.starts_with("total ") {
        return None;
    }
    if mlsd {
        if let Ok(file) = ListParser::parse_mlsd(line) {
            return Some(file);
        }
    }
    ListParser::parse_posix(line)
        .or_else(|_| ListParser::parse_dos(line))
        .ok()
}

fn permission_mode(file: &suppaftp::list::File) -> Option<u32> {
    let mut mode = 0u32;
    for (query, shift) in [
        (PosixPexQuery::Owner, 6),
        (PosixPexQuery::Group, 3),
        (PosixPexQuery::Others, 0),
    ] {
        if file.can_read(query) {
            mode |= 4 << shift;
        }
        if file.can_write(query) {
            mode |= 2 << shift;
        }
        if file.can_execute(query) {
            mode |= 1 << shift;
        }
    }
    (mode != 0).then_some(mode)
}

fn list_dir(conn: &mut FtpConn, dir: &str) -> Result<Vec<FileEntry>> {
    let target = if dir == "." { None } else { Some(dir) };
    let mut mlsd = true;
    let lines = match conn.stream.mlsd(target) {
        Ok(lines) => lines,
        Err(_) => {
            mlsd = false;
            conn.stream
                .list(target)
                .map_err(|err| AppError::new(format!("FTP list '{dir}': {err}")))?
        }
    };
    let mut entries = Vec::new();
    for line in lines {
        let Some(file) = parse_line(&line, mlsd) else {
            continue;
        };
        let name = file.name().to_owned();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        let kind = if file.is_directory() {
            FileKind::Dir
        } else if file.is_symlink() {
            FileKind::Symlink
        } else if file.is_file() {
            FileKind::File
        } else {
            FileKind::Other
        };
        entries.push(FileEntry {
            path: crate::path::remote_join(dir, &name),
            name,
            kind,
            size: file.size() as u64,
            mtime: Some(file.modified()),
            mode: permission_mode(&file),
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

fn lstat(conn: &mut FtpConn, path: &str) -> Result<FileEntry> {
    let normalized = crate::path::remote_normalize(path);
    if normalized == "/" || normalized == "." {
        return Ok(FileEntry {
            name: crate::path::remote_name(&normalized),
            path: normalized,
            kind: FileKind::Dir,
            size: 0,
            mtime: None,
            mode: Some(0o755),
        });
    }
    let parent = crate::path::remote_parent(&normalized);
    let name = crate::path::remote_name(&normalized);
    let entries = list_dir(conn, &parent)?;
    entries
        .into_iter()
        .find(|entry| entry.name == name)
        .ok_or_else(|| AppError::new(format!("FTP path does not exist: {path}")))
}

fn is_connection_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "connection error",
        "connection reset",
        "broken pipe",
        "not connected",
        "invalid response: 421",
        "unexpected eof",
        "failed to fill whole buffer",
        "channel closed",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Format a UNIX timestamp as `YYYYMMDDHHMMSS` in UTC for the FTP MFMT command.
fn utc_timestamp(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}{m:02}{d:02}{hour:02}{minute:02}{second:02}")
}

#[async_trait]
impl RemoteBackend for FtpBackend {
    fn protocol(&self) -> Protocol {
        Protocol::Ftp
    }

    async fn list(&self, dir: &str) -> Result<Vec<FileEntry>> {
        let dir = dir.to_owned();
        self.call(|reply| FtpCmd::List { dir, reply }).await
    }

    async fn lstat(&self, path: &str) -> Result<FileEntry> {
        let path = path.to_owned();
        self.call(|reply| FtpCmd::Lstat { path, reply }).await
    }

    async fn read(&self, path: &str) -> Result<Vec<u8>> {
        let path = path.to_owned();
        self.call(|reply| FtpCmd::Read { path, reply }).await
    }

    async fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        let path = path.to_owned();
        let data = data.to_vec();
        self.call(|reply| FtpCmd::Write { path, data, reply }).await
    }

    async fn mkdir(&self, path: &str) -> Result<()> {
        let path = path.to_owned();
        self.call(|reply| FtpCmd::Mkdir { path, reply }).await
    }

    async fn remove_file(&self, path: &str) -> Result<()> {
        let path = path.to_owned();
        self.call(|reply| FtpCmd::RemoveFile { path, reply }).await
    }

    async fn remove_dir(&self, path: &str) -> Result<()> {
        let path = path.to_owned();
        self.call(|reply| FtpCmd::RemoveDir { path, reply }).await
    }

    async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let from = from.to_owned();
        let to = to.to_owned();
        self.call(|reply| FtpCmd::Rename { from, to, reply }).await
    }

    async fn rename_atomic(&self, _from: &str, _to: &str) -> Result<bool> {
        Ok(false)
    }

    async fn chmod(&self, path: &str, mode: u32) -> Result<()> {
        let path = path.to_owned();
        self.call(|reply| FtpCmd::Chmod { path, mode, reply }).await
    }

    async fn set_times(&self, path: &str, _atime: SystemTime, mtime: SystemTime) -> Result<()> {
        let path = path.to_owned();
        self.call(|reply| FtpCmd::SetTimes { path, mtime, reply })
            .await
    }

    async fn readlink(&self, _path: &str) -> Result<String> {
        Err(AppError::new("FTP does not support symbolic links"))
    }

    async fn symlink(&self, _target: &str, _link: &str) -> Result<()> {
        Err(AppError::new("FTP does not support symbolic links"))
    }

    fn supports_symlink(&self) -> bool {
        false
    }

    async fn disconnect(&self) {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(FtpCmd::Disconnect { reply: tx }).is_ok() {
            let _ = rx.await;
        }
    }
}
