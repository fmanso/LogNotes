//! Reading markdown out of block text.
//!
//! One scanner answers every question the app asks about a block's text: what the link table should
//! hold, what a block at rest should render, and which fences a diagram is drawn from. Keeping that in one place is what stops the link table and the styling from disagreeing
//! about what counts as a link or what sits inside code.

use crate::asset;
use crate::code;

/// What a run of block text should look like.
///
/// Flags rather than a single value, so nesting composes: italic inside bold is `BOLD | ITALIC`.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Style(u16);

impl Style {
    pub const NONE: Style = Style(0);
    /// A syntax character — `**`, a backtick, `##`, `-`, `>`, the brackets around a link. Stays visible
    /// in an editable block, dimmed, and is dropped entirely from a rendered summary.
    pub const DIM: Style = Style(1 << 0);
    pub const BOLD: Style = Style(1 << 1);
    pub const ITALIC: Style = Style(1 << 2);
    pub const STRIKE: Style = Style(1 << 3);
    /// Inline code, or a line inside a fenced block.
    pub const CODE: Style = Style(1 << 4);
    /// The content of a heading line.
    pub const HEADING: Style = Style(1 << 5);
    /// The visible part of a page link, a tag, or a markdown link's label.
    pub const LINK: Style = Style(1 << 6);
    /// The alt text of an image reference. The reference's marks are DIM like any syntax; the alt is
    /// what a summary row shows in brackets, and what a block at rest hides behind the drawn image.
    pub const IMAGE: Style = Style(1 << 7);

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, other: Style) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for Style {
    type Output = Style;

    fn bitor(self, other: Style) -> Style {
        Style(self.0 | other.0)
    }
}

/// A styled run of block text, as byte offsets into the block's content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub style: Style,
}

/// What a link points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// `[[Page Name]]` — a page in this graph.
    Page,
    /// `#tag` — a page too, written as a tag.
    Tag,
    /// `[label](url)` — somewhere outside the graph.
    Url,
}

/// One link in a block, with the byte range it occupies so a click can be resolved to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRef {
    pub target: String,
    pub kind: LinkKind,
    pub start: usize,
    pub end: usize,
}

/// A fenced block: ```lang … ```. A fence with no closing delimiter still counts — that is what a
/// fence looks like while it is being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fence {
    pub lang: String,
    pub code: String,
    /// Where the opening delimiter's line starts, so a caret anywhere from there on is "inside".
    pub open_start: usize,
    /// Where the closing delimiter's line starts, and `None` while the fence is still open.
    pub close_start: Option<usize>,
}

/// What an image reference points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageTarget {
    /// `asset:<sha256>` — bytes stored in the database, named by their hash.
    Asset(String),
    /// An `http(s)` URL. Rendered as its alt text; the app fetches nothing.
    Remote(String),
    /// A folder path as an imported folder spells it: `../assets/<file>`, `./assets/<file>`, or
    /// `assets/<file>`. No other path is an image reference; `![x](foo.png)` is plain text.
    File(String),
}

/// One image reference in a block: `![alt](target)`, with the byte range it occupies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRef {
    pub alt: String,
    pub target: ImageTarget,
    pub start: usize,
    pub end: usize,
}

impl ImageRef {
    /// The name wherever a name is needed: the alt text, or "Image" when there is none.
    pub fn name(&self) -> &str {
        if self.alt.trim().is_empty() {
            "Image"
        } else {
            &self.alt
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scan {
    /// Non-overlapping, in document order.
    pub spans: Vec<Span>,
    /// Every link and tag in the text, in order, one entry per occurrence.
    pub links: Vec<LinkRef>,
    /// Every image reference in the text, in order, one entry per occurrence.
    pub images: Vec<ImageRef>,
    pub fences: Vec<Fence>,
}

/// Alt text as it may be inserted: `[`, `]`, and newlines become spaces, so a file name can never
/// break the reference it lands in.
pub fn sanitise_alt(alt: &str) -> String {
    alt.chars()
        .map(|character| match character {
            '[' | ']' | '\n' | '\r' => ' ',
            other => other,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// The searchable projection of a block's text: the text itself, with every image reference replaced
/// by its alt text. The hash inside a reference is an address, not words, and must never be found by
/// searching; the alt text is words and must. Everything else stays exactly as typed, as it was when
/// the index read the raw content.
pub fn searchable_text(text: &str) -> String {
    let scan = scan(text);
    if scan.images.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for image in &scan.images {
        out.push_str(&text[cursor..image.start]);
        // A reference can sit flush against a word or another reference
        // ("shot![quixotic](…)"); without a separator the alt would fuse with its
        // neighbour into one unsearchable token.
        if out.chars().last().is_some_and(|c| !c.is_whitespace()) {
            out.push(' ');
        }
        out.push_str(&image.alt);
        if text[image.end..]
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace())
        {
            out.push(' ');
        }
        cursor = image.end;
    }
    out.push_str(&text[cursor..]);
    out
}

/// How deep emphasis may nest before the rest of the text is taken as plain.
const MAX_DEPTH: u8 = 4;

/// Scan one block's content.
pub fn scan(text: &str) -> Scan {
    let mut out = Scan::default();
    let mut open: Option<Fence> = None;
    let mut line_start = 0;

    for line in text.split('\n') {
        let start = line_start;
        let end = start + line.len();
        line_start = end + 1;

        if open.is_some() {
            if line.trim_start().starts_with("```") {
                out.push(start, end, Style::DIM);
                if let Some(mut done) = open.take() {
                    done.close_start = Some(start);
                    out.fences.push(done);
                }
            } else if !line.is_empty() {
                out.push(start, end, Style::CODE);
                if let Some(fence) = open.as_mut() {
                    fence.code.push_str(line);
                    fence.code.push('\n');
                }
            }
            continue;
        }

        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            out.push(start, end, Style::DIM);
            open = Some(Fence {
                lang: trimmed[3..].trim().to_string(),
                code: String::new(),
                open_start: start,
                close_start: None,
            });
            continue;
        }

        scan_line(&mut out, text, start, end);
    }

    if let Some(fence) = open {
        out.fences.push(fence);
    }

    out
}

/// The first ```mermaid fence in the text, if it has one.
pub fn mermaid_fence(text: &str) -> Option<Fence> {
    scan(text)
        .fences
        .into_iter()
        .find(|fence| fence.lang.eq_ignore_ascii_case("mermaid"))
}

/// Whether the caret at `byte_offset` sits inside a fence — on the line that opened it or in its body,
/// but not on the line that closes it. This is what decides whether Enter continues the code block or
/// starts a new block.
pub fn in_fence(text: &str, byte_offset: usize) -> bool {
    scan(text).fences.iter().any(|fence| {
        fence.open_start <= byte_offset && fence.close_start.is_none_or(|end| byte_offset < end)
    })
}

/// Where a caret that a *rendered* block reports belongs in the raw text.
///
/// A block at rest shows its text with the syntax marks removed, so the offset the view hit-tests is
/// counted in the shown text while the editor counts in the raw one. Both are UTF-16 units, as a Qt text
/// document counts them. `stored` answers whether an `asset:` hash has bytes in the store — the same
/// answer `to_html_block` was given — because only a stored reference is hidden from the shown text;
/// a remote, folder, or dangling reference shows as `[alt]` and a click inside the brackets lands in
/// the alt text.
pub fn raw_position(text: &str, rendered: usize, stored: &dyn Fn(&str) -> bool) -> usize {
    let scan = scan(text);
    let hidden = omitted_ranges(text, &scan, stored);
    let mut walker = Walker {
        text,
        cursor: 0,
        raw: 0,
        shown: 0,
        rendered,
    };

    for span in &scan.spans {
        if span.start > walker.cursor
            && let Some(found) = walker.raw_piece(walker.cursor, span.start, &hidden)
        {
            return found;
        }
        walker.advance(span.start);
        if span.style.contains(Style::IMAGE) {
            let image = image_of(&scan, span);
            if image.is_some_and(|image| is_omitted(image, stored)) {
                walker.advance(span.end);
            } else if let Some(found) = walker.bracket_piece(span) {
                return found;
            }
        } else if span.style.contains(Style::DIM) {
            walker.advance(span.end);
        } else if let Some(found) = walker.raw_piece(span.start, span.end, &hidden) {
            return found;
        }
    }

    if walker.cursor < text.len()
        && let Some(found) = walker.raw_piece(walker.cursor, text.len(), &hidden)
    {
        return found;
    }
    walker.advance(text.len());
    walker.raw
}

/// The shown-text walk behind `raw_position`: `cursor`/`raw` track the raw byte offset and its UTF-16
/// count, `shown` the UTF-16 units the rendered line has emitted so far.
struct Walker<'a> {
    text: &'a str,
    cursor: usize,
    raw: usize,
    shown: usize,
    rendered: usize,
}

impl Walker<'_> {
    fn advance(&mut self, to: usize) {
        if to > self.cursor {
            self.raw += self.text[self.cursor..to].encode_utf16().count();
            self.cursor = to;
        }
    }

    /// A piece of raw text shown as itself, minus any hidden ranges inside it. Returns the raw
    /// position when the rendered caret falls inside the piece.
    fn raw_piece(&mut self, start: usize, end: usize, hidden: &[(usize, usize)]) -> Option<usize> {
        for (from, to) in visible_subranges(start, end, hidden) {
            self.advance(from);
            let piece = &self.text[from..to];
            let length = piece.encode_utf16().count();
            if self.shown + length > self.rendered {
                return Some(self.raw + prefix_utf16(piece, self.rendered - self.shown));
            }
            self.shown += length;
            self.advance(to);
        }
        None
    }

    /// An image shown as `[alt]` (or `[Image]`): the opening bracket lands on the `!`, a click in the
    /// alt lands in the alt, and the closing bracket lands just past it.
    fn bracket_piece(&mut self, span: &Span) -> Option<usize> {
        self.advance(span.start);
        let alt = &self.text[span.start..span.end];
        let name = if alt.trim().is_empty() { "Image" } else { alt };
        let length = 2 + name.encode_utf16().count();
        if self.shown + length > self.rendered {
            let offset = self.rendered - self.shown;
            return Some(match offset {
                // `![` is two ASCII units before the alt.
                0 => self.raw - 2,
                _ if offset <= name.encode_utf16().count() => {
                    self.raw + prefix_utf16(alt, offset - 1)
                }
                _ => self.raw + alt.encode_utf16().count(),
            });
        }
        self.shown += length;
        self.advance(span.end);
        None
    }
}

/// The image an alt span belongs to: the alt starts two bytes (`![`) after the reference does.
fn image_of<'a>(scan: &'a Scan, span: &Span) -> Option<&'a ImageRef> {
    scan.images
        .iter()
        .find(|image| image.start + 2 == span.start)
}

