//! Workspace paths (local or Winc SSH remote) and POSIX remote path helpers.

use crate::error::{AppError, Result};
use serde_json::{Value, json};

/// A file location in the current Winc workspace. `local` holds an absolute local
/// path; `remote` holds `(host, path)` for a Winc SSH workspace.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WsPath {
    Local(String),
    Remote { host: String, path: String },
}

impl WsPath {
    pub fn from_place(value: &Value) -> Option<Self> {
        if let Some(path) = value.get("path").and_then(Value::as_str) {
            return Some(Self::Local(path.to_owned()));
        }
        let remote = value.get("remote")?;
        let host = remote.get("host")?.as_str()?.to_owned();
        let path = remote.get("path")?.as_str()?.to_owned();
        Some(Self::Remote { host, path })
    }

    pub fn identity(&self) -> String {
        match self {
            Self::Local(path) => format!("local:{path}"),
            Self::Remote { host, path } => format!("remote:{host}:{path}"),
        }
    }

    pub fn to_ref_json(&self) -> Value {
        match self {
            Self::Local(path) => json!({"path": path, "remote": Value::Null}),
            Self::Remote { host, path } => {
                json!({"path": Value::Null, "remote": {"host": host, "path": path}})
            }
        }
    }

    pub fn as_local(&self) -> Option<&str> {
        match self {
            Self::Local(path) => Some(path),
            Self::Remote { .. } => None,
        }
    }

    /// Display form used in messages and identity keys.
    pub fn display(&self) -> String {
        match self {
            Self::Local(path) => path.clone(),
            Self::Remote { host, path } => format!("{host}:{path}"),
        }
    }

    /// Join a relative POSIX-ish path onto this location.
    pub fn join_rel(&self, rel: &str) -> Self {
        let rel = rel.trim_start_matches(['/', '\\']);
        match self {
            Self::Local(root) => {
                let mut path = std::path::PathBuf::from(root);
                for part in rel
                    .split(['/', '\\'])
                    .filter(|p| !p.is_empty() && *p != "." && *p != "..")
                {
                    path.push(part);
                }
                Self::Local(path.to_string_lossy().into_owned())
            }
            Self::Remote { host, path } => Self::Remote {
                host: host.clone(),
                path: remote_join(path, rel),
            },
        }
    }

    /// Return the relative path under `root` if `self` is inside it.
    pub fn strip_root(&self, root: &WsPath) -> Option<String> {
        match (self, root) {
            (Self::Local(path), Self::Local(root)) => {
                let path = std::path::Path::new(path);
                let root = std::path::Path::new(root);
                if path == root {
                    return Some(String::new());
                }
                path.strip_prefix(root)
                    .ok()
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
            }
            (
                Self::Remote { host, path },
                Self::Remote {
                    host: root_host,
                    path: root_path,
                },
            ) => {
                if host != root_host {
                    return None;
                }
                let p = remote_normalize(path);
                let r = remote_normalize(root_path);
                if p == r {
                    return Some(String::new());
                }
                let prefix = if r.ends_with('/') {
                    r.clone()
                } else {
                    format!("{r}/")
                };
                p.strip_prefix(&prefix).map(str::to_owned)
            }
            _ => None,
        }
    }
}

/// Parse a `winc/action` context file location (single path/remote pair).
pub fn ws_from_action_context(context: &Value) -> Option<WsPath> {
    if let Some(path) = context.get("path").and_then(Value::as_str) {
        return Some(WsPath::Local(path.to_owned()));
    }
    let remote = context.get("remote")?;
    let host = remote.get("host")?.as_str()?;
    let path = remote.get("path")?.as_str()?;
    Some(WsPath::Remote {
        host: host.to_owned(),
        path: path.to_owned(),
    })
}

