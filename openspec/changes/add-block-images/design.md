# Design

## Context

A block is Markdown text in SQLite; the core scanner (`lognotes-core/src/markdown.rs`) is the one reader
that answers what a block links to and how it renders, so the link table and the rendering cannot
disagree. `block_link` is a derived table refreshed on every content write. The board document already
lives in the database as a text column (schema v5), so "the database is canonical, one local file" is an
established shape, and backup/restore copy that one file. In the view, a block at rest is RichText HTML
from the scanner, and a mermaid fence draws its diagram in a column under the row (`diagramArea` in
`BlockRow.qml`), served as a content-hashed `file://` URL materialised by the bridge (`diagram.rs`),
because the `Store` is single-threaded by contract and the view must never touch it. Schema is v8. There
is no paste, drop, or file-picker route for binary content anywhere in the app, and no image syntax in the
scanner.

## Decisions

### Bytes in the database, addressed by content

Schema v9 adds two tables:

```sql
CREATE TABLE asset (
  hash       TEXT PRIMARY KEY,  -- SHA-256 of bytes, lowercase hex
  mime       TEXT NOT NULL CHECK (mime IN ('image/png', 'image/jpeg', 'image/webp', 'image/gif')),
  width      INTEGER NOT NULL,  -- pixels, from the image header
  height     INTEGER NOT NULL,
  bytes      BLOB NOT NULL,
  created_at TEXT NOT NULL
);
CREATE TABLE block_asset (
  block_id INTEGER NOT NULL REFERENCES block(id) ON DELETE CASCADE,
  hash     TEXT NOT NULL REFERENCES asset(hash),
  PRIMARY KEY (block_id, hash)
);
CREATE INDEX block_asset_hash ON block_asset(hash);
```

- `block_asset` is derived, exactly like `block_link`: refreshed from the scanner on every content write,
  never edited directly. It answers "which images does this block carry" for the snapshot and "is this
  asset still referenced" for the sweep, without scanning text.
- Content addressing deduplicates for free and makes the reference in the text stable: the same screenshot
  pasted into three blocks is one row, and a reference can never point at different bytes than it meant.
- Why not files beside the database (`assets/` folder, the Logseq shape), rejected: it breaks the
  one-local-file invariant the backup, restore, and migration-copy machinery is built on; a restore could
  pair a database with the wrong folder; and undoing a delete would need the file to outlive the session
  anyway. The folder shape is kept where it belongs — at the export boundary.
- The honest cost: the database and every daily backup grow by the size of the images. Screenshots are
  1–3 MB; a year of work notes is hundreds of megabytes, which SQLite and a file copy handle without
  ceremony. Retention already bounds the number of backup copies.

### The reference is Markdown in the block text

`![alt text](asset:<sha256>)` — standard image syntax, app-local scheme.

- The scanner recognises the form outside code fences and inline code, in order, with the alt text. It is
  not a page link and never reaches `block_link`; the alt text joins the searchable text, the hash does
  not. That last clause costs a schema change, because today `block_fts` is an external-content FTS5 over
  raw `block.content` kept current by triggers, and the hash lives inside `content`. Schema v9 therefore
  adds a derived `block.search_text` column — the scanner's searchable projection of the text, image
  references replaced by their alt text — written by the store in the same transaction as every content
  write, and repoints `block_fts` and its triggers at that column. The migration backfills `search_text`
  through the scanner and rebuilds the index. Triggers alone cannot compute the projection, which is why
  the store, the sole writer, maintains it beside `block_link` and `block_asset`; the search queries
  themselves do not change. Inserted alt text has `[`, `]`, and newlines replaced with spaces so a file
  name cannot break the reference, and an empty alt reads "Image" wherever a name is needed.
- Because the reference is ordinary text, everything that already works on text keeps working: undo,
  split, indent, search-and-replace by hand, the agent bridge reading the page. Deleting the reference
  deletes the image from the block; the bytes are swept later.
- A reference whose hash is not in `asset` (hand-typed, or imported without its file) renders as its alt
  text with a quiet "image missing" note under the block, never as a broken-image glyph and never as an
  error that blocks editing.
- `http(s)` image references are not fetched and not rewritten; they render as their alt text. Imported
  Logseq notes with remote images lose nothing but the picture, which was never local anyway.

### Ingestion validates in the core, reads in the shell

Three routes, one command. The shell (Qt) obtains bytes — clipboard image, dropped file, picked file —
and calls one core command, `attach_image(block, caret, bytes, alt)`, which validates, stores, and
rewrites the block text in one transaction and one undo step, the way `set_marker_with_content` composes a
marker with a text rewrite.

- Validation is by magic bytes, never by file extension or clipboard claim: PNG, JPEG, WebP, GIF. Pixel
  dimensions come from the header; the core does not decode the image. Caps: 20 MiB per image and
  50 megapixels, refused with a named error the shell shows as one quiet line. SVG is refused by the same
  rule — its magic bytes are XML.