/// Whether a block at rest hides this reference: only a stored asset, whose drawn image below the
/// line represents it. Remote, folder, and dangling references stay visible as `[alt]`.
fn is_omitted(image: &ImageRef, stored: &dyn Fn(&str) -> bool) -> bool {
    matches!(&image.target, ImageTarget::Asset(hash) if stored(hash))
}

/// The raw ranges a block at rest does not show for its omitted references: the references
/// themselves, plus enough of the spaces around them that the shown line keeps exactly one space at
/// the join — HTML would collapse a double space anyway, and then the shown text the view counts
/// would disagree with this mapping by one. A reference at a line's edge takes its edge spaces with
/// it, so an image-only block shows an empty line. Consecutive omitted references with only spaces
/// between them join as one.
fn omitted_ranges(text: &str, scan: &Scan, stored: &dyn Fn(&str) -> bool) -> Vec<(usize, usize)> {
    let mut groups: Vec<(usize, usize)> = Vec::new();
    for image in scan.images.iter().filter(|image| is_omitted(image, stored)) {
        match groups.last_mut() {
            Some((_, end)) if text[*end..image.start].chars().all(|c| c == ' ') => {
                *end = image.end;
            }
            _ => groups.push((image.start, image.end)),
        }
    }

    let mut hidden = Vec::new();
    for (start, end) in groups {
        let before = text[..start].len() - text[..start].trim_end_matches(' ').len();
        let after = text[end..].len() - text[end..].trim_start_matches(' ').len();
        let line_start = text[..start - before]
            .chars()
            .next_back()
            .is_none_or(|c| c == '\n');
        let line_end = text[end + after..].chars().next().is_none_or(|c| c == '\n');
        match (before > 0, after > 0) {
            // Spaces both sides: keep the one just before the reference, hide the rest.
            (true, true) => {
                if before > 1 {
                    hidden.push((start - before, start - 1));
                }
                hidden.push((start, end + after));
            }
            (true, false) if line_end => hidden.push((start - before, end)),
            (true, false) => {
                if before > 1 {
                    hidden.push((start - before, start - 1));
                }
                hidden.push((start, end));
            }
            (false, true) if line_start => hidden.push((start, end + after)),
            (false, true) => {
                hidden.push((start, end));
                if after > 1 {
                    hidden.push((end + 1, end + after));
                }
            }
            (false, false) => hidden.push((start, end)),
        }
    }
    hidden
}

/// The parts of `[start, end)` outside every hidden range, in order.
fn visible_subranges(start: usize, end: usize, hidden: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut cursor = start;
    for &(from, to) in hidden {
        if to <= cursor {
            continue;
        }
        if from >= end {
            break;
        }
        if from > cursor {
            out.push((cursor, from.min(end)));
        }
        cursor = cursor.max(to);
        if cursor >= end {
            return out;
        }
    }
    if cursor < end {
        out.push((cursor, end));
    }
    out
}

/// How many UTF-16 units the first `units` of `text` take, stopping at a character boundary.
fn prefix_utf16(text: &str, units: usize) -> usize {
    let mut taken = 0;
    for character in text.chars() {
        if taken + character.len_utf16() > units {
            break;
        }
        taken += character.len_utf16();
    }
    taken
}

/// The link or tag covering `byte_offset`, if a click there should navigate.
pub fn link_at(text: &str, byte_offset: usize) -> Option<LinkRef> {
    scan(text)
        .links
        .into_iter()
        .find(|link| link.start <= byte_offset && byte_offset < link.end)
}

/// An unclosed `[[…` under the caret, for link completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenLink {
    pub start: usize,
    pub end: usize,
    pub query: String,
}

/// Which completion token sits under the caret: a `[[` link or a `#tag`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionKind {
    Link,
    Tag,
}

impl CompletionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CompletionKind::Link => "link",
            CompletionKind::Tag => "tag",
        }
    }
}

/// An unclosed completion token under the caret, with the kind named so the caller never has to
/// infer the mode from the typed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCompletion {
    pub kind: CompletionKind,
    pub start: usize,
    pub end: usize,
    pub query: String,
}

/// The unclosed `[[` the caret sits after, outside code, or `None`.
///
/// The start and end are byte offsets. The bridge turns them into UTF-16 positions for QML.
pub fn open_link(text: &str, byte_offset: usize) -> Option<OpenLink> {
    let open = open_completion(text, byte_offset)?;
    if open.kind != CompletionKind::Link {
        return None;
    }
    Some(OpenLink {
        start: open.start,
        end: open.end,
        query: open.query,
    })
}

