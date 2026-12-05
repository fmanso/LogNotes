//! The model adapter behind Dump and sort: one request shape, one reply shape, and the validation
//! between them. The transport stays private so nothing above this crate names `ureq`.

mod client;
mod config;
mod dump;

pub use client::{ChatRequest, FetchError, Message, Role, complete};
pub use config::{Config, ConfigError, JsonMode, Session};
pub use dump::{
    DumpProposal, Line, MAX_DEPTH, MAX_NODES, MAX_SOURCE_BYTES, ParseError, ParsedDump,
    SourceError, check_source, interpret, parse, request,
};

pub(crate) const MAX_RAW_BYTES: usize = 8 * 1024;

pub(crate) fn truncate_at(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
