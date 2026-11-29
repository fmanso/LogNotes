//! One chat-completions POST, with the reply narrowed to the assistant's text.

use std::io::Read;
use std::time::Duration;

use serde_json::{Value, json};
use thiserror::Error;

use super::config::Config;
use super::{MAX_RAW_BYTES, truncate_at};

const MAX_BODY_BYTES: u64 = 1024 * 1024;
const MAX_MESSAGE_BYTES: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Error)]
pub enum FetchError {
    #[error("the model did not answer within {seconds} seconds")]
    Timeout { seconds: u64 },

    #[error("the model refused the credentials ({status}): {message}")]
    Unauthorized { status: u16, message: String },

    #[error("the model returned {status}: {message}")]
    Http { status: u16, message: String },

    #[error("could not reach the model: {0}")]
    Network(String),

    #[error("the model replied with something unreadable: {detail}")]
    Malformed { detail: String, raw: String },

    #[error("the model found nothing to keep in that block")]
    NothingToKeep,
}

impl FetchError {
    /// The sentence the sheet shows.
    pub fn note(&self) -> String {
        self.to_string()
    }

    /// The reply body when one was received, so the sheet can offer Copy. Empty otherwise.
    pub fn raw(&self) -> &str {
        match self {
            FetchError::Malformed { raw, .. } => raw,
            _ => "",
        }
    }
}

pub fn complete(config: &Config, request: &ChatRequest) -> Result<String, FetchError> {
    complete_with(&UreqTransport, config, request)
}

pub(crate) fn complete_with(
    transport: &dyn Transport,
    config: &Config,
    request: &ChatRequest,
) -> Result<String, FetchError> {
    let mut response = post(transport, config, &body(config, request, true))?;
    if matches!(response.status, 400 | 422)
        && config.json.retry_without
        && config.json.field.is_some()
    {
        response = post(transport, config, &body(config, request, false))?;
    }
    reply_text(response)
}

fn body(config: &Config, request: &ChatRequest, with_json_field: bool) -> String {
    let mut body = config.params.as_object().cloned().unwrap_or_default();
    body.insert("model".to_string(), Value::String(config.model.clone()));
    body.insert(
        "messages".to_string(),
        Value::Array(
            request
                .messages
                .iter()
                .map(|message| json!({"role": message.role.as_str(), "content": message.content}))
                .collect(),
        ),
    );
    if with_json_field && let Some(field) = &config.json.field {
        body.insert(field.clone(), config.json.value.clone());
    }
    Value::Object(body).to_string()
}

fn post(
    transport: &dyn Transport,
    config: &Config,
    body: &str,
) -> Result<HttpResponse, FetchError> {
    let mut headers = config.request_headers();
    match headers
        .iter_mut()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
    {
        Some(content_type) => content_type.1 = "application/json".to_string(),
        None => headers.push(("Content-Type".to_string(), "application/json".to_string())),
    }
    let request = HttpRequest {
        url: config.url(),
        headers,
        body: body.to_string(),
        timeout: config.timeout,
    };
    transport.post(&request).map_err(|error| match error {
        TransportError::Timeout => FetchError::Timeout {
            seconds: config.timeout.as_secs(),
        },
        TransportError::Network(detail) => FetchError::Network(detail),
    })
}

fn reply_text(response: HttpResponse) -> Result<String, FetchError> {
    if !(200..300).contains(&response.status) {
        let message = error_message(&response.body);
        if matches!(response.status, 401 | 403) {
            return Err(FetchError::Unauthorized {
                status: response.status,
                message,
            });
        }
        return Err(FetchError::Http {
            status: response.status,
            message,
        });
    }
    message_content(&response.body).ok_or_else(|| FetchError::Malformed {
        detail: "the reply carries no message content".to_string(),
        raw: truncate_at(&response.body, MAX_RAW_BYTES).to_string(),
    })
}