/// The unclosed `[[` or `#tag` the caret sits after, outside code, or `None`.
///
/// A `[[` wins when both could apply, so a `#` typed inside a link query stays part of that query.
/// The tag token follows the scanner's own rules — one token, no whitespace, stopping at the same
/// punctuation `tag_end` stops at — so a `#tag` the completion offers is one the scanner would
/// record. The start and end are byte offsets; the bridge turns them into UTF-16 positions.
pub fn open_completion(text: &str, byte_offset: usize) -> Option<OpenCompletion> {
    let offset = byte_offset.min(text.len());
    if !text.is_char_boundary(offset) || in_fence(text, offset) {
        return None;
    }
    let scan = scan(text);
    let in_code = |at: usize| {
        scan.spans
            .iter()
            .any(|span| span.style.contains(Style::CODE) && span.start <= at && at < span.end)
    };
    if in_code(offset) {
        return None;
    }

    if let Some(start) = text[..offset].rfind("[[")
        && !in_code(start)
    {
        let query = &text[start + 2..offset];
        if !query.contains("]]") && !query.contains('\n') && !query.contains('\r') {
            return Some(OpenCompletion {
                kind: CompletionKind::Link,
                start,
                end: offset,
                query: query.to_string(),
            });
        }
    }

    let start = text[..offset].rfind('#')?;
    if in_code(start) {
        return None;
    }
    let query = &text[start + 1..offset];
    if query
        .chars()
        .any(|character| character.is_whitespace() || is_tag_break(character))
    {
        return None;
    }
    // `tag_end` trims trailing punctuation off a tag, so a caret past it is past the token.
    if query.ends_with(['.', ',', ';', ':']) {
        return None;
    }
    Some(OpenCompletion {
        kind: CompletionKind::Tag,
        start,
        end: offset,
        query: query.to_string(),
    })
}

/// Render a block as one line of escaped HTML for a read-only row: syntax marks are dropped, the rest
/// is styled, and links carry their target as an href.
///
/// Every character of the note is escaped, so a block that contains markup shows that markup instead of
/// becoming it.
pub fn to_html(text: &str, colours: &Ink) -> String {
    render_with(text, false, Some(colours), None, ImageMode::Bracket)
}

/// How a rendering treats an image reference: a block at rest omits a stored one (the drawn image
/// below the line represents it) and brackets the rest, while a one-line summary or a board card
/// brackets every reference's alt text.
#[derive(Clone, Copy)]
enum ImageMode<'a> {
    Bracket,
    OmitStored(&'a dyn Fn(&str) -> bool),
}

/// The colours the rendered HTML uses: a fence's tokens, and links. Passed in rather than owned here —
/// this module knows what a token *is*, the view knows what colour it should be, and Qt's rich text takes
/// colours inline only.
#[derive(Clone, Copy, Debug)]
pub struct Ink<'a> {
    /// Explicit, because Qt's own link colour is a stock blue that matches no theme.
    pub link: &'a str,
    pub keyword: &'a str,
    pub string: &'a str,
    pub comment: &'a str,
    pub number: &'a str,
    pub highlight: &'a str,
}

/// The same rendering for a block that is not being edited: line breaks are kept, so a fence stays a
/// block of code instead of collapsing into one line, and a fence whose language is known is coloured.
///
/// Only a reference whose bytes are stored is omitted from the line — the drawn image below it
/// represents it, and the spaces at the join collapse to one. A remote, folder, or dangling reference
/// has no picture below, so it shows as `[alt]` (`[Image]` when the alt is empty) rather than
/// vanishing from the sentence. `stored` answers whether an `asset:` hash is in the store; the
/// bridge builds it from the block's `block_images`.
pub fn to_html_block(text: &str, colours: &Ink, stored: &dyn Fn(&str) -> bool) -> String {
    render_with(
        text,
        true,
        Some(colours),
        None,
        ImageMode::OmitStored(stored),
    )
}

/// The block rendering for a board card: line breaks kept, but an image reference shows its alt text
/// in brackets — a card has no image column under it to draw the picture in.
pub fn to_html_card(text: &str, colours: &Ink) -> String {
    render_with(text, true, Some(colours), None, ImageMode::Bracket)
}

/// The same rendering with one range picked out behind it — what a search result shows so you can see
/// why it matched. The range is marked where the text is escaped, not by cutting the string first: a
/// match inside a `[[link]]` must not split it into two unclosed halves.
pub fn to_html_marked(text: &str, mark: (usize, usize), colours: &Ink) -> String {
    render_with(text, false, Some(colours), Some(mark), ImageMode::Bracket)
}

fn render_with(
    text: &str,
    keep_lines: bool,
    colours: Option<&Ink>,
    mark: Option<(usize, usize)>,
    images: ImageMode,
) -> String {
    let scan = scan(text);
    let hidden = match images {
        ImageMode::Bracket => Vec::new(),
        ImageMode::OmitStored(stored) => omitted_ranges(text, &scan, stored),
    };
    let mut html = String::new();
    let mut cursor = 0;

    for span in &scan.spans {
        if span.start > cursor {
            emit_text(
                &mut html, text, cursor, span.start, keep_lines, mark, colours, &hidden,
            );
        }
        if span.style.contains(Style::IMAGE) {
            let omitted = match images {
                ImageMode::Bracket => false,
                ImageMode::OmitStored(stored) => {
                    image_of(&scan, span).is_some_and(|image| is_omitted(image, stored))
                }
            };
            if !omitted {
                // The alt text in brackets, or "Image" when there is none: the line must say a
                // picture sits there, in words. The mark applies inside the alt, so a search for a
                // word from it highlights where it matched.
                let alt = &text[span.start..span.end];
                html.push('[');
                if alt.trim().is_empty() {
                    escape_into(&mut html, "Image", keep_lines);
                } else {
                    escape_into_marked(&mut html, alt, keep_lines, span.start, mark, colours);
                }
                html.push(']');
            }
        } else if !span.style.contains(Style::DIM) {
            let href = scan
                .links
                .iter()
                .find(|link| link.start <= span.start && span.end <= link.end);
            open_tags(&mut html, span.style, href, colours);
            let language = fence_language(&scan, span, colours);
            match (language, colours) {
                (Some(language), Some(colours)) => {
                    write_code(&mut html, &text[span.start..span.end], language, colours)
                }
                _ => emit_text(
                    &mut html, text, span.start, span.end, keep_lines, mark, colours, &hidden,
                ),
            }
            close_tags(&mut html, span.style);
        }
        cursor = cursor.max(span.end);
    }

    if cursor < text.len() {
        emit_text(
            &mut html,
            text,
            cursor,
            text.len(),
            keep_lines,
            mark,
            colours,
            &hidden,
        );
    }

    if keep_lines {
        // A fence's own ``` lines are dim, so dropping them leaves the break that ended them behind:
        // trim those at the edges, but keep blank lines inside the block.
        while let Some(rest) = html.strip_prefix("<br>") {
            html = rest.to_string();
        }
        while let Some(rest) = html.strip_suffix("<br>") {
            html = rest.to_string();
        }
    }

    html
}

/// Emit `text[start..end]` escaped, skipping the hidden ranges an omitted reference left behind.
#[expect(
    clippy::too_many_arguments,
    reason = "one rendering piece, threaded through"
)]
fn emit_text(
    html: &mut String,
    text: &str,
    start: usize,
    end: usize,
    keep_lines: bool,
    mark: Option<(usize, usize)>,
    colours: Option<&Ink>,
    hidden: &[(usize, usize)],
) {
    for (from, to) in visible_subranges(start, end, hidden) {
        escape_into_marked(html, &text[from..to], keep_lines, from, mark, colours);
    }
}

