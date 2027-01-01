//! Helpers for talking to Winc: RPC requests, notifications, dialogs, and
//! workspace file access through Winc's file APIs (works for local and SSH workspaces).

use crate::error::{AppError, Result};
use crate::path::WsPath;
use base64::Engine as _;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::time::Duration;
use winc_plugin::{Cancel, Host};

use base64::engine::general_purpose::STANDARD as BASE64;
const CHUNK: usize = 512 * 1024;
const WHOLE_LIMIT: usize = 16 * 1024 * 1024;

/// One request to Winc without error string conversion.
pub async fn rpc_raw(
    host: &Host,
    method: &'static str,
    params: Value,
    timeout: Duration,
) -> std::result::Result<Value, (i32, String)> {
    let host = host.clone();
    tokio::task::spawn_blocking(move || {
        match host.request(method, params, timeout, &Cancel::default()) {
            Ok(value) => Ok(value),
            Err(err) => {
                let value = err.to_value(host.messages());
                Err((
                    value["code"].as_i64().unwrap_or(-32007) as i32,
                    value["message"]
                        .as_str()
                        .unwrap_or("request failed")
                        .to_owned(),
                ))
            }
        }
    })
    .await
    .map_err(|err| (-32007, format!("request task failed: {err}")))?
}

pub async fn rpc(
    host: &Host,
    method: &'static str,
    params: Value,
    timeout: Duration,
) -> Result<Value> {
    rpc_raw(host, method, params, timeout)
        .await
        .map_err(|(_, message)| AppError::new(format!("{method}: {message}")))
}

pub fn place_object(place: &WsPath) -> Map<String, Value> {
    let mut map = Map::new();
    match place {
        WsPath::Local(path) => {
            map.insert("path".into(), Value::String(path.clone()));
            map.insert("remote".into(), Value::Null);
        }
        WsPath::Remote { host, path } => {
            map.insert("path".into(), Value::Null);
            map.insert("remote".into(), json!({"host": host, "path": path}));
        }
    }
    map
}

pub fn place_params(place: &WsPath, extra: Value) -> Value {
    let mut map = place_object(place);
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            map.insert(key, value);
        }
    }
    Value::Object(map)
}

fn parse_file_payload(value: &Value) -> Result<Vec<u8>> {
    if let Some(text) = value.get("text").and_then(Value::as_str) {
        return Ok(text.as_bytes().to_vec());
    }
    if let Some(data) = value.get("base64").and_then(Value::as_str) {
        return BASE64
            .decode(data)
            .map_err(|err| AppError::new(format!("invalid base64 from Winc: {err}")));
    }
    Err(AppError::new("unexpected file response from Winc"))
}

/// Read a workspace file via Winc. When `unsaved` is true the editor buffer is
/// preferred (falling back to disk if the file is not open as a text document).
pub async fn read_file(host: &Host, place: &WsPath, unsaved: bool) -> Result<Vec<u8>> {
    if unsaved {
        let params = place_params(place, json!({"unsaved": true}));
        if let Ok(value) = rpc_raw(host, "winc/readFile", params, Duration::from_secs(60)).await {
            if let Ok(bytes) = parse_file_payload(&value) {
                return Ok(bytes);
            }
        }
    }
    let params = place_params(place, json!({}));
    match rpc_raw(host, "winc/readFile", params, Duration::from_secs(60)).await {
        Ok(value) => parse_file_payload(&value),
        Err((code, message)) => {
            // -32001 is TOO_LARGE: read with ranges.
            if code != -32001 && !message.contains("too large") && !message.contains("过大") {
                return Err(AppError::new(format!("read file failed: {message}")));
            }
            read_file_chunked(host, place).await
        }
    }
}

/// Read a file for upload. Editor buffers are text decoded by Winc and would
/// re-encode legacy encodings (GBK, UTF-16) as UTF-8, corrupting the remote
/// file. Only use the unsaved editor buffer when the on-disk file is valid
/// UTF-8 text; otherwise upload the original bytes from disk.
pub async fn read_file_for_upload(host: &Host, place: &WsPath) -> Result<Vec<u8>> {
    fn is_utf8_text(bytes: &[u8]) -> bool {
        !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok()
    }
    let disk = read_file(host, place, false).await;
    match disk {
        Ok(bytes) if is_utf8_text(&bytes) => match read_file(host, place, true).await {
            Ok(buffer) => Ok(buffer),
            Err(_) => Ok(bytes),
        },
        Ok(bytes) => Ok(bytes),
        Err(err) => match read_file(host, place, true).await {
            Ok(buffer) => Ok(buffer),
            Err(_) => Err(err),
        },
    }
}

async fn read_file_chunked(host: &Host, place: &WsPath) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut offset: u64 = 0;
    loop {
        let params = place_params(
            place,
            json!({"range": true, "offset": offset, "length": CHUNK}),
        );
        let value = rpc(host, "winc/readFile", params, Duration::from_secs(60)).await?;
        let data = value
            .get("base64")
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::new("range read returned no data"))?;
        let bytes = BASE64
            .decode(data)
            .map_err(|err| AppError::new(format!("invalid base64 from Winc: {err}")))?;
        let total = value.get("length").and_then(Value::as_u64).unwrap_or(0);
        if bytes.is_empty() {
            break;
        }
        out.extend_from_slice(&bytes);
        offset += bytes.len() as u64;
        if total > 0 && offset >= total {
            break;
        }
        if bytes.len() < CHUNK {
            break;
        }
    }
    Ok(out)
}

/// Write a workspace file via Winc using base64 payloads (file permission only).
pub async fn write_file(host: &Host, place: &WsPath, data: &[u8]) -> Result<()> {
    write_file_scoped(host, place, data, &[]).await
}

