//! The `lognotes-ai.json` file beside the database: where the model lives and how to ask it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

use super::dump::MAX_NODES;

const FILE_NAME: &str = "lognotes-ai.json";
const DEFAULT_ENDPOINT: &str = "/chat/completions";
const DEFAULT_JSON_FIELD: &str = "response_format";
const DEFAULT_TIMEOUT_SECONDS: u64 = 45;
const DEFAULT_MAX_NODES: usize = 200;
const DEFAULT_MAX_PAGES: usize = 300;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub base_url: String,
    pub endpoint: String,
    pub model: String,
    pub headers: Vec<(String, String)>,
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
}

impl Config {
    /// The settings file that belongs to a database.
    pub fn path_beside(database: &Path) -> PathBuf {
        database.with_file_name(FILE_NAME)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Config, ConfigError> {
        let path = path.as_ref();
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
        let raw: RawConfig = serde_json::from_str(&text).map_err(|error| ConfigError::Invalid {
            path: path.to_path_buf(),
            detail: error.to_string(),
        })?;
        build(raw, path)
    }

    /// The headers to send, in configured order, plus this build's user agent and the session.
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

    /// The endpoint host as shown in Settings: the authority, never the path, headers or key.
    pub fn host(&self) -> String {
        let bare = self
            .base_url
            .trim()
            .strip_prefix("https://")
            .or_else(|| self.base_url.trim().strip_prefix("http://"))
            .unwrap_or(self.base_url.trim());
        let authority = bare.split('/').next().unwrap_or(bare);
        authority
            .rsplit_once('@')
            .map(|(_, host)| host)
            .unwrap_or(authority)
            .to_string()
    }

    /// A clone for one feature: the model override replaces `model` when non-empty.
    pub fn with_model(&self, model: Option<&str>) -> Config {
        let mut next = self.clone();
        if let Some(model) = model.map(str::trim).filter(|model| !model.is_empty()) {
            next.model = model.to_string();
        }
        next
    }

    /// A clone for one feature: a non-empty session override replaces the configured session id,
    /// keeping the configured header name. With no `session` block in the file the override is
    /// inert: no header is sent and no header name is invented.
    pub fn with_feature_session(&self, session_id: Option<&str>) -> Config {
        let mut next = self.clone();
        if let Some(session_id) = session_id.map(str::trim).filter(|id| !id.is_empty())
            && let Some(session) = &mut next.session
        {
            let header = session.header.clone();
            next.headers
                .retain(|(name, _)| !name.eq_ignore_ascii_case(&header));
            session.id = session_id.to_string();
        }
        next
    }

    pub fn session_configured(&self) -> bool {
        self.session.is_some()
    }
}

fn has_header(headers: &[(String, String)], name: &str) -> bool {
    headers
        .iter()
        .any(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
}

fn build(raw: RawConfig, path: &Path) -> Result<Config, ConfigError> {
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
        let value = expand_env(&value, |variable| std::env::var(variable).ok())
            .map_err(|name| ConfigError::MissingEnv { name })?;
        check_header(&name, &value, &invalid)?;
        headers.push((name, value));
    }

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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    base_url: Option<String>,
    endpoint: Option<String>,
    model: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    session: Option<RawSession>,
    timeout: Option<u64>,
    json: Option<RawJson>,
    params: Option<Value>,
    prompt: Option<String>,
    max_nodes: Option<usize>,
    max_pages: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSession {
    header: String,
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawJson {
    #[serde(default, deserialize_with = "present_or_null")]
    field: Option<Option<String>>,
    value: Option<Value>,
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
        std::fs::write(&path, r#"{"base_url": "http://127.0.0.1:1234"}"#).expect("std::fs::write");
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
    fn a_feature_session_override_replaces_a_repeated_configured_header() {
        let mut config = config();
        config
            .headers
            .push(("X-OpenCode-Session".to_string(), "old".to_string()));
        config.session = Some(Session {
            header: "x-opencode-session".to_string(),
            id: "abc".to_string(),
        });
        let headers = config
            .with_feature_session(Some("feature-7"))
            .request_headers();
        let session_headers: Vec<&String> = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-opencode-session"))
            .map(|(_, value)| value)
            .collect();
        assert_eq!(session_headers, vec!["feature-7"]);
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
        .expect("std::fs::write");
        let config = Config::load(&path).expect("a config");
        assert_eq!(config.json.field, None);
        assert!(!config.json.retry_without);
        let _ = std::fs::remove_file(&path);
    }
}