/// The language a code span belongs to, when it sits inside a fence whose language is known.
fn fence_language(scan: &Scan, span: &Span, colours: Option<&Ink>) -> Option<code::Language> {
    if colours.is_none() || !span.style.contains(Style::CODE) {
        return None;
    }
    scan.fences
        .iter()
        .find(|fence| {
            fence.open_start <= span.start && fence.close_start.is_none_or(|end| span.start < end)
        })
        .and_then(|fence| code::language_of(&fence.lang))
}

/// One fence line, its tokens coloured and the rest left as it came.
fn write_code(html: &mut String, code: &str, language: code::Language, colours: &Ink) {
    let mut cursor = 0;
    for token in code::tokens(code, language) {
        if token.start > cursor {
            escape_into(html, &code[cursor..token.start], true);
        }
        let colour = match token.kind {
            code::TokenKind::Keyword => colours.keyword,
            code::TokenKind::String => colours.string,
            code::TokenKind::Comment => colours.comment,
            code::TokenKind::Number => colours.number,
        };
        html.push_str("<span style=\"color:");
        html.push_str(colour);
        html.push_str("\">");
        escape_into(html, &code[token.start..token.end], true);
        html.push_str("</span>");
        cursor = token.end;
    }
    if cursor < code.len() {
        escape_into(html, &code[cursor..], true);
    }
}

fn open_tags(html: &mut String, style: Style, href: Option<&LinkRef>, colours: Option<&Ink>) {
    if style.contains(Style::LINK) {
        // The href first, then the colour: Qt would draw an anchor in the palette's stock link blue,
        // which matches neither theme.
        html.push_str("<a href=\"");
        match href {
            // A page link and a tag both name a page, so one scheme covers them.
            Some(link) if link.kind != LinkKind::Url => {
                html.push_str("page:");
                escape_into(html, &link.target, false);
            }
            Some(link) => escape_into(html, &link.target, false),
            None => {}
        }
        html.push('"');
        if let Some(colours) = colours {
            html.push_str(" style=\"color:");
            html.push_str(colours.link);
            html.push('"');
        }
        html.push('>');
    }
    if style.contains(Style::BOLD) || style.contains(Style::HEADING) {
        html.push_str("<b>");
    }
    if style.contains(Style::ITALIC) {
        html.push_str("<i>");
    }
    if style.contains(Style::STRIKE) {
        html.push_str("<s>");
    }
    if style.contains(Style::CODE) {
        html.push_str("<code>");
    }
}

fn close_tags(html: &mut String, style: Style) {
    if style.contains(Style::CODE) {
        html.push_str("</code>");
    }
    if style.contains(Style::STRIKE) {
        html.push_str("</s>");
    }
    if style.contains(Style::ITALIC) {
        html.push_str("</i>");
    }
    if style.contains(Style::BOLD) || style.contains(Style::HEADING) {
        html.push_str("</b>");
    }
    if style.contains(Style::LINK) {
        html.push_str("</a>");
    }
}

/// A newline becomes a space in a summary row, and a line break in a block at rest.
/// `escape_into`, with `mark` — a range in the *whole* text — picked out behind itself where it falls
/// inside `text`, which starts at `offset`.
fn escape_into_marked(
    html: &mut String,
    text: &str,
    keep_lines: bool,
    offset: usize,
    mark: Option<(usize, usize)>,
    colours: Option<&Ink>,
) {
    let Some((start, end)) = mark else {
        return escape_into(html, text, keep_lines);
    };
    let from = start.max(offset);
    let to = end.min(offset + text.len());
    if from >= to {
        return escape_into(html, text, keep_lines);
    }

    let highlight = colours.map(|c| c.highlight).unwrap_or("#f3e6c8");
    escape_into(html, &text[..from - offset], keep_lines);
    html.push_str("<span style=\"background-color:");
    html.push_str(highlight);
    html.push_str("\">");
    escape_into(html, &text[from - offset..to - offset], keep_lines);
    html.push_str("</span>");
    escape_into(html, &text[to - offset..], keep_lines);
}

fn escape_into(html: &mut String, text: &str, keep_lines: bool) {
    for character in text.chars() {
        match character {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            '\'' => html.push_str("&#39;"),
            '\n' if keep_lines => html.push_str("<br>"),
            '\n' => html.push(' '),
            other => html.push(other),
        }
    }
}

impl Scan {
    fn push(&mut self, start: usize, end: usize, style: Style) {
        // An empty alt still gets its span: a summary row must bracket "Image" where it sits.
        if start > end || (start == end && !style.contains(Style::IMAGE)) || style.is_empty() {
            return;
        }
        if let Some(last) = self.spans.last_mut()
            && last.end == start
            && last.style == style
        {
            last.end = end;
            return;
        }
        self.spans.push(Span { start, end, style });
    }
}

fn scan_line(out: &mut Scan, text: &str, start: usize, end: usize) {
    let line = &text[start..end];
    let (marker, base) = line_prefix(line);
    if marker > 0 {
        out.push(start, start + marker, Style::DIM);
    }
    scan_inline(out, text, start + marker, end, base, 0);
}

/// The line-start syntax a block may open with, and the style its content inherits. The marker length
/// includes the space that ends it, so dropping the marker from a summary drops the gap too.
fn line_prefix(line: &str) -> (usize, Style) {
    let bytes = line.as_bytes();

    let mut hashes = 0;
    while hashes < bytes.len() && hashes < 6 && bytes[hashes] == b'#' {
        hashes += 1;
    }
    if hashes > 0 && (hashes == bytes.len() || bytes[hashes] == b' ') {
        let marker = if hashes < bytes.len() {
            hashes + 1
        } else {
            hashes
        };
        return (marker, Style::HEADING);
    }

    if bytes.first() == Some(&b'>') && (bytes.len() == 1 || bytes[1] == b' ') {
        return (if bytes.len() == 1 { 1 } else { 2 }, Style::ITALIC);
    }

    if let Some(first) = bytes.first()
        && matches!(first, b'-' | b'*' | b'+')
        && bytes.get(1) == Some(&b' ')
    {
        return (2, Style::NONE);
    }

    let mut digits = 0;
    while digits < bytes.len() && digits < 9 && bytes[digits].is_ascii_digit() {
        digits += 1;
    }
    if digits > 0
        && matches!(bytes.get(digits), Some(b'.') | Some(b')'))
        && bytes.get(digits + 1) == Some(&b' ')
    {
        return (digits + 2, Style::NONE);
    }

    (0, Style::NONE)
}

