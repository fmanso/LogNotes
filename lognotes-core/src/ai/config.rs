//! The `lognotes-ai.json` file beside the database: where the model lives and how to ask it.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use super::dump::MAX_NODES;

const FILE_NAME: &str = "lognotes-ai.json";
const DEFAULT_ENDPOINT: &str = "/chat/completions";
const DEFAULT_JSON_FIELD: &str = "response_format";
const DEFAULT_TIMEOUT_SECONDS: u64 = 45;
const DEFAULT_MAX_NODES: usize = 200;
const DEFAULT_MAX_PAGES: usize = 300;

#[derive(Clone, PartialEq)]
pub struct Config {
    pub base_url: String,
    pub endpoint: String,
    pub model: String,
    pub headers: Vec<(String, String)>,
    /// The bearer token. May contain `${env:NAME}`. When set and no `Authorization` header is
    /// configured, `request_headers` adds `Authorization: Bearer <key>`.
    pub api_key: Option<String>,
    pub session: Option<Session>,
    pub timeout: Duration,
    pub json: JsonMode,
    /// Values merged into every request body before this crate's own fields, which win.
    pub params: Value,
    /// Replaces the bundled prompt.
    pub prompt: Option<String>,
    pub max_nodes: usize,
    pub max_pages: usize,
}

/// The header that keeps a conversation together across calls, when the endpoint offers one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub header: String,
    pub id: String,
}

/// How the endpoint is told the reply must be JSON. A field of `None` sends no marker at all.
#[derive(Debug, Clone, PartialEq)]
pub struct JsonMode {
    pub field: Option<String>,
    pub value: Value,
    pub retry_without: bool,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("no AI settings at {}; it needs \"base_url\" and \"model\"", .path.display())]
    Missing { path: PathBuf },

    #[error("could not read {}: {detail}", .path.display())]
    Unreadable { path: PathBuf, detail: String },

    #[error("{} cannot be used: {detail}", .path.display())]
    Invalid { path: PathBuf, detail: String },

    #[error("{FILE_NAME} needs the environment variable {name}, and it is not set")]
    MissingEnv { name: String },

    #[error("could not write {}: {detail}", .path.display())]
    Write { path: PathBuf, detail: String },
}

impl Default for Config {
    fn default() -> Config {
        Config {
            base_url: String::new(),
            endpoint: DEFAULT_ENDPOINT.to_string(),
            model: String::new(),
            headers: Vec::new(),
            api_key: None,
            session: None,
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECONDS),
            json: JsonMode {
                field: Some(DEFAULT_JSON_FIELD.to_string()),
                value: serde_json::json!({"type": "json_object"}),
                retry_without: true,
            },
            params: Value::Object(Default::default()),
            prompt: None,
            max_nodes: DEFAULT_MAX_NODES,
            max_pages: DEFAULT_MAX_PAGES,
        }
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let headers: Vec<(String, String)> = self
            .headers
            .iter()
            .map(|(name, value)| {
                if name.eq_ignore_ascii_case("authorization") {
                    (name.clone(), "<redacted>".to_string())
                } else {
                    (name.clone(), value.clone())
                }
            })
            .collect();
        f.debug_struct("Config")
            .field("base_url", &self.base_url)
            .field("endpoint", &self.endpoint)
            .field("model", &self.model)
            .field("headers", &headers)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("session", &self.session)
            .field("timeout", &self.timeout)
            .field("json", &self.json)
            .field("params", &self.params)
            .field("prompt", &self.prompt)
            .field("max_nodes", &self.max_nodes)
            .field("max_pages", &self.max_pages)
            .finish()
    }
}