fn message_content(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let content = value
        .get("choices")?
        .get(0)?
        .get("message")?
        .get("content")?;
    match content {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => {
            let text: String = parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect();
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

fn error_message(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        let named = ["/error/message", "/error", "/message", "/detail"];
        for pointer in named {
            if let Some(message) = value.pointer(pointer).and_then(Value::as_str)
                && !message.trim().is_empty()
            {
                return message.trim().to_string();
            }
        }
    }
    truncate_at(body.trim(), MAX_MESSAGE_BYTES).to_string()
}

#[derive(Debug, Clone)]
pub(crate) struct HttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub(crate) struct HttpResponse {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TransportError {
    Timeout,
    Network(String),
}

pub(crate) trait Transport {
    fn post(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError>;
}

struct UreqTransport;

impl Transport for UreqTransport {
    fn post(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        let agent = ureq::AgentBuilder::new().timeout(request.timeout).build();
        let mut outgoing = agent.post(&request.url);
        for (name, value) in &request.headers {
            outgoing = outgoing.set(name, value);
        }
        match outgoing.send_string(&request.body) {
            Ok(response) => Ok(HttpResponse {
                status: response.status(),
                body: read_body(response)?,
            }),
            Err(ureq::Error::Status(status, response)) => Ok(HttpResponse {
                status,
                body: read_body(response).unwrap_or_default(),
            }),
            Err(ureq::Error::Transport(error)) => Err(classify(&error)),
        }
    }
}

fn read_body(response: ureq::Response) -> Result<String, TransportError> {
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_BODY_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| classify_io(&error))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn classify(error: &ureq::Transport) -> TransportError {
    use std::error::Error as _;
    let mut cause = error.source();
    while let Some(source) = cause {
        if let Some(io) = source.downcast_ref::<std::io::Error>() {
            return classify_io(io);
        }
        cause = source.source();
    }
    TransportError::Network(error.to_string())
}

fn classify_io(error: &std::io::Error) -> TransportError {
    match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => TransportError::Timeout,
        _ => TransportError::Network(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::ai::{JsonMode, Session};

    struct Fake {
        replies: RefCell<Vec<Result<HttpResponse, TransportError>>>,
        seen: RefCell<Vec<HttpRequest>>,
    }

    impl Fake {
        fn new(replies: Vec<Result<HttpResponse, TransportError>>) -> Fake {
            Fake {
                replies: RefCell::new(replies),
                seen: RefCell::new(Vec::new()),
            }
        }

        fn bodies(&self) -> Vec<Value> {
            self.seen
                .borrow()
                .iter()
                .map(|request| serde_json::from_str(&request.body).expect("a JSON body"))
                .collect()
        }
    }

    impl Transport for Fake {
        fn post(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
            self.seen.borrow_mut().push(request.clone());
            self.replies.borrow_mut().remove(0)
        }
    }

    fn config() -> Config {
        Config {
            base_url: "http://127.0.0.1:1234".to_string(),
            endpoint: "/chat/completions".to_string(),
            model: "test-model".to_string(),
            headers: Vec::new(),
            api_key: None,
            session: Some(Session {
                header: "x-opencode-session".to_string(),
                id: "abc".to_string(),
            }),
            timeout: Duration::from_secs(45),
            json: JsonMode {
                field: Some("response_format".to_string()),
                value: json!({"type": "json_object"}),
                retry_without: true,
            },
            params: json!({"temperature": 0.2, "model": "ignored"}),
            prompt: None,
            max_nodes: 200,
            max_pages: 300,
        }
    }

    fn chat() -> ChatRequest {
        ChatRequest {
            messages: vec![
                Message {
                    role: Role::System,
                    content: "system".to_string(),
                },
                Message {
                    role: Role::User,
                    content: "user".to_string(),
                },
            ],
        }
    }

    fn ok(content: &str) -> Result<HttpResponse, TransportError> {
        Ok(HttpResponse {
            status: 200,
            body: json!({"choices": [{"message": {"content": content}}]}).to_string(),
        })
    }

    #[test]
    fn the_body_carries_the_model_messages_and_json_mode() {
        let fake = Fake::new(vec![ok("{}")]);
        complete_with(&fake, &config(), &chat()).expect("a reply");
        let body = &fake.bodies()[0];
        assert_eq!(
            body["model"], "test-model",
            "the configured model wins over params"
        );
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "user");
        assert_eq!(body["response_format"]["type"], "json_object");
        assert_eq!(body["temperature"], 0.2);
    }

    #[test]
    fn a_401_is_unauthorized_with_the_endpoint_message() {
        let fake = Fake::new(vec![Ok(HttpResponse {
            status: 401,
            body: json!({"error": {"message": "bad key"}}).to_string(),
        })]);
        let error = complete_with(&fake, &config(), &chat()).expect_err("a refusal");
        assert!(matches!(
            error,
            FetchError::Unauthorized { status: 401, .. }
        ));
        assert!(error.note().contains("bad key"));
    }

    #[test]
    fn a_400_retries_once_without_the_json_field() {
        let fake = Fake::new(vec![
            Ok(HttpResponse {
                status: 400,
                body: json!({"message": "no response_format here"}).to_string(),
            }),
            ok("{\"children\":[]}"),
        ]);
        let text = complete_with(&fake, &config(), &chat()).expect("the retry answers");
        assert_eq!(text, "{\"children\":[]}");
        let bodies = fake.bodies();
        assert_eq!(bodies.len(), 2);
        assert!(bodies[0].get("response_format").is_some());
        assert!(bodies[1].get("response_format").is_none());
    }

    #[test]
    fn a_timeout_says_how_long_it_waited() {
        let fake = Fake::new(vec![Err(TransportError::Timeout)]);
        let error = complete_with(&fake, &config(), &chat()).expect_err("no answer");
        assert!(matches!(error, FetchError::Timeout { seconds: 45 }));
    }

    #[test]
    fn prose_is_malformed_and_keeps_the_raw_reply() {
        let fake = Fake::new(vec![Ok(HttpResponse {
            status: 200,
            body: "I cannot do that".to_string(),
        })]);
        let error = complete_with(&fake, &config(), &chat()).expect_err("no JSON");
        assert!(matches!(error, FetchError::Malformed { .. }));
        assert!(error.raw().contains("I cannot do that"));
    }

    #[test]
    fn a_content_array_is_joined() {
        let fake = Fake::new(vec![Ok(HttpResponse {
            status: 200,
            body: json!({"choices": [{"message": {"content": [
                {"type": "text", "text": "{\"children\":["},
                {"type": "text", "text": "]}"}
            ]}}]})
            .to_string(),
        })]);
        let text = complete_with(&fake, &config(), &chat()).expect("a reply");
        assert_eq!(text, "{\"children\":[]}");
    }
}