/// Write a workspace file. Files up to 16 MiB use `winc/writeFile`; larger
/// local-workspace files bypass Winc's 16 MiB protocol limit with an atomic
/// local write restricted to one of `allowed_roots`.
pub async fn write_file_scoped(
    host: &Host,
    place: &WsPath,
    data: &[u8],
    allowed_roots: &[PathBuf],
) -> Result<()> {
    if data.len() <= WHOLE_LIMIT {
        let params = place_params(place, json!({"base64": BASE64.encode(data)}));
        rpc(host, "winc/writeFile", params, Duration::from_secs(60)).await?;
        return Ok(());
    }
    if let WsPath::Local(path) = place {
        if allowed_roots.is_empty() {
            return Err(AppError::new(
                "file exceeds 16 MiB and no local write roots were provided",
            ));
        }
        let path = PathBuf::from(path);
        let data = data.to_vec();
        let roots = allowed_roots.to_vec();
        tokio::task::spawn_blocking(move || {
            crate::fsutil::write_local_file_with_roots(&path, &data, &roots)
        })
        .await
        .map_err(|err| AppError::new(format!("write task failed: {err}")))?
    } else {
        let total = data.len();
        let mut offset = 0usize;
        while offset < total {
            let end = (offset + CHUNK).min(total);
            let chunk = BASE64.encode(&data[offset..end]);
            let params = place_params(
                place,
                json!({
                    "base64": chunk,
                    "offset": offset,
                    "length": total,
                }),
            );
            rpc(host, "winc/writeFile", params, Duration::from_secs(60)).await?;
            offset = end;
        }
        Ok(())
    }
}

pub fn notify(host: &Host, message: &str, error: bool) {
    let mut message: String = message.chars().take(480).collect();
    if message.trim().is_empty() {
        message = "SFTP".to_owned();
    }
    let mut params = json!({"message": message});
    if error {
        params["level"] = Value::String("error".into());
    }
    host.notify("winc/notify", params);
}

pub async fn show_input(
    host: &Host,
    title: &str,
    placeholder: &str,
    password: bool,
) -> Option<String> {
    let params = json!({
        "title": title,
        "placeholder": placeholder,
        "value": "",
        "password": password,
    });
    match rpc_raw(host, "winc/showInput", params, Duration::from_secs(300)).await {
        Ok(value) => value
            .get("value")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| value.as_str().map(str::to_owned)),
        Err(_) => None,
    }
}

/// Show a pick list. Returns the selected index.
pub async fn show_pick(
    host: &Host,
    title: &str,
    items: Vec<Value>,
    placeholder: &str,
    selected: usize,
) -> Option<usize> {
    let params = json!({
        "title": title,
        "items": items,
        "placeholder": placeholder,
        "selected": selected,
    });
    match rpc_raw(host, "winc/showPick", params, Duration::from_secs(300)).await {
        Ok(value) => value
            .get("index")
            .and_then(Value::as_u64)
            .map(|n| n as usize),
        Err(_) => None,
    }
}

pub async fn choose_files(host: &Host, title: &str, multiple: bool) -> Vec<String> {
    let params = json!({"title": title, "multiple": multiple});
    match rpc_raw(host, "winc/chooseFile", params, Duration::from_secs(300)).await {
        Ok(value) => value
            .get("paths")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// `winc/openFile` is a notification in the Winc plugin protocol (not an RPC
/// request), so it must be sent without an id.
pub async fn open_file(
    host: &Host,
    place: &WsPath,
    line: Option<u32>,
    read_only: bool,
) -> Result<()> {
    let mut params = place_params(place, json!({}));
    if let Some(line) = line {
        params["line"] = json!(line);
    }
    if read_only {
        params["readOnly"] = json!(true);
    }
    host.notify("winc/openFile", params);
    Ok(())
}

pub async fn show_diff(
    host: &Host,
    title: &str,
    left_title: &str,
    left_text: &str,
    right_title: &str,
    right_text: &str,
) -> Result<()> {
    let params = json!({
        "title": title,
        "left": {"title": left_title, "text": left_text},
        "right": {"title": right_title, "text": right_text},
    });
    rpc(host, "winc/showDiff", params, Duration::from_secs(30)).await?;
    Ok(())
}

pub async fn open_terminal(
    host: &Host,
    argv: Vec<String>,
    title: &str,
    cwd: Option<&WsPath>,
) -> Result<()> {
    let mut params = json!({"argv": argv, "title": title, "show": true});
    if let Some(cwd) = cwd {
        let mut map = place_object(cwd);
        params["cwd"] = Value::Object(std::mem::take(&mut map));
    }
    rpc(host, "winc/openTerminal", params, Duration::from_secs(30)).await?;
    Ok(())
}

/// Run a program on the workspace host (local or remote) and return stdout/stderr/code.
pub async fn run(
    host: &Host,
    argv: Vec<String>,
    cwd: Option<&WsPath>,
    timeout_secs: u64,
) -> Result<Value> {
    let mut params = json!({"argv": argv, "timeout": timeout_secs});
    if let Some(cwd) = cwd {
        params["cwd"] = Value::Object(place_object(cwd));
    }
    rpc(
        host,
        "winc/run",
        params,
        Duration::from_secs(timeout_secs + 5),
    )
    .await
}

pub fn set_status(host: &Host, id: &str, text: Option<&str>, tooltip: &str) {
    match text {
        Some(text) => {
            let mut params = json!({"id": id, "text": text});
            if !tooltip.is_empty() {
                params["tooltip"] = Value::String(tooltip.to_owned());
            }
            host.notify("winc/setStatus", params);
        }
        None => {
            host.notify("winc/setStatus", json!({"id": id, "text": Value::Null}));
        }
    }
}
