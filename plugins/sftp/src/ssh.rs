//! Safe construction of the `ssh` command line for "Open SSH Terminal".
//!
//! Configuration files can come from an untrusted cloned repository, so the
//! destination host and `sshCustomParams` must never smuggle options that let
//! OpenSSH execute local commands, include external config, or load libraries.

use crate::config::Config;
use crate::error::{AppError, Result};
use crate::project::expand_home;

/// Short options that accept a value (and do not load external libraries or
/// configurations). `-I` is intentionally excluded.
const ARG_FLAGS: &[char] = &[
    'b', 'c', 'D', 'e', 'J', 'L', 'l', 'm', 'p', 'Q', 'R', 'W', 'w',
];

const NO_ARG_FLAGS: &[char] = &[
    '4', '6', 'a', 'A', 'C', 'k', 'n', 'N', 'q', 'T', 't', 'v', 'V', 'x', 'X', 'Y', 'y',
];

/// Options accepted via `-o`. Anything not listed is rejected; this replaces
/// the previous denylist which could be bypassed with quoting or new options
/// such as `SmartcardDevice`.
const ALLOWED_OPTIONS: &[&str] = &[
    "connecttimeout",
    "connectionattempts",
    "serveraliveinterval",
    "serveralivecountmax",
    "tcpkeepalive",
    "compression",
    "preferredauthentications",
    "pubkeyauthentication",
    "passwordauthentication",
    "kbdinteractiveauthentication",
    "identitiesonly",
    "loglevel",
];

/// Build the argv passed to Winc's terminal for the configured SFTP server.
pub fn build_argv(cfg: &Config) -> Result<Vec<String>> {
    validate_host(&cfg.host)?;
    validate_username(&cfg.username)?;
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
        let key = expand_home(key);
        validate_path_value("privateKeyPath", &key)?;
        argv.push("-i".into());
        argv.push(key);
    }
    if let Some(extra) = &cfg.ssh_custom_params {
        argv.extend(parse_custom_params(extra)?);
    }
    argv.push(cfg.host.clone());
    Ok(argv)
}

fn validate_host(host: &str) -> Result<()> {
    if host.is_empty()
        || host.starts_with('-')
        || host.contains('@')
        || host
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '/')
        || !host.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']' | '%')
        })
    {
        return Err(AppError::new(format!("unsafe SSH host '{host}'")));
    }
    Ok(())
}

fn validate_username(value: &str) -> Result<()> {
    if value
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '@')
    {
        return Err(AppError::new("unsafe SSH username value"));
    }
    Ok(())
}

fn validate_path_value(field: &str, value: &str) -> Result<()> {
    if value.is_empty() || value.chars().any(|c| c.is_control()) {
        return Err(AppError::new(format!("unsafe SSH {field} value")));
    }
    Ok(())
}

fn tokenize(input: &str) -> Result<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    for ch in input.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                has_token = true;
            }
            c if c.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c if c.is_control() => {
                return Err(AppError::new("sshCustomParams contains control characters"));
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if quote.is_some() {
        return Err(AppError::new("sshCustomParams contains an unclosed quote"));
    }
    if has_token {
        tokens.push(current);
    }
    Ok(tokens)
}

