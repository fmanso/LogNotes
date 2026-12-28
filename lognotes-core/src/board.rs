//! A board page's Excalidraw document, and the block cards it references.
//!
//! The canvas itself lives in the web view. The store keeps one JSON text value per board and never
//! understands a shape. The only thing it resolves is a block id named by a card, and that projection is
//! read from the canonical block row every time — the document stores no copy of block text.

use crate::markdown;
use crate::model::Marker;

/// The document a board starts with. Excalidraw writes the same shape when it saves an empty canvas.
pub const EMPTY_DOCUMENT: &str = r#"{"type":"excalidraw","version":2,"elements":[],"appState":{}}"#;

/// One board row: the page identity plus the canvas document.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    pub page_id: i64,
    pub document: String,
    pub background: String,
    pub created_at: String,
    pub updated_at: String,
}

/// A block as a board card shows it. The text is canonical in `block`; this is a snapshot projection
/// with the rendered HTML, built when the card asks for it.
#[derive(Debug, Clone, PartialEq)]
pub struct CardBlock {
    pub block_id: i64,
    pub content: String,
    pub marker: Option<Marker>,
    pub scheduled_date: Option<String>,
    pub page_name: String,
    /// Set when the block lives on a journal day; the card then names the day instead of a page.
    pub journal_date: Option<String>,
    pub html: String,
}

impl CardBlock {
    /// What the card shows under the text: the day, or the page name.
    pub fn source_label(&self) -> String {
        self.journal_date
            .clone()
            .unwrap_or_else(|| self.page_name.clone())
    }
}

/// Render a block's text to the HTML a card shows, with the app's colours. An image reference shows
/// its alt text in brackets: a card has no image column under it.
pub fn card_html(content: &str, ink: &markdown::Ink<'_>) -> String {
    markdown::to_html_card(content, ink)
}