fn scan_inline(out: &mut Scan, text: &str, from: usize, to: usize, base: Style, depth: u8) {
    let mut i = from;
    let mut plain = from;

    while i < to {
        let rest = &text[i..to];
        let Some(character) = rest.chars().next() else {
            break;
        };
        let mut handled = false;

        if character == '`' {
            if let Some(close) = find(text, i + 1, to, "`") {
                push_plain(out, plain, i, base);
                out.push(i, i + 1, Style::DIM);
                out.push(i + 1, close, base | Style::CODE);
                out.push(close, close + 1, Style::DIM);
                i = close + 1;
                plain = i;
                handled = true;
            }
        } else if character == '!' && rest.starts_with("![") {
            if let Some((alt_end, image_end)) = markdown_link(text, i + 1, to) {
                let alt = &text[i + 2..alt_end];
                let target = text[alt_end + 2..image_end - 1].trim();
                match image_target(target) {
                    Some(target) => {
                        push_plain(out, plain, i, base);
                        out.push(i, i + 2, Style::DIM);
                        out.push(i + 2, alt_end, base | Style::IMAGE);
                        out.push(alt_end, image_end, Style::DIM);
                        out.images.push(ImageRef {
                            alt: alt.to_string(),
                            target,
                            start: i,
                            end: image_end,
                        });
                        i = image_end;
                        plain = i;
                    }
                    None => {
                        // Not an image this app reads — a malformed `asset:` hash, a target with
                        // spaces, a path outside `assets/`. The whole construction is plain text:
                        // consume it without scanning inside, so it never becomes a link the view
                        // would offer to open. Leaving `plain` where it is keeps it in the plain run.
                        i = image_end;
                    }
                }
                handled = true;
            }
        } else if character == '[' {
            if rest.starts_with("[[") {
                if let Some(close) = find(text, i + 2, to, "]]") {
                    push_plain(out, plain, i, base);
                    out.push(i, i + 2, Style::DIM);
                    out.push(i + 2, close, base | Style::LINK);
                    out.push(close, close + 2, Style::DIM);
                    let target = text[i + 2..close].trim();
                    if !target.is_empty() {
                        out.links.push(LinkRef {
                            target: target.to_string(),
                            kind: LinkKind::Page,
                            start: i,
                            end: close + 2,
                        });
                    }
                    i = close + 2;
                    plain = i;
                    handled = true;
                }
            } else if let Some((label_end, link_end)) = markdown_link(text, i, to) {
                push_plain(out, plain, i, base);
                out.push(i, i + 1, Style::DIM);
                out.push(i + 1, label_end, base | Style::LINK);
                out.push(label_end, link_end, Style::DIM);
                let target = text[label_end + 2..link_end - 1].trim();
                if !target.is_empty() {
                    out.links.push(LinkRef {
                        target: target.to_string(),
                        kind: LinkKind::Url,
                        start: i,
                        end: link_end,
                    });
                }
                i = link_end;
                plain = i;
                handled = true;
            }
        } else if depth < MAX_DEPTH {
            // Each of these flushes the plain run first, then hands back the position after the
            // closing marker so the loop can carry on past it.
            let emphasis = if rest.starts_with("~~") {
                Some(("~~", Style::STRIKE))
            } else if rest.starts_with("**") {
                Some(("**", Style::BOLD))
            } else if (character == '*' || character == '_')
                && emphasis_starts(text, i, marker_of(character))
            {
                Some((marker_of(character), Style::ITALIC))
            } else {
                None
            };

            if let Some((marker, style)) = emphasis {
                push_plain(out, plain, i, base);
                if let Some(end) = emphasis_end(out, text, i, to, marker, style, base, depth) {
                    i = end;
                    plain = i;
                    handled = true;
                }
            }
        }

        if !handled && character == '#' {
            if let Some(token_end) = tag_end(text, i + 1, to) {
                push_plain(out, plain, i, base);
                out.push(i, token_end, base | Style::LINK);
                out.links.push(LinkRef {
                    target: text[i + 1..token_end].to_string(),
                    kind: LinkKind::Tag,
                    start: i,
                    end: token_end,
                });
                // Anything the tag stopped at — a comma, a bracket — stays as plain text.
                i = token_end;
                plain = i;
                handled = true;
            }
        }

        if !handled {
            i += character.len_utf8();
        }
    }

    push_plain(out, plain, to, base);
}

/// Style the run between a pair of markers, recursing so `**bold *and italic***` composes. Returns the
/// position just past the closing marker, or `None` when the pair is not closed.
fn emphasis_end(
    out: &mut Scan,
    text: &str,
    i: usize,
    to: usize,
    marker: &str,
    style: Style,
    base: Style,
    depth: u8,
) -> Option<usize> {
    let close = find(text, i + marker.len(), to, marker)?;
    if close == i + marker.len() {
        return None;
    }
    out.push(i, i + marker.len(), Style::DIM);
    scan_inline(out, text, i + marker.len(), close, base | style, depth + 1);
    out.push(close, close + marker.len(), Style::DIM);
    Some(close + marker.len())
}

fn marker_of(character: char) -> &'static str {
    if character == '*' { "*" } else { "_" }
}

/// A `*` or `_` opens emphasis only when it is followed by something that is not a space, and `_` only
/// when it does not sit inside a word — otherwise `snake_case_names` would italicise.
fn emphasis_starts(text: &str, i: usize, marker: &str) -> bool {
    let after = text[i + marker.len()..].chars().next();
    let before = text[..i].chars().next_back();
    let after_ok = after.map(|c| !c.is_whitespace()).unwrap_or(false);
    let before_ok = marker == "*" || before.map(|c| !c.is_alphanumeric()).unwrap_or(true);
    after_ok && before_ok
}

/// A tag: `#` and one token with no whitespace, stopping at punctuation. Mirrors what the link table
/// accepts, so a tag is never styled without being recorded.
fn tag_end(text: &str, from: usize, to: usize) -> Option<usize> {
    let mut end = from;
    while end < to {
        let Some(character) = text[end..to].chars().next() else {
            break;
        };
        if character.is_whitespace() || is_tag_break(character) {
            break;
        }
        end += character.len_utf8();
    }
    let raw = &text[from..end];
    let trimmed = raw.trim_end_matches(['.', ',', ';', ':']);
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    Some(from + trimmed.len())
}

fn is_tag_break(character: char) -> bool {
    matches!(character, '#' | '[' | ']' | '(' | ')' | '`')
}

/// `[label](url)` — returns the byte index of `]` and the index just past `)`.
fn markdown_link(text: &str, i: usize, to: usize) -> Option<(usize, usize)> {
    let label_end = find(text, i + 1, to, "]")?;
    if text.as_bytes().get(label_end + 1) != Some(&b'(') {
        return None;
    }
    let close = find(text, label_end + 2, to, ")")?;
    Some((label_end, close + 1))
}

/// What an image reference's target names, or `None` when it is not a reference this app reads: an
/// `asset:` target must carry a whole hash, a target with whitespace is not a target at all, and a
/// folder path must be one of the `assets/` spellings import resolves — any other path
/// (`foo.png`, `./images/a.png`) is plain text, not an image and not a link.
fn image_target(target: &str) -> Option<ImageTarget> {
    if target.is_empty() || target.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(hash) = target.strip_prefix("asset:") {
        return asset::is_hash(hash).then(|| ImageTarget::Asset(hash.to_string()));
    }
    if target.starts_with("http://") || target.starts_with("https://") {
        return Some(ImageTarget::Remote(target.to_string()));
    }
    for prefix in ["../assets/", "./assets/", "assets/"] {
        if let Some(file) = target.strip_prefix(prefix) {
            return (!file.is_empty()).then(|| ImageTarget::File(target.to_string()));
        }
    }
    None
}

fn push_plain(out: &mut Scan, start: usize, end: usize, style: Style) {
    if style.is_empty() || start >= end {
        return;
    }
    out.push(start, end, style);
}

