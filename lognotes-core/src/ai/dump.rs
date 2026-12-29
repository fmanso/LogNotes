//! Turning one block of text into a proposed tree: the prompt, the parse, and the accepted subset.

use serde_json::Value;
use thiserror::Error;

use super::client::{ChatRequest, FetchError, Message, Role, complete};
use super::config::Config;
use super::request::language_line;
use super::settings::Language;
use super::{MAX_RAW_BYTES, truncate_at};
use crate::is_date_name;
use crate::model::{Marker, NewBlock};

pub const MAX_SOURCE_BYTES: usize = 8 * 1024;
pub const MAX_NODES: usize = 200;
pub const MAX_DEPTH: usize = 12;

const BUNDLED_PROMPT: &str = include_str!("../../prompts/dump.md");

/// A validated tree the model proposed, with what it cost and the reply it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedDump {
    pub roots: Vec<NewBlock>,
    pub dropped: usize,
    pub truncated: bool,
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    #[error("the reply is not a JSON block tree: {0}")]
    NotJson(String),

    #[error("the reply had no usable blocks")]
    NoNodes,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SourceError {
    #[error("the block is empty; write something to sort first")]
    Empty,

    #[error("the block is {bytes} bytes; keep it under {max} or split it")]
    TooLarge { bytes: usize, max: usize },
}

/// Whether the text is worth sending at all.
pub fn check_source(source: &str) -> Result<(), SourceError> {
    if source.trim().is_empty() {
        return Err(SourceError::Empty);
    }
    if source.len() > MAX_SOURCE_BYTES {
        return Err(SourceError::TooLarge {
            bytes: source.len(),
            max: MAX_SOURCE_BYTES,
        });
    }
    Ok(())
}

/// The two messages: the instructions plus today and the known pages, then the dump verbatim.
pub fn request(config: &Config, source: &str, pages: &[String], today: &str) -> ChatRequest {
    request_with_language(config, source, pages, today, Language::Auto)
}

/// The dump request with the optional output-language instruction; `Auto` appends nothing, so the
/// default request stays byte-identical to the original sheet.
pub fn request_with_language(
    config: &Config,
    source: &str,
    pages: &[String],
    today: &str,
    language: Language,
) -> ChatRequest {
    let prompt = config.prompt.as_deref().unwrap_or(BUNDLED_PROMPT);
    let names: Vec<&str> = pages
        .iter()
        .take(config.max_pages)
        .map(String::as_str)
        .collect();
    let known = if names.is_empty() {
        "(none)".to_string()
    } else {
        names.join(", ")
    };
    let language = if language == Language::Auto {
        String::new()
    } else {
        format!("{}\n", language_line(language))
    };
    ChatRequest {
        messages: vec![
            Message {
                role: Role::System,
                content: format!(
                    "{}\n\n{language}Today is {today}.\nKnown pages: {known}.",
                    prompt.trim_end()
                ),
            },
            Message {
                role: Role::User,
                content: source.to_string(),
            },
        ],
    }
}

pub fn interpret(
    config: &Config,
    source: &str,
    pages: &[String],
    today: &str,
) -> Result<ParsedDump, FetchError> {
    interpret_with_language(config, Language::Auto, source, pages, today)
}

pub fn interpret_with_language(
    config: &Config,
    language: Language,
    source: &str,
    pages: &[String],
    today: &str,
) -> Result<ParsedDump, FetchError> {
    let reply = complete(
        config,
        &request_with_language(config, source, pages, today, language),
    )?;
    parse(&reply, config.max_nodes).map_err(|error| match error {
        ParseError::NoNodes => FetchError::NothingToKeep,
        other => FetchError::Malformed {
            detail: other.to_string(),
            raw: truncate_at(&reply, MAX_RAW_BYTES).to_string(),
        },
    })
}

pub fn parse(body: &str, max_nodes: usize) -> Result<ParsedDump, ParseError> {
    let json = json_slice(body)
        .ok_or_else(|| ParseError::NotJson("no JSON object or array".to_string()))?;
    let value: Value =
        serde_json::from_str(json).map_err(|error| ParseError::NotJson(error.to_string()))?;
    let nodes =
        nodes_of(&value).ok_or_else(|| ParseError::NotJson("no \"children\" array".to_string()))?;

    let mut walk = Walk {
        max: max_nodes,
        kept: 0,
        dropped: 0,
        truncated: false,
    };
    let mut roots = Vec::new();
    walk.nodes(nodes, 0, &mut roots);
    if roots.is_empty() {
        return Err(ParseError::NoNodes);
    }

    Ok(ParsedDump {
        roots,
        dropped: walk.dropped,
        truncated: walk.truncated,
        raw: truncate_at(body, MAX_RAW_BYTES).to_string(),
    })
}