- Clipboard images arrive as pixels, not a file: the shell encodes them to PNG before calling the core, so
  a pasted screenshot is stored losslessly and the core still validates what it is given. A dropped or
  picked file keeps its original bytes and format. A drop has no caret, so its references append to the
  end of the target block's text; several files append in drop order as one undo step, a non-image among
  them is refused by name while the images still land, and a drop on a heading or empty space does
  nothing — no block is invented for it.
- Alt text defaults from the route: the file name without extension for drop/picker, `Pasted image` plus
  the date for paste. The user edits it afterwards like any text; there is no alt-text dialog in the way.
- Paste keeps its current meaning whenever the clipboard holds plain text: an image-only clipboard, as a
  screenshot tool leaves, takes the image route; an image copied from a browser, which carries plain text
  beside the pixels, pastes the text exactly as today. Predictable beats clever here — the drop route is
  how a browser image gets in.

### Rendering mirrors the mermaid diagram, not the RichText

No `<img>` in the block HTML. Qt RichText image support is limited, loads synchronously, and would break
the click-to-caret mapping between rendered and raw positions. Instead:

- The snapshot row for a block carries its images in order: alt text, pixel size, and a `file://` URL the
  bridge materialises from the BLOB into a content-hashed cache file — the `diagram.rs` pattern, with one
  deliberate difference: the cache lives under the app data directory (`cache/assets/`), not the OS temp
  dir, because work screenshots are not derived data to scatter. The cache is still derived: deleting it
  costs a re-materialisation, and the sweep prunes cache files whose asset is gone.
- `BlockRow.qml` gains an image column under the row, sibling to `diagramArea`: a `Repeater` of `Image`
  elements, `PreserveAspectFit`, width capped at the column, height capped at 420 DIP, asynchronous
  loading. The stored pixel size reserves the aspect box before the file loads, so scrolling does not
  jump. Images stay visible while the block is edited, as the diagram does.
- In the block's own text line at rest the reference does not appear at all: the drawn image below is its
  representation, the remaining words render around where it sits, and a block that is only an image has
  an empty line with the picture under it. The scanner's HTML therefore omits the reference, and the
  rendered-to-raw position mapping (`raw_position`) must account for the hidden span so a click still
  lands the caret on the word clicked. Agenda, reference, and search rows and board cards are one line
  tall by design; there the HTML renders the reference as its alt text in brackets, so a scheduled task
  that carries a screenshot still reads as words.
- Each drawn image is one accessible element: role Image, name from the alt text. It is not in the Tab
  chain and takes no keyboard focus in this change; the block text remains the editable, reachable form.

### Export and import cross the folder boundary

- Export writes every referenced asset to `assets/<hash>.<ext>` (extension from the stored MIME type) and
  rewrites `asset:<hash>` to `../assets/<hash>.<ext>` in pages and journals — Logseq 0.x resolves that
  relative to the note file. Unreferenced assets are not exported. A dangling reference, whose hash names
  no stored bytes, is written unchanged — no file is invented for it — and counted in the export report,
  which the `markdown-portability` delta extends to images moved and missing on both routes.
- Import recognises `![alt](../assets/<file>)` (and `./assets/…` / `assets/…` spellings), reads the file,
  validates and stores it through the same core path, and rewrites the reference to `asset:<hash>`. A
  referenced file that is missing or refused keeps its original text and is counted in the import report;
  it never fails the folder.
- Round trip is exact: export then import restores the same hashes, because the bytes are the identity.

### Orphans are swept on startup, never mid-session

Deleting a block, a page, or the reference text leaves the asset row. On startup, before the first
snapshot, the store deletes assets no `block_asset` row references. Mid-session sweeping is forbidden:
undo history is in memory, and undoing a delete must find the image exactly as it was. A session that
pastes and deletes a large image carries the bytes until the next launch; that is the accepted price.

## Risks

- Database growth is unbounded by design; Settings already shows where the database lives, and a future
  change can surface its size. The caps bound single images, not the total.
- The clipboard route depends on Qt reporting an image flavour identically on Linux and Windows; the
  livetest drives paste on Linux, and Windows paste is verified by hand before the release that ships it.
- Animated GIFs draw their first frame (`Image`, not `AnimatedImage`). Acceptable for screenshots; noted
  so it is a decision, not a surprise.
- Specs and docs that describe the graph's shape must move in the same PR: new `block-images` capability,
  `note-storage` (schema v9), `markdown-portability` (assets folder), `lognotes-core/SPEC.md` (schema,
  command, scanner), `lognotes-qt/SPEC.md` (paste/drop/picker, image column), README, and
  `goal-and-requirements.md`, whose out-of-scope line currently excludes images.