impl Config {
    /// The settings file that belongs to a database.
    pub fn path_beside(database: &Path) -> PathBuf {
        database.with_file_name(FILE_NAME)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Config, ConfigError> {
        let path = path.as_ref();
        build(read_raw(path)?, path, true)
    }

    /// Load with `${env:NAME}` placeholders left literal. The Settings form shows the file's own
    /// text, so a key written as a placeholder stays a placeholder.
    pub fn load_unexpanded(path: impl AsRef<Path>) -> Result<Config, ConfigError> {
        let path = path.as_ref();
        build(read_raw(path)?, path, false)
    }

    /// Expand `${env:NAME}` in the key and header values. `load` does this; a caller that builds a
    /// config by hand needs the same rule before a request.
    pub fn resolve_env(&mut self) -> Result<(), ConfigError> {
        if let Some(key) = &self.api_key {
            self.api_key = Some(
                expand_env(key, |name| std::env::var(name).ok())
                    .map_err(|name| ConfigError::MissingEnv { name })?,
            );
        }
        let mut headers = Vec::with_capacity(self.headers.len());
        for (name, value) in &self.headers {
            headers.push((
                name.clone(),
                expand_env(value, |name| std::env::var(name).ok())
                    .map_err(|name| ConfigError::MissingEnv { name })?,
            ));
        }
        self.headers = headers;
        Ok(())
    }

    /// Write the settings beside the database, readable only by its owner. The config is validated
    /// through the same path `load` uses, so a save never writes a file `load` would reject.
    pub fn save(path: impl AsRef<Path>, config: &Config) -> Result<(), ConfigError> {
        let path = path.as_ref();
        let raw = RawConfig::from_config(config);
        build(raw.clone(), path, true)?;
        let text = serde_json::to_string_pretty(&raw).map_err(|error| ConfigError::Write {
            path: path.to_path_buf(),
            detail: error.to_string(),
        })?;
        write_private(path, &text)
    }

    /// The headers to send, in configured order, plus this build's user agent, the session, and the
    /// bearer token when the file names one and no `Authorization` header is configured.
    pub fn request_headers(&self) -> Vec<(String, String)> {
        let mut headers = self.headers.clone();
        if !has_header(&headers, "user-agent") {
            headers.push((
                "User-Agent".to_string(),
                format!("lognotes/{}", env!("CARGO_PKG_VERSION")),
            ));
        }
        if let Some(session) = &self.session
            && !has_header(&headers, &session.header)
        {
            headers.push((session.header.clone(), session.id.clone()));
        }
        if let Some(api_key) = &self.api_key
            && !api_key.trim().is_empty()
            && !has_header(&headers, "authorization")
        {
            headers.push(("Authorization".to_string(), format!("Bearer {api_key}")));
        }
        headers
    }

    /// The full endpoint, joined with exactly one slash. The base URL carries its own prefix.
    pub fn url(&self) -> String {
        let base = self.base_url.trim().trim_end_matches('/');
        let endpoint = self.endpoint.trim().trim_start_matches('/');
        if endpoint.is_empty() {
            return base.to_string();
        }
        format!("{base}/{endpoint}")
    }
}

fn has_header(headers: &[(String, String)], name: &str) -> bool {
    headers
        .iter()
        .any(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
}

fn write_private(path: &Path, text: &str) -> Result<(), ConfigError> {
    let write_error = |error: std::io::Error| ConfigError::Write {
        path: path.to_path_buf(),
        detail: error.to_string(),
    };
    let name = path.file_name().ok_or_else(|| ConfigError::Write {
        path: path.to_path_buf(),
        detail: "the path has no file name".to_string(),
    })?;
    let directory = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let temp = directory.join(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));

    let written = (|| -> std::io::Result<()> {
        let mut file = create_private(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();

    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(write_error(error));
    }
    Ok(())
}

#[cfg(unix)]
fn create_private(path: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

#[cfg(not(unix))]
fn create_private(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}

fn read_raw(path: &Path) -> Result<RawConfig, ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ConfigError::Missing {
                path: path.to_path_buf(),
            });
        }
        Err(error) => {
            return Err(ConfigError::Unreadable {
                path: path.to_path_buf(),
                detail: error.to_string(),
            });
        }
    };
    serde_json::from_str(&text).map_err(|error| ConfigError::Invalid {
        path: path.to_path_buf(),
        detail: error.to_string(),
    })
}