fn find(text: &str, from: usize, to: usize, needle: &str) -> Option<usize> {
    if from >= to {
        return None;
    }
    text[from..to].find(needle).map(|at| from + at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Ink = Ink {
        link: "#l",
        keyword: "#k",
        string: "#s",
        comment: "#c",
        number: "#n",
        highlight: "#f3e6c8",
    };

    fn styles(text: &str) -> Vec<(String, Style)> {
        scan(text)
            .spans
            .into_iter()
            .map(|span| (text[span.start..span.end].to_string(), span.style))
            .collect()
    }

    fn targets(text: &str) -> Vec<String> {
        scan(text)
            .links
            .into_iter()
            .map(|link| link.target)
            .collect()
    }

    #[test]
    fn bold_keeps_its_marks_and_styles_the_words() {
        let found = styles("call the **plumber** now");

        assert_eq!(
            found,
            [
                ("**".to_string(), Style::DIM),
                ("plumber".to_string(), Style::BOLD),
                ("**".to_string(), Style::DIM),
            ]
        );
    }

    #[test]
    fn italic_strike_and_code_each_mark_their_own_content() {
        assert_eq!(
            styles("*soon*"),
            [
                ("*".to_string(), Style::DIM),
                ("soon".to_string(), Style::ITALIC),
                ("*".to_string(), Style::DIM),
            ]
        );
        assert_eq!(
            styles("~~gone~~"),
            [
                ("~~".to_string(), Style::DIM),
                ("gone".to_string(), Style::STRIKE),
                ("~~".to_string(), Style::DIM),
            ]
        );
        assert_eq!(
            styles("`noon`"),
            [
                ("`".to_string(), Style::DIM),
                ("noon".to_string(), Style::CODE),
                ("`".to_string(), Style::DIM),
            ]
        );
    }

    #[test]
    fn emphasis_nests() {
        let found = styles("**bold *and italic* here**");

        assert!(found.contains(&("and italic".to_string(), Style::BOLD | Style::ITALIC)));
        assert!(found.contains(&("bold ".to_string(), Style::BOLD)));
        assert!(found.contains(&(" here".to_string(), Style::BOLD)));
    }

    #[test]
    fn an_unclosed_marker_is_just_text() {
        assert!(styles("2 * 3 and **half").is_empty());
        assert!(styles("a `b").is_empty());
    }

    #[test]
    fn underscores_inside_words_are_not_emphasis() {
        assert!(styles("snake_case_name").is_empty());
        assert_eq!(
            styles("_slanted_").first().map(|(_, style)| *style),
            Some(Style::DIM)
        );
    }

    #[test]
    fn links_and_tags_are_found_with_their_ranges() {
        let scan = scan("see [[My Project]] and #idea");

        assert_eq!(
            scan.links
                .iter()
                .map(|link| (link.target.as_str(), link.kind))
                .collect::<Vec<_>>(),
            [("My Project", LinkKind::Page), ("idea", LinkKind::Tag)]
        );
        let page = &scan.links[0];
        assert_eq!(
            &"see [[My Project]] and #idea"[page.start..page.end],
            "[[My Project]]"
        );
    }

    #[test]
    fn a_tag_stops_at_punctuation_and_leaves_it_plain() {
        let scan = scan("#idea, then");

        assert_eq!(targets("#idea, then"), ["idea"]);
        assert_eq!(scan.links[0].end, "#idea".len());
    }

    #[test]
    fn a_markdown_link_is_styled_and_points_outward() {
        let scan = scan("read [the docs](https://example.com/x) first");

        assert_eq!(scan.links[0].kind, LinkKind::Url);
        assert_eq!(scan.links[0].target, "https://example.com/x");
        assert!(
            styles("read [the docs](https://example.com/x) first")
                .contains(&("the docs".to_string(), Style::LINK))
        );
    }

    #[test]
    fn a_code_span_hides_its_links() {
        assert!(targets("a `[[Not A Link]]` b").is_empty());
        assert_eq!(targets("`x` [[Real]]"), ["Real"]);
    }

    #[test]
    fn a_fence_collects_its_lines_and_hides_their_links() {
        let scan = scan("```mermaid\ngraph TD\n  A --> [[B]]\n```");

        assert_eq!(scan.fences.len(), 1);
        assert_eq!(scan.fences[0].lang, "mermaid");
        assert_eq!(scan.fences[0].code, "graph TD\n  A --> [[B]]\n");
        assert!(scan.links.is_empty(), "a fence's contents are code");
        assert!(
            styles("```mermaid\ngraph TD\n```")
                .iter()
                .any(|(text, style)| { text == "graph TD" && *style == Style::CODE })
        );
    }

    #[test]
    fn a_fence_that_is_still_being_typed_still_counts() {
        let scan = scan("```mermaid\ngraph TD\n  A --> B");

        assert_eq!(scan.fences.len(), 1);
        assert_eq!(scan.fences[0].code, "graph TD\n  A --> B\n");
    }

    #[test]
    fn mermaid_fences_are_found_by_language() {
        assert!(mermaid_fence("```rust\nfn main() {}\n```").is_none());
        assert!(mermaid_fence("```Mermaid\ngraph TD\n```").is_some());
    }

    #[test]
    fn a_heading_styles_its_content_and_dims_its_hashes() {
        assert_eq!(
            styles("## Plan"),
            [
                ("## ".to_string(), Style::DIM),
                ("Plan".to_string(), Style::HEADING),
            ]
        );
    }

    #[test]
    fn a_list_marker_and_a_quote_marker_are_dimmed() {
        assert_eq!(styles("- milk")[0], ("- ".to_string(), Style::DIM));
        assert_eq!(styles("1. milk")[0], ("1. ".to_string(), Style::DIM));
        assert_eq!(
            styles("> remember"),
            [
                ("> ".to_string(), Style::DIM),
                ("remember".to_string(), Style::ITALIC),
            ]
        );
    }

    #[test]
    fn a_line_that_only_looks_like_a_marker_is_not_one() {
        // `#hashtag` is a tag, not a heading; `-milk` is just text.
        assert!(
            styles("#hashtag")
                .iter()
                .all(|(_, style)| *style != Style::HEADING)
        );
        assert!(styles("-milk").is_empty());
    }

    #[test]
    fn spans_stay_inside_character_boundaries() {
        let text = "héllo 🎉 **wörld** `x`";
        let scan = scan(text);

        for span in &scan.spans {
            assert!(
                text.is_char_boundary(span.start),
                "start {} splits a character",
                span.start
            );
            assert!(
                text.is_char_boundary(span.end),
                "end {} splits a character",
                span.end
            );
        }
        assert!(styles(text).contains(&("wörld".to_string(), Style::BOLD)));
    }

    #[test]
    fn a_click_resolves_to_the_link_under_it() {
        let text = "see [[My Project]] now";

        let hit = link_at(text, text.find("My").expect("text.find")).expect("inside the link");
        assert_eq!(hit.target, "My Project");
        assert!(link_at(text, 1).is_none(), "plain text is not a link");
    }

    #[test]
    fn html_drops_the_marks_and_keeps_the_styling() {
        assert_eq!(
            to_html("call the **plumber** before `noon`", &INK),
            "call the <b>plumber</b> before <code>noon</code>"
        );
        assert_eq!(to_html("## Plan", &INK), "<b>Plan</b>");
        assert_eq!(to_html("- milk", &INK), "milk");
        assert_eq!(to_html("> remember", &INK), "<i>remember</i>");
    }

    #[test]
    fn html_links_pages_tags_and_urls() {
        assert_eq!(
            to_html("see [[My Project]] and #idea", &INK),
            // A tag keeps its `#`: that is how it reads, and dropping it would make the summary lie.
            "see <a href=\"page:My Project\" style=\"color:#l\">My Project</a> and \
             <a href=\"page:idea\" style=\"color:#l\">#idea</a>"
        );
        assert_eq!(
            to_html("[the docs](https://example.com/x)", &INK),
            "<a href=\"https://example.com/x\" style=\"color:#l\">the docs</a>"
        );
    }

    #[test]
    fn html_escapes_everything_the_note_says() {
        assert_eq!(
            to_html("<img src=x onerror=\"alert('hi')\">", &INK),
            "&lt;img src=x onerror=&quot;alert(&#39;hi&#39;)&quot;&gt;"
        );
        assert_eq!(
            to_html("[[a\"b]]", &INK),
            "<a href=\"page:a&quot;b\" style=\"color:#l\">a&quot;b</a>"
        );
    }

    #[test]
    fn a_fence_keeps_the_caret_inside_until_it_closes() {
        let text = "```mermaid\ngraph TD\n  A --> B\n```";

        assert!(in_fence(text, 0), "the line that opens it is inside");
        assert!(
            in_fence(text, text.find("graph").expect("text.find")),
            "so is its body"
        );
        assert!(in_fence(text, text.find("A -->").expect("text.find")));
        assert!(
            !in_fence(text, text.rfind("```").expect("text.rfind")),
            "the closing line is not"
        );
        assert!(!in_fence("just a note", 3));
    }

    #[test]
    fn a_fence_that_was_never_closed_stays_open() {
        let text = "```mermaid\ngraph TD";

        assert!(in_fence(text, text.len()), "so Enter keeps adding lines");
    }

    #[test]
    fn a_rendered_caret_maps_back_past_the_marks() {
        let text = "**bold** and `code`";

        // The shown text is "bold and code": `and` starts at 5 there and at 9 in the raw text.
        assert_eq!(raw_position(text, 5, &|_| false), 9);
        assert_eq!(
            raw_position(text, 9, &|_| false),
            14,
            "the c of code, past its backtick"
        );
        assert_eq!(raw_position(text, 10, &|_| false), 15);
        // A click on the first shown character lands before it — inside the marks, where that
        // character starts.
        assert_eq!(raw_position(text, 0, &|_| false), 2);
        assert_eq!(
            raw_position(text, usize::MAX / 2, &|_| false),
            text.len(),
            "past the end"
        );
    }

    #[test]
    fn the_caret_mapping_counts_utf16_units() {
        let text = "🎉 **bold**";

        // The emoji is two UTF-16 units, so `b` is at 3 in the shown text and at 5 in the raw one.
        assert_eq!(raw_position(text, 3, &|_| false), 5);
    }

    #[test]
    fn a_block_at_rest_keeps_its_line_breaks() {
        let html = to_html_block("```mermaid\ngraph TD\n  A --> B\n```", &INK, &|_| false);

        assert_eq!(html, "<code>graph TD</code><br><code>  A --&gt; B</code>");
        assert_eq!(
            to_html_block("first\nsecond", &INK, &|_| false),
            "first<br>second"
        );
        assert_eq!(
            to_html("first\nsecond", &INK),
            "first second",
            "a summary stays one line"
        );
    }

    #[test]
    fn a_fence_of_a_known_language_is_coloured() {
        let html = to_html_block("```python\ndef f():\n    return 1\n```", &INK, &|_| false);

        assert!(
            html.contains("<span style=\"color:#k\">def</span>"),
            "keyword not coloured in {html}"
        );
        assert!(
            html.contains("<span style=\"color:#n\">1</span>"),
            "number not coloured in {html}"
        );
    }

    #[test]
    fn a_fence_of_an_unknown_language_stays_plain() {
        let html = to_html_block("```mermaid\ngraph TD\n```", &INK, &|_| false);

        assert!(
            !html.contains("<span style=\"color:"),
            "coloured anyway: {html}"
        );
        assert!(html.contains("<code>graph TD</code>"));
    }

    #[test]
    fn code_inside_a_fence_is_escaped_before_it_is_coloured() {
        let html = to_html_block("```html\n<script>alert('x')</script>\n```", &INK, &|_| {
            false
        });

        assert!(html.contains("&lt;script"), "not escaped: {html}");
        assert!(!html.contains("<script>"), "raw markup leaked: {html}");
    }

    #[test]
    fn a_marked_range_is_picked_out_without_breaking_the_markup() {
        // The match sits inside a link: cutting the string first would leave "[[", "]]" unpaired and the
        // link would not be a link.
        let html = to_html_marked("see [[My Project]] now", (6, 16), &INK);

        assert!(
            html.contains("<a href=\"page:My Project\" style=\"color:#l\">"),
            "link broke: {html}"
        );
        assert!(
            html.contains("<span style=\"background-color:#f3e6c8\">My Project</span>"),
            "mark missing: {html}"
        );
    }

    #[test]
    fn html_keeps_a_multi_line_block_on_one_line() {
        assert_eq!(to_html("first\nsecond", &INK), "first second");
    }

    #[test]
    fn an_open_link_is_found_only_outside_code() {
        let text = "see [[My Pro";
        let open = open_link(text, text.len()).expect("the token");
        assert_eq!(open.start, 4);
        assert_eq!(open.query, "My Pro");

        let multiple = "[[A]] and [[B";
        let open = open_link(multiple, multiple.len()).expect("the last token");
        assert_eq!(&multiple[open.start..], "[[B");

        assert!(
            open_link("[[My]]", 6).is_none(),
            "a closed link is not open"
        );
        assert!(
            open_link("[[My\n", 5).is_none(),
            "a link does not cross a line"
        );
        assert!(
            open_link("`[[My`", 6).is_none(),
            "inline code is not a link"
        );
        assert!(
            open_link("```\n[[My\n", 12).is_none(),
            "a fence is not a link"
        );
    }

    #[test]
    fn an_open_tag_is_found_outside_code() {
        let text = "see #My";
        let open = open_completion(text, text.len()).expect("the token");
        assert_eq!(open.kind, CompletionKind::Tag);
        assert_eq!(open.start, 4);
        assert_eq!(open.end, text.len());
        assert_eq!(open.query, "My");
        assert!(
            open_link(text, text.len()).is_none(),
            "a tag is not a link query"
        );

        let empty = open_completion("words #", 7).expect("a bare hash opens an empty query");
        assert_eq!(empty.query, "");
        assert_eq!(empty.kind, CompletionKind::Tag);

        // A link already under the caret keeps the `#` as part of its query.
        let inside = open_completion("[[My #ta", 8).expect("the link token");
        assert_eq!(inside.kind, CompletionKind::Link);
        assert_eq!(inside.query, "My #ta");

        let after_a_link = open_completion("[[My]] #ta", 11).expect("the tag after a link");
        assert_eq!(after_a_link.kind, CompletionKind::Tag);
        assert_eq!(after_a_link.query, "ta");
    }

    #[test]
    fn a_tag_token_follows_the_scanner_rules() {
        assert!(
            open_completion("`#My`", 4).is_none(),
            "a tag in inline code is not offered"
        );
        assert!(
            open_completion("```\n#My\n```", 7).is_none(),
            "a tag in a fence is not offered"
        );
        assert!(
            open_completion("#My Project", 11).is_none(),
            "a tag does not cross whitespace"
        );
        assert!(
            open_completion("# heading", 9).is_none(),
            "a heading marker is not a tag query"
        );
        assert!(
            open_completion("words #My,", 10).is_none(),
            "the caret past the comma is past the token the scanner records"
        );
        let last = open_completion("#first#second", 14).expect("the last token");
        assert_eq!(last.query, "second");
        assert_eq!(last.start, 6);
    }
    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// The stored-answer for tests whose reference names `HASH`.
    fn stored(hash: &str) -> bool {
        hash == HASH
    }

    // Covers add-block-images: block-images / An image is Markdown in the block text / Two images in one block
    #[test]
    fn images_are_found_in_order_and_are_not_links() {
        let text = format!("before ![first](asset:{HASH}) middle ![second](asset:{HASH}) after");
        let scan = scan(&text);

        assert_eq!(scan.images.len(), 2);
        assert_eq!(scan.images[0].alt, "first");
        assert_eq!(scan.images[1].alt, "second");
        assert_eq!(scan.images[0].target, ImageTarget::Asset(HASH.to_string()));
        assert_eq!(
            &text[scan.images[0].start..scan.images[0].end],
            format!("![first](asset:{HASH})")
        );
        assert!(scan.links.is_empty(), "an image is not a page link");
    }

    // Covers add-block-images: block-images / An image is Markdown in the block text / Reference inside code
    #[test]
    fn an_image_inside_code_is_code() {
        let inline = format!("a `![x](asset:{HASH})` b");
        assert!(scan(&inline).images.is_empty());
        let fenced = format!("```\n![x](asset:{HASH})\n```");
        assert!(scan(&fenced).images.is_empty());
    }

    // Covers add-block-images: block-images / An image is Markdown in the block text / Remote image stays text
    #[test]
    fn a_remote_image_renders_as_its_alt_text() {
        let text = "see ![diagram](https://example.com/x.png) here";
        let scan = scan(text);
        assert_eq!(
            scan.images[0].target,
            ImageTarget::Remote("https://example.com/x.png".to_string())
        );
        assert_eq!(to_html(text, &INK), "see [diagram] here");
        // At rest too: nothing is drawn below a remote image, so the alt stays in the sentence.
        assert_eq!(to_html_block(text, &INK, &|_| false), "see [diagram] here");
        assert_eq!(
            to_html_block("see ![](https://example.com/x.png) here", &INK, &|_| false),
            "see [Image] here",
            "an empty alt reads Image"
        );
        // A click inside the brackets lands in the alt text.
        let shown = "see [diagram] here";
        assert_eq!(
            raw_position(text, shown.find("diagram").expect("diagram"), &|_| false),
            text.find("diagram").expect("diagram")
        );
        assert_eq!(
            raw_position(text, shown.find('[').expect("bracket"), &|_| false),
            text.find('!').expect("bang")
        );
    }

    #[test]
    fn a_malformed_asset_reference_is_plain_text() {
        for text in [
            "![x](asset:notahash)",
            "![x](asset:)",
            "![x](two words.png)",
            "![x](foo.png)",
            "![x](./images/a.png)",
            "![x](../assets/)",
        ] {
            let scan = scan(text);
            assert!(scan.images.is_empty(), "{text} is not an image");
            assert!(scan.links.is_empty(), "{text} must not become a link");
            assert_eq!(to_html(text, &INK), text, "{text} shows literally");
            assert_eq!(
                to_html_block(text, &INK, &|_| false),
                text,
                "{text} shows literally at rest"
            );
        }
        // The folder spellings import resolves are images; a tag after plain text still scans.
        for target in ["../assets/shot.png", "./assets/shot.png", "assets/shot.png"] {
            let text = format!("![x]({target})");
            assert_eq!(
                scan(&text).images[0].target,
                ImageTarget::File(target.to_string())
            );
        }
        assert_eq!(targets("![x](foo.png) and #idea"), ["idea"]);
    }

    #[test]
    fn only_a_stored_reference_leaves_the_block_line() {
        // A dangling asset and a folder path have no picture below the line: the alt shows.
        let dangling = format!("see ![lost shot](asset:{HASH}) here");
        assert_eq!(
            to_html_block(&dangling, &INK, &|_| false),
            "see [lost shot] here"
        );
        assert_eq!(
            to_html_block("see ![gone](../assets/gone.png) here", &INK, &|_| false),
            "see [gone] here"
        );
        assert_eq!(
            to_html_block(&dangling, &INK, &stored),
            "see here",
            "stored: omitted, one space at the join"
        );
    }

    // Covers add-block-images: block-images / Images draw under the block, words elsewhere / The text line hides the reference
    #[test]
    fn the_block_line_hides_the_reference_and_the_caret_maps_across_it() {
        let text = format!("the error dialog ![dialog](asset:{HASH}) from Tuesday");

        // One space at the join: the shown line is what the view counts, with no double space for
        // HTML to collapse out from under the caret mapping.
        assert_eq!(
            to_html_block(&text, &INK, &stored),
            "the error dialog from Tuesday"
        );
        assert_eq!(
            to_html(&text, &INK),
            "the error dialog [dialog] from Tuesday"
        );

        let shown_tuesday = "the error dialog from ".len();
        assert_eq!(
            raw_position(&text, shown_tuesday, &stored),
            text.find("Tuesday").expect("Tuesday")
        );
        // The join space itself is the space before the reference.
        assert_eq!(
            raw_position(&text, "the error dialog".len(), &stored),
            "the error dialog".len()
        );

        // Edge and doubled joins collapse the same way.
        assert_eq!(
            to_html_block(
                &format!("![dialog](asset:{HASH}) from Tuesday"),
                &INK,
                &stored
            ),
            "from Tuesday"
        );
        assert_eq!(
            to_html_block(
                &format!("the dialog ![dialog](asset:{HASH})"),
                &INK,
                &stored
            ),
            "the dialog"
        );
        assert_eq!(
            to_html_block(
                &format!("a  ![one](asset:{HASH})  ![two](asset:{HASH})  b"),
                &INK,
                &stored
            ),
            "a b"
        );
    }

    // Covers add-block-images: block-images / Images draw under the block, words elsewhere / A board card carrying an image
    #[test]
    fn a_board_card_shows_the_alt_in_brackets() {
        let text = format!("the error dialog ![dialog](asset:{HASH})\nfrom Tuesday");
        assert_eq!(
            to_html_card(&text, &INK),
            "the error dialog [dialog]<br>from Tuesday"
        );
    }

    // Covers add-block-images: block-images / Images draw under the block, words elsewhere / A block that is only an image
    #[test]
    fn an_image_only_block_has_an_empty_line_and_a_bracketed_summary() {
        let text = format!("![dialog](asset:{HASH})");
        assert_eq!(to_html_block(&text, &INK, &stored), "");
        assert_eq!(
            to_html_block(&text, &INK, &|_| false),
            "[dialog]",
            "dangling: the alt is the line"
        );
        assert_eq!(to_html(&text, &INK), "[dialog]");
    }

    // Covers add-block-images: block-images / An image is Markdown in the block text / Empty alt text
    #[test]
    fn an_empty_alt_reads_image() {
        let text = format!("![](asset:{HASH})");
        let scan = scan(&text);
        assert_eq!(scan.images[0].name(), "Image");
        assert_eq!(to_html(&text, &INK), "[Image]");
        assert_eq!(to_html_block(&text, &INK, &stored), "");
        assert_eq!(to_html_block(&text, &INK, &|_| false), "[Image]");
    }

    #[test]
    fn a_mark_inside_the_alt_text_is_highlighted() {
        let text = format!("the ![error dialog](asset:{HASH}) from Tuesday");
        let start = text.find("error").expect("error");
        let html = to_html_marked(&text, (start, start + "error dialog".len()), &INK);
        assert_eq!(
            html,
            "the [<span style=\"background-color:#f3e6c8\">error dialog</span>] from Tuesday"
        );
    }

    #[test]
    fn the_searchable_projection_keeps_the_alt_and_drops_the_hash() {
        let text = format!("the ![error dialog](asset:{HASH}) from [[Tuesday]]");
        let projected = searchable_text(&text);
        assert_eq!(projected, "the error dialog from [[Tuesday]]");
        assert!(!projected.contains(HASH));
        assert_eq!(searchable_text("plain [[link]]"), "plain [[link]]");
        // Adjacent references keep their alts as separate searchable words.
        let adjacent = format!("words ![first shot](asset:{HASH})![quixotic](asset:{HASH})");
        assert_eq!(searchable_text(&adjacent), "words first shot quixotic");
    }

    #[test]
    fn inserted_alt_text_is_sanitised() {
        assert_eq!(
            sanitise_alt("shot [final]\n v2].png"),
            "shot  final   v2 .png"
        );
        assert_eq!(sanitise_alt("  plain  "), "plain");
    }
}