/// Parse all paths from a multi-select action context.
pub fn ws_paths_from_action_context(context: &Value) -> Vec<WsPath> {
    let mut out = Vec::new();
    if let Some(items) = context.get("paths").and_then(Value::as_array) {
        let remotes = context
            .get("remote")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for (index, item) in items.iter().enumerate() {
            if let Some(path) = item.as_str() {
                out.push(WsPath::Local(path.to_owned()));
            } else if let Some(remote) = remotes.get(index)
                && let (Some(host), Some(path)) = (
                    remote.get("host").and_then(Value::as_str),
                    remote.get("path").and_then(Value::as_str),
                )
            {
                out.push(WsPath::Remote {
                    host: host.to_owned(),
                    path: path.to_owned(),
                });
            }
        }
    } else if let Some(path) = ws_from_action_context(context) {
        out.push(path);
    }
    out
}

// ---------------------------------------------------------------------------
// POSIX remote path helpers
// ---------------------------------------------------------------------------

/// Normalize a POSIX remote path: collapse duplicate slashes and `.` segments.
/// Preserves a leading `/`. Keeps `..` segments (some servers accept them only in
/// limited contexts); callers avoid `..` for mapping.
pub fn remote_normalize(path: &str) -> String {
    let path = path.replace('\\', "/");
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else if joined.is_empty() {
        ".".to_owned()
    } else {
        joined
    }
}

/// Join a base remote path and a relative path. A base of `.` keeps the result relative.
pub fn remote_join(base: &str, rel: &str) -> String {
    let base = remote_normalize(base);
    let rel = rel.replace('\\', "/");
    let rel = rel.trim_start_matches('/');
    if rel.is_empty() {
        return base;
    }
    if base == "." || base.is_empty() {
        remote_normalize(rel)
    } else if base == "/" {
        remote_normalize(&format!("/{rel}"))
    } else {
        remote_normalize(&format!("{base}/{rel}"))
    }
}

pub fn remote_parent(path: &str) -> String {
    let normalized = remote_normalize(path);
    if normalized == "/" || normalized == "." || normalized.is_empty() {
        return normalized;
    }
    match normalized.rfind('/') {
        Some(0) | None => {
            if normalized.starts_with('/') {
                "/".to_owned()
            } else {
                ".".to_owned()
            }
        }
        Some(at) => normalized[..at].to_owned(),
    }
}

pub fn remote_name(path: &str) -> String {
    let normalized = remote_normalize(path);
    let trimmed = normalized.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed).to_owned()
}

/// Ensure a remote path is safe for mapping (no `..` segments escaping upwards).
pub fn remote_is_safe(path: &str) -> Result<()> {
    if path.chars().any(|c| c.is_control()) || path.split(['/', '\\']).any(|part| part == "..") {
        return Err(AppError::new(format!(
            "Remote path is not allowed to contain control characters or '..': {path:?}"
        )));
    }
    Ok(())
}

/// Validate a single directory-entry name reported by a remote server. Rejects
/// path separators, traversal components and empty names so it can be joined to
/// a local directory without escaping it.
pub fn validate_remote_entry_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(|c| c.is_control())
    {
        return Err(AppError::new(format!(
            "Remote entry has an unsafe name: {name:?}"
        )));
    }
    Ok(())
}

/// Paths that must never be uploaded, downloaded or synced: the Git metadata
/// directory (anywhere in the tree) and SFTP configuration files that may hold
/// credentials.
pub fn is_always_excluded(rel: &str) -> bool {
    let rel = rel.replace('\\', "/");
    let rel = rel.trim_start_matches('/');
    let parts: Vec<&str> = rel
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.iter().any(|part| *part == ".git") {
        return true;
    }
    matches!(
        parts.as_slice(),
        [.., ".winc", "sftp.json"] | [.., ".vscode", "sftp.json"]
    )
}

/// Convert a local-looking relative path to a normalized slash path.
pub fn to_posix_rel(rel: &str) -> String {
    let rel = rel.replace('\\', "/");
    let rel = rel.trim_start_matches('/');
    if rel.is_empty() {
        ".".to_owned()
    } else {
        remote_normalize(rel)
    }
}

/// Context directory normalized ("" / "." both mean the workspace root).
pub fn normalize_context(context: &str) -> String {
    let c = context.replace('\\', "/");
    let c = c.trim_start_matches("./").trim_matches('/');
    if c.is_empty() || c == "." {
        String::new()
    } else {
        remote_normalize(c)
    }
}