fn build(raw: RawConfig, path: &Path, expand: bool) -> Result<Config, ConfigError> {
    let invalid = |detail: String| ConfigError::Invalid {
        path: path.to_path_buf(),
        detail,
    };

    let base_url = raw.base_url.unwrap_or_default().trim().to_string();
    if base_url.is_empty() {
        return Err(invalid("\"base_url\" is missing".to_string()));
    }
    if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
        return Err(invalid(
            "\"base_url\" must start with http:// or https://".to_string(),
        ));
    }
    let model = raw.model.unwrap_or_default().trim().to_string();
    if model.is_empty() {
        return Err(invalid("\"model\" is missing".to_string()));
    }

    let mut headers = Vec::with_capacity(raw.headers.len());
    for (name, value) in raw.headers {
        let value = if expand {
            expand_env(&value, |variable| std::env::var(variable).ok())
                .map_err(|name| ConfigError::MissingEnv { name })?
        } else {
            value
        };
        check_header(&name, &value, &invalid)?;
        headers.push((name, value));
    }

    let api_key = match raw.api_key {
        Some(key) => {
            let key = if expand {
                expand_env(&key, |variable| std::env::var(variable).ok())
                    .map_err(|name| ConfigError::MissingEnv { name })?
            } else {
                key
            };
            check_header_value("api_key", &key, &invalid)?;
            Some(key)
        }
        None => None,
    };

    let session = match raw.session {
        Some(session) => {
            check_header(&session.header, &session.id, &invalid)?;
            Some(Session {
                header: session.header,
                id: session.id,
            })
        }
        None => None,
    };

    let json = match raw.json {
        Some(raw_json) => JsonMode {
            field: match raw_json.field {
                None => Some(DEFAULT_JSON_FIELD.to_string()),
                Some(None) => None,
                Some(Some(field)) if field.trim().is_empty() => {
                    return Err(invalid("\"json.field\" cannot be empty".to_string()));
                }
                Some(Some(field)) => Some(field),
            },
            value: raw_json
                .value
                .unwrap_or_else(|| serde_json::json!({"type": "json_object"})),
            retry_without: raw_json.retry_without.unwrap_or(true),
        },
        None => JsonMode {
            field: Some(DEFAULT_JSON_FIELD.to_string()),
            value: serde_json::json!({"type": "json_object"}),
            retry_without: true,
        },
    };

    let params = match raw.params {
        None => Value::Object(Default::default()),
        Some(Value::Object(params)) => Value::Object(params),
        Some(_) => return Err(invalid("\"params\" must be an object".to_string())),
    };

    let prompt = match raw.prompt {
        Some(prompt) if prompt.trim().is_empty() => {
            return Err(invalid("\"prompt\" cannot be empty".to_string()));
        }
        prompt => prompt,
    };

    let timeout_seconds = raw.timeout.unwrap_or(DEFAULT_TIMEOUT_SECONDS);
    if timeout_seconds == 0 {
        return Err(invalid("\"timeout\" must be at least 1 second".to_string()));
    }

    let max_nodes = raw.max_nodes.unwrap_or(DEFAULT_MAX_NODES);
    if max_nodes == 0 || max_nodes > MAX_NODES {
        return Err(invalid(format!(
            "\"max_nodes\" must be between 1 and {MAX_NODES}"
        )));
    }

    Ok(Config {
        base_url,
        endpoint: raw.endpoint.unwrap_or_else(|| DEFAULT_ENDPOINT.to_string()),
        model,
        headers,
        api_key,
        session,
        timeout: Duration::from_secs(timeout_seconds),
        json,
        params,
        prompt,
        max_nodes,
        max_pages: raw.max_pages.unwrap_or(DEFAULT_MAX_PAGES),
    })
}

fn check_header(
    name: &str,
    value: &str,
    invalid: &impl Fn(String) -> ConfigError,
) -> Result<(), ConfigError> {
    if !name.bytes().all(is_header_char) || name.is_empty() {
        return Err(invalid(format!("\"{name}\" is not a header name")));
    }
    check_header_value(name, value, invalid)
}

fn check_header_value(
    name: &str,
    value: &str,
    invalid: &impl Fn(String) -> ConfigError,
) -> Result<(), ConfigError> {
    if value
        .bytes()
        .any(|byte| (byte < 0x20 && byte != b'\t') || byte == 0x7f)
    {
        return Err(invalid(format!(
            "the value of \"{name}\" has a control character"
        )));
    }
    Ok(())
}

fn is_header_char(byte: u8) -> bool {
    matches!(
        byte,
        b'!' | b'#'
            | b'$'
            | b'%'
            | b'&'
            | b'\''
            | b'*'
            | b'+'
            | b'-'
            | b'.'
            | b'^'
            | b'_'
            | b'`'
            | b'|'
            | b'~'
    ) || byte.is_ascii_alphanumeric()
}