fn json_slice(body: &str) -> Option<&str> {
    let text = strip_fence(body.trim());
    let (open, close) = if text.starts_with('[') {
        ('[', ']')
    } else {
        ('{', '}')
    };
    let start = text.find(open)?;
    let end = text.rfind(close)?;
    (start < end).then(|| &text[start..=end])
}

fn strip_fence(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("```") else {
        return text;
    };
    let rest = rest.strip_prefix("json").unwrap_or(rest);
    match rest.rfind("```") {
        Some(end) => rest[..end].trim(),
        None => rest.trim(),
    }
}

fn nodes_of(value: &Value) -> Option<&[Value]> {
    match value {
        Value::Array(nodes) => Some(nodes),
        Value::Object(object) => object
            .get("children")
            .or_else(|| object.get("nodes"))
            .and_then(Value::as_array)
            .map(Vec::as_slice),
        _ => None,
    }
}

struct Walk {
    max: usize,
    kept: usize,
    dropped: usize,
    truncated: bool,
}

impl Walk {
    fn nodes(&mut self, nodes: &[Value], depth: usize, out: &mut Vec<NewBlock>) -> bool {
        for node in nodes {
            if self.kept >= self.max {
                self.truncated = true;
                return false;
            }
            if depth > MAX_DEPTH {
                self.dropped += count_node(node);
                continue;
            }
            let Some(object) = node.as_object() else {
                self.dropped += 1;
                continue;
            };
            let text = object
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let children = object
                .get("children")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);

            if text.is_empty() {
                if children.is_empty() {
                    self.dropped += 1;
                    continue;
                }
                if !self.nodes(children, depth, out) {
                    return false;
                }
                continue;
            }

            let mut block = NewBlock {
                text: text.to_string(),
                marker: object
                    .get("marker")
                    .and_then(Value::as_str)
                    .and_then(marker_of),
                scheduled_date: object
                    .get("scheduled")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|date| is_date_name(date))
                    .map(str::to_string),
                children: Vec::new(),
            };
            self.kept += 1;
            if !self.nodes(children, depth + 1, &mut block.children) {
                out.push(block);
                return false;
            }
            out.push(block);
        }
        true
    }
}

fn marker_of(raw: &str) -> Option<Marker> {
    Marker::parse(raw.trim().to_uppercase().as_str())
}

fn count_node(node: &Value) -> usize {
    1 + node
        .get("children")
        .and_then(Value::as_array)
        .map(|children| children.iter().map(count_node).sum())
        .unwrap_or(0)
}

/// What the sheet shows: the parsed tree, flattened in the same pre-order `prune` indexes.
#[derive(Debug, Clone, PartialEq)]
pub struct DumpProposal {
    pub source: String,
    pub roots: Vec<NewBlock>,
    pub dropped: usize,
    pub truncated: bool,
    pub raw: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line<'a> {
    pub index: usize,
    pub depth: usize,
    pub node: &'a NewBlock,
}

impl DumpProposal {
    pub fn new(source: String, parsed: ParsedDump) -> Self {
        Self {
            source,
            roots: parsed.roots,
            dropped: parsed.dropped,
            truncated: parsed.truncated,
            raw: parsed.raw,
        }
    }

    pub fn lines(&self) -> Vec<Line<'_>> {
        let mut out = Vec::new();
        flatten(&self.roots, 0, &mut out);
        out
    }

    /// The tree the accepted indices describe. A node survives only when it and every ancestor were
    /// accepted, so unchecking a parent takes its subtree with it.
    pub fn prune(&self, accepted: &[usize]) -> Vec<NewBlock> {
        let mut index = 0;
        prune_nodes(&self.roots, accepted, &mut index)
    }
}

fn flatten<'a>(nodes: &'a [NewBlock], depth: usize, out: &mut Vec<Line<'a>>) {
    for node in nodes {
        let index = out.len();
        out.push(Line { index, depth, node });
        flatten(&node.children, depth + 1, out);
    }
}

fn prune_nodes(nodes: &[NewBlock], accepted: &[usize], index: &mut usize) -> Vec<NewBlock> {
    let mut out = Vec::new();
    for node in nodes {
        let own = *index;
        *index += 1;
        let children = prune_nodes(&node.children, accepted, index);
        if accepted.contains(&own) {
            out.push(NewBlock {
                children,
                ..node.clone()
            });
        }
    }
    out
}