/// Check whether `rel_file` (slash path relative to workspace) belongs to `context`.
pub fn in_context(rel_file: &str, context: &str) -> bool {
    let context = normalize_context(context);
    if context.is_empty() {
        return true;
    }
    let rel_file = rel_file.trim_start_matches('/');
    rel_file == context || rel_file.starts_with(&format!("{context}/"))
}

/// Strip `context` prefix from a workspace-relative file path.
pub fn strip_context<'a>(rel_file: &'a str, context: &str) -> &'a str {
    let context = normalize_context(context);
    let rel_file = rel_file.trim_start_matches('/');
    if context.is_empty() {
        rel_file
    } else {
        rel_file
            .strip_prefix(&format!("{context}/"))
            .or_else(|| (rel_file == context).then_some(""))
            .unwrap_or(rel_file)
    }
}

/// Simple deterministic FNV-1a hash used to key persisted state.
pub fn stable_hash(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_join_normalizes() {
        assert_eq!(
            remote_join("/var/www", "src/main.py"),
            "/var/www/src/main.py"
        );
        assert_eq!(remote_join(".", "src/main.py"), "src/main.py");
        assert_eq!(remote_join("/", "a/b"), "/a/b");
        assert_eq!(remote_join("/var/www/", "./a//b"), "/var/www/a/b");
    }

    #[test]
    fn remote_parent_and_name() {
        assert_eq!(remote_parent("/var/www/a.txt"), "/var/www");
        assert_eq!(remote_parent("/a"), "/");
        assert_eq!(remote_parent("a/b"), "a");
        assert_eq!(remote_name("/var/www/a.txt"), "a.txt");
        assert_eq!(remote_name("a"), "a");
    }

    #[test]
    fn context_matching() {
        assert!(in_context("app/src/main.py", "app"));
        assert!(!in_context("application/main.py", "app"));
        assert_eq!(strip_context("app/src/main.py", "app"), "src/main.py");
        assert_eq!(normalize_context("./"), "");
        assert_eq!(normalize_context("/app/"), "app");
    }

    #[test]
    fn unsafe_remote_paths_and_names() {
        assert!(remote_is_safe("a/b.txt").is_ok());
        assert!(remote_is_safe("a/../b.txt").is_err());
        assert!(remote_is_safe("a\\..\\b").is_err());
        assert!(validate_remote_entry_name("file.txt").is_ok());
        assert!(validate_remote_entry_name("..").is_err());
        assert!(validate_remote_entry_name("../evil").is_err());
        assert!(validate_remote_entry_name("dir/name").is_err());
        assert!(validate_remote_entry_name("").is_err());
        assert!(validate_remote_entry_name("bad\r\nname").is_err());
        assert!(validate_remote_entry_name("bad\u{7f}name").is_err());
        assert!(remote_is_safe("a\nb").is_err());
        let escaped = WsPath::Local("/work/app".into()).join_rel("../outside.txt");
        assert_eq!(escaped.display(), "/work/app/outside.txt");
    }

    #[test]
    fn always_excluded_paths() {
        assert!(is_always_excluded(".git/config"));
        assert!(is_always_excluded("nested/.git/HEAD"));
        assert!(is_always_excluded(".winc/sftp.json"));
        assert!(is_always_excluded(".vscode/sftp.json"));
        assert!(is_always_excluded("workspace/.winc/sftp.json"));
        assert!(is_always_excluded("workspace/.vscode/sftp.json"));
        assert!(!is_always_excluded(".winc/other.json"));
        assert!(!is_always_excluded("src/main.rs"));
        assert!(!is_always_excluded("sftp.json"));
    }

    #[test]
    fn ws_strip_root() {
        let root = WsPath::Local("/work/app".into());
        let file = WsPath::Local("/work/app/src/a.rs".into());
        assert_eq!(file.strip_root(&root).as_deref(), Some("src/a.rs"));
        let rroot = WsPath::Remote {
            host: "h".into(),
            path: "/work/app".into(),
        };
        let rfile = WsPath::Remote {
            host: "h".into(),
            path: "/work/app/src/a.rs".into(),
        };
        assert_eq!(rfile.strip_root(&rroot).as_deref(), Some("src/a.rs"));
    }
}