fn validate_option(option: &str) -> Result<()> {
    let trimmed = option.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | '\\'))
    {
        return Err(AppError::new("invalid SSH option in sshCustomParams"));
    }
    let key = trimmed
        .split(['=', ' ', '\t'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if key.is_empty() || !ALLOWED_OPTIONS.contains(&key.as_str()) {
        return Err(AppError::new(format!(
            "SSH option '{key}' is not allowed in sshCustomParams"
        )));
    }
    Ok(())
}

fn parse_custom_params(extra: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut tokens = tokenize(extra)?.into_iter();
    while let Some(token) = tokens.next() {
        if token == "--" || !token.starts_with('-') || token == "-" {
            return Err(AppError::new(
                "sshCustomParams may only contain SSH options (no destinations or commands)",
            ));
        }
        let chars: Vec<char> = token.chars().collect();
        let mut index = 1usize;
        while index < chars.len() {
            let flag = chars[index];
            if flag == 'o' {
                let attached: String = chars[index + 1..].iter().collect();
                let option = if attached.is_empty() {
                    tokens
                        .next()
                        .ok_or_else(|| AppError::new("missing value for SSH -o option"))?
                } else {
                    attached
                };
                validate_option(&option)?;
                out.push("-o".into());
                out.push(option);
                break;
            }
            if matches!(flag, 'F' | 'E' | 'S' | 'O' | 'I') {
                return Err(AppError::new(format!(
                    "SSH option '-{flag}' is not allowed in sshCustomParams"
                )));
            }
            if ARG_FLAGS.contains(&flag) {
                let attached: String = chars[index + 1..].iter().collect();
                let value = if attached.is_empty() {
                    tokens
                        .next()
                        .ok_or_else(|| AppError::new(format!("missing value for SSH -{flag}")))?
                } else {
                    attached
                };
                if value.is_empty()
                    || value
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '"' | '\'' | '\\'))
                {
                    return Err(AppError::new(format!(
                        "invalid value for SSH option '-{flag}'"
                    )));
                }
                out.push(format!("-{flag}"));
                out.push(value);
                break;
            }
            if NO_ARG_FLAGS.contains(&flag) {
                out.push(format!("-{flag}"));
                index += 1;
                continue;
            }
            return Err(AppError::new(format!(
                "SSH option '-{flag}' is not allowed in sshCustomParams"
            )));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigSet;

    fn cfg_with(extra: Option<&str>, host: &str) -> Config {
        let mut set = ConfigSet::parse(
            &serde_json::json!({"host":"example.com","username":"u","remotePath":"/"}).to_string(),
        )
        .unwrap();
        let mut cfg = set.resolve_entry(0).unwrap();
        cfg.host = host.to_owned();
        cfg.ssh_custom_params = extra.map(str::to_owned);
        cfg
    }

    #[test]
    fn plain_ssh_command_is_allowed() {
        let argv = build_argv(&cfg_with(
            Some("-o ServerAliveInterval=30 -o ConnectTimeout=10 -4"),
            "host.example",
        ))
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "ssh",
                "-l",
                "u",
                "-o",
                "ServerAliveInterval=30",
                "-o",
                "ConnectTimeout=10",
                "-4",
                "host.example"
            ]
        );
    }

    #[test]
    fn dangerous_options_are_rejected() {
        for extra in [
            "-oProxyCommand=sh -c touch_pwned",
            "-o ProxyCommand=id",
            "-o LocalCommand=id",
            "-o RemoteCommand=id",
            "-o KnownHostsCommand=id",
            "-o Include=/tmp/config",
            "-o PKCS11Provider=/tmp/lib.so",
            "-o SmartcardDevice=/tmp/lib.so",
            "-o SecurityKeyProvider=/tmp/lib.so",
            "-F /tmp/ssh_config",
            "-I /tmp/lib.so",
            "-o \"ProxyCommand=id\"",
            "-o '\"ProxyCommand\" cmd'",
            "-o \"\\\"ProxyCommand\\\" cmd\"",
            "extra-destination",
        ] {
            assert!(
                build_argv(&cfg_with(Some(extra), "host.example")).is_err(),
                "{extra}"
            );
        }
    }

    #[test]
    fn malicious_host_is_rejected() {
        assert!(build_argv(&cfg_with(None, "-oProxyCommand=id")).is_err());
        assert!(build_argv(&cfg_with(None, "host name")).is_err());
        assert!(build_argv(&cfg_with(None, "user@host")).is_err());
    }

    #[test]
    fn private_key_path_with_space_is_allowed() {
        let mut set = ConfigSet::parse(
            r#"{"host":"example.com","username":"u","remotePath":"/","privateKeyPath":"/tmp/my key"}"#,
        )
        .unwrap();
        let cfg = set.resolve_entry(0).unwrap();
        let argv = build_argv(&cfg).unwrap();
        assert!(argv.windows(2).any(|w| w == ["-i", "/tmp/my key"]));
    }
}