/// Replace every `${env:NAME}` with the variable's value. A missing variable names itself so the
/// caller can point at the right line in the file.
fn expand_env(text: &str, lookup: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    const OPEN: &str = "${env:";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&rest[..start]);
        let after = &rest[start + OPEN.len()..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return Ok(out);
        };
        let name = &after[..end];
        if name.is_empty() {
            out.push_str(&rest[start..=start + OPEN.len() + end]);
            rest = &after[end + 1..];
            continue;
        }
        let Some(value) = lookup(name) else {
            return Err(name.to_string());
        };
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<RawSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timeout: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    json: Option<RawJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    params: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_nodes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_pages: Option<usize>,
}

impl RawConfig {
    fn from_config(config: &Config) -> RawConfig {
        RawConfig {
            base_url: Some(config.base_url.clone()),
            endpoint: Some(config.endpoint.clone()),
            model: Some(config.model.clone()),
            headers: config.headers.iter().cloned().collect(),
            api_key: config.api_key.clone(),
            session: config.session.as_ref().map(|session| RawSession {
                header: session.header.clone(),
                id: session.id.clone(),
            }),
            timeout: Some(config.timeout.as_secs()),
            json: Some(RawJson {
                field: Some(config.json.field.clone()),
                value: Some(config.json.value.clone()),
                retry_without: Some(config.json.retry_without),
            }),
            params: Some(config.params.clone()),
            prompt: config.prompt.clone(),
            max_nodes: Some(config.max_nodes),
            max_pages: Some(config.max_pages),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RawSession {
    header: String,
    id: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RawJson {
    #[serde(
        default,
        deserialize_with = "present_or_null",
        skip_serializing_if = "Option::is_none"
    )]
    field: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry_without: Option<bool>,
}

fn present_or_null<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config {
            base_url: "http://127.0.0.1:1234/".to_string(),
            endpoint: DEFAULT_ENDPOINT.to_string(),
            model: "test".to_string(),
            headers: Vec::new(),
            api_key: None,
            session: None,
            timeout: Duration::from_secs(45),
            json: JsonMode {
                field: Some(DEFAULT_JSON_FIELD.to_string()),
                value: serde_json::json!({"type": "json_object"}),
                retry_without: true,
            },
            params: serde_json::json!({}),
            prompt: None,
            max_nodes: DEFAULT_MAX_NODES,
            max_pages: DEFAULT_MAX_PAGES,
        }
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("lognotes-ai-{}-{name}.json", std::process::id()))
    }

    #[test]
    fn a_missing_file_names_the_path() {
        let path = temp_path("missing");
        let _ = std::fs::remove_file(&path);
        let error = Config::load(&path).expect_err("no file");
        assert!(matches!(error, ConfigError::Missing { .. }));
        assert!(error.to_string().contains(&path.display().to_string()));
    }

    #[test]
    fn an_invalid_file_names_the_field() {
        let path = temp_path("no-model");
        std::fs::write(&path, r#"{"base_url": "http://127.0.0.1:1234"}"#).unwrap();
        let error = Config::load(&path).expect_err("no model");
        assert!(error.to_string().contains("\"model\""));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn env_values_expand_through_the_lookup() {
        let value = expand_env("Bearer ${env:TOKEN}", |name| {
            (name == "TOKEN").then(|| "s3cret".to_string())
        })
        .expect("the variable exists");
        assert_eq!(value, "Bearer s3cret");
    }

    #[test]
    fn a_missing_variable_names_itself() {
        let error = expand_env("${env:NOPE}", |_| None).expect_err("nothing set");
        assert_eq!(error, "NOPE");
    }

    #[test]
    fn the_default_user_agent_is_added() {
        let headers = config().request_headers();
        assert!(headers.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("user-agent")
                && value == concat!("lognotes/", env!("CARGO_PKG_VERSION"))
        }));
    }

    #[test]
    fn a_configured_user_agent_wins() {
        let mut config = config();
        config.headers = vec![("user-agent".to_string(), "mine".to_string())];
        let headers = config.request_headers();
        let agents: Vec<&String> = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("user-agent"))
            .map(|(_, value)| value)
            .collect();
        assert_eq!(agents, vec!["mine"]);
    }

    #[test]
    fn the_session_header_is_added() {
        let mut config = config();
        config.session = Some(Session {
            header: "x-opencode-session".to_string(),
            id: "abc".to_string(),
        });
        let headers = config.request_headers();
        assert!(headers.contains(&("x-opencode-session".to_string(), "abc".to_string())));
    }

    #[test]
    fn a_configured_session_header_wins() {
        let mut config = config();
        config.headers = vec![("X-OpenCode-Session".to_string(), "mine".to_string())];
        config.session = Some(Session {
            header: "x-opencode-session".to_string(),
            id: "abc".to_string(),
        });
        let headers = config.request_headers();
        assert!(headers.contains(&("X-OpenCode-Session".to_string(), "mine".to_string())));
        assert_eq!(headers.len(), 2, "only the user agent was added");
    }

    #[test]
    fn url_joins_with_one_slash_and_keeps_the_prefix() {
        let mut config = config();
        config.base_url = "http://127.0.0.1:1234///".to_string();
        config.endpoint = "/chat/completions".to_string();
        assert_eq!(config.url(), "http://127.0.0.1:1234/chat/completions");

        config.base_url = "http://127.0.0.1:1234/v1".to_string();
        assert_eq!(config.url(), "http://127.0.0.1:1234/v1/chat/completions");
        assert!(!config.url().contains("/v1/v1"));
    }

    #[test]
    fn a_null_json_field_turns_the_marker_off() {
        let path = temp_path("no-json-field");
        std::fs::write(
            &path,
            r#"{
                "base_url": "http://127.0.0.1:1234",
                "model": "test",
                "json": {"field": null, "retry_without": false}
            }"#,
        )
        .unwrap();
        let config = Config::load(&path).expect("a config");
        assert_eq!(config.json.field, None);
        assert!(!config.json.retry_without);
        let _ = std::fs::remove_file(&path);
    }

    fn full_config() -> Config {
        Config {
            base_url: "http://127.0.0.1:1234/v1".to_string(),
            endpoint: "/chat/completions".to_string(),
            model: "test".to_string(),
            headers: vec![
                ("X-One".to_string(), "one".to_string()),
                ("X-Two".to_string(), "two".to_string()),
            ],
            api_key: Some("s3cret".to_string()),
            session: Some(Session {
                header: "x-opencode-session".to_string(),
                id: "for-the-sheet".to_string(),
            }),
            timeout: Duration::from_secs(120),
            json: JsonMode {
                field: Some("format".to_string()),
                value: serde_json::json!("json"),
                retry_without: false,
            },
            params: serde_json::json!({"temperature": 0.2, "top_p": 0.9}),
            prompt: Some("say it in trees".to_string()),
            max_nodes: 12,
            max_pages: 40,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lognotes-ai-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temp dir");
        dir
    }

    fn names_in(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .expect("the directory")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn a_saved_config_loads_back_unchanged() {
        let dir = temp_dir("round-trip");
        let path = dir.join(FILE_NAME);
        let config = full_config();

        Config::save(&path, &config).expect("a save");
        let loaded = Config::load(&path).expect("a load");

        assert_eq!(loaded, config, "every field survives the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_saved_config_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("mode");
        let path = dir.join(FILE_NAME);

        Config::save(&path, &config()).expect("a save");
        let mode = std::fs::metadata(&path)
            .expect("the file")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_api_key_becomes_a_bearer_header() {
        let mut config = config();
        config.api_key = Some("s3cret".to_string());
        let headers = config.request_headers();
        assert_eq!(
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["Bearer s3cret"]
        );
    }

    #[test]
    fn an_authorization_header_wins_over_the_api_key() {
        let mut config = config();
        config.headers = vec![("authorization".to_string(), "Bearer mine".to_string())];
        config.api_key = Some("ignored".to_string());
        let headers = config.request_headers();
        assert_eq!(
            headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["Bearer mine"]
        );
    }

    #[test]
    fn an_empty_api_key_adds_no_header() {
        let mut config = config();
        config.api_key = Some("   ".to_string());
        let headers = config.request_headers();
        assert!(
            !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        );
    }

    #[test]
    fn an_env_placeholder_in_the_api_key_expands_on_load() {
        let dir = temp_dir("env-key");
        let path = dir.join(FILE_NAME);
        let expected = std::env::var("PATH").expect("PATH is set");
        let text =
            r#"{"base_url": "http://127.0.0.1:1234", "model": "test", "api_key": "${env:PATH}"}"#;
        std::fs::write(&path, text).expect("a written file");

        let loaded = Config::load(&path).expect("a config");
        assert_eq!(loaded.api_key.as_deref(), Some(expected.as_str()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_env_in_the_api_key_names_the_variable() {
        let dir = temp_dir("env-key-missing");
        let path = dir.join(FILE_NAME);
        let name = "LOGNOTES_AI_UNSET_FOR_TEST";
        assert!(std::env::var(name).is_err(), "{name} must stay unset");
        std::fs::write(
            &path,
            format!(
                r#"{{"base_url": "http://127.0.0.1:1234", "model": "test", "api_key": "${{env:{name}}}"}}"#
            ),
        )
        .expect("a written file");

        let error = Config::load(&path).expect_err("nothing set");
        assert!(matches!(error, ConfigError::MissingEnv { name: ref missing } if *missing == name));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_keeps_the_api_key_placeholder_literal() {
        let dir = temp_dir("env-key-literal");
        let path = dir.join(FILE_NAME);
        let mut config = config();
        config.api_key = Some("${env:PATH}".to_string());

        Config::save(&path, &config).expect("a save");
        let text = std::fs::read_to_string(&path).expect("the file");
        assert!(text.contains("\"api_key\": \"${env:PATH}\""));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_without_a_base_url_or_model_writes_nothing() {
        let dir = temp_dir("invalid-save");
        let path = dir.join(FILE_NAME);
        std::fs::write(&path, "{\"kept\": true}").expect("a written file");

        let error = Config::save(&path, &Config::default()).expect_err("no base_url");
        assert!(matches!(error, ConfigError::Invalid { .. }));

        let mut no_model = Config::default();
        no_model.base_url = "http://127.0.0.1:1234".to_string();
        let error = Config::save(&path, &no_model).expect_err("no model");
        assert!(matches!(error, ConfigError::Invalid { .. }));

        assert_eq!(
            std::fs::read_to_string(&path).expect("the file"),
            "{\"kept\": true}"
        );
        assert_eq!(names_in(&dir), vec![FILE_NAME]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_save_over_an_existing_file_keeps_every_field() {
        let dir = temp_dir("preserve");
        let path = dir.join(FILE_NAME);
        std::fs::write(
            &path,
            r#"{
                "base_url": "http://127.0.0.1:1234/v1",
                "model": "test",
                "json": {"field": null, "retry_without": false},
                "params": {"temperature": 0.2},
                "prompt": "mine",
                "max_nodes": 7,
                "max_pages": 9,
                "timeout": 120
            }"#,
        )
        .expect("a written file");

        let loaded = Config::load(&path).expect("a config");
        Config::save(&path, &loaded).expect("a save");
        let reloaded = Config::load(&path).expect("a reload");

        assert_eq!(reloaded, loaded);
        assert_eq!(reloaded.max_nodes, 7);
        assert_eq!(reloaded.max_pages, 9);
        assert_eq!(reloaded.prompt.as_deref(), Some("mine"));
        assert_eq!(reloaded.json.field, None);
        assert!(!reloaded.json.retry_without);
        assert_eq!(reloaded.params["temperature"], 0.2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_successful_save_leaves_no_temp_file() {
        let dir = temp_dir("no-temp");
        let path = dir.join(FILE_NAME);

        Config::save(&path, &config()).expect("a save");
        assert_eq!(names_in(&dir), vec![FILE_NAME]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn debug_redacts_the_key_and_the_authorization_header() {
        let mut config = config();
        config.api_key = Some("s3cret".to_string());
        config.headers = vec![("Authorization".to_string(), "Bearer other".to_string())];

        let text = format!("{config:?}");
        assert!(!text.contains("s3cret"));
        assert!(!text.contains("other"));
        assert!(text.contains("<redacted>"));
    }

    #[test]
    fn load_unexpanded_keeps_a_placeholder() {
        let dir = temp_dir("unexpanded");
        let path = dir.join(FILE_NAME);
        let text = r#"{"base_url":"https://example.test/v1","model":"m","api_key":"${env:LOGNOTES_TEST_UNSET_7F3A}"}"#;
        std::fs::write(&path, text).expect("the settings");

        assert!(matches!(
            Config::load(&path),
            Err(ConfigError::MissingEnv { .. })
        ));
        let config = Config::load_unexpanded(&path).expect("the unexpanded settings");
        assert_eq!(
            config.api_key.as_deref(),
            Some("${env:LOGNOTES_TEST_UNSET_7F3A}")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
