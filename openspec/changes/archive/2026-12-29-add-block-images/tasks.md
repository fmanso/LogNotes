# Tasks

## 1. Contract (core)

- [x] 1.1 Schema v9: `asset` (hash PK, mime, width, height, bytes, created_at), derived `block_asset`, and
      derived `block.search_text` (the scanner's searchable projection, image references replaced by alt
      text) with `block_fts` and its triggers repointed at it, backfilled through the scanner and the
      index rebuilt; migration from v8 in one transaction; upgrade test from a v8 fixture with boards
      and settings; search test: alt word found, hash not found.
- [x] 1.2 Scanner: recognise `![alt](asset:<hash>)` outside fences and inline code, in order, with alt
      text; never a page link; searchable projection replaces the reference with the alt text; block HTML
      omits the reference and `raw_position` maps across the hidden span; summary HTML renders `[alt]`;
      `http(s)` image references render as alt text and are never fetched; inserted alt text sanitised,
      empty alt reads "Image". Unit tests beside the existing scanner tests.
- [x] 1.3 `attach_image(block, caret, bytes, alt)`: validate magic bytes (PNG/JPEG/WebP/GIF), 20 MiB and
      50 megapixel caps, dimensions from the header, SHA-256 identity, deduplication, insert the reference
      and refresh `block_asset` as one undo step. Named errors for refused type and size. Tests: each
      format accepted, renamed text file and SVG refused, oversized refused, same bytes twice stored
      once, undo restores the previous text.
- [x] 1.4 `block_asset` and `block.search_text` refresh on every content write (update, split,
      rename-page rewrite, import, consolidation), mirroring `block_link`; startup sweep deletes
      unreferenced assets before the first snapshot and never mid-session. Tests: edit moves the
      reference, delete-plus-undo keeps the image, reopen sweeps the orphan.
- [x] 1.5 Export writes referenced assets to `assets/<hash>.<ext>` and rewrites references to
      `../assets/<hash>.<ext>`, dangling references written unchanged and counted; import reads
      `../assets/…` (and `./assets/`, `assets/`) through the same validation, rewrites to
      `asset:<hash>`, keeps and counts missing or refused files; the import/export report counts images
      moved and missing. Round-trip test; Logseq-shaped fixture test.

## 2. UI (frontend: true)

- [x] 2.1 Bridge: snapshot rows carry each block's images (alt, pixel size, `file://` URL materialised
      into `cache/assets/` under the app data directory, content-hashed like `diagram.rs`); cache files
      for swept assets are pruned on startup.
- [x] 2.2 `BlockRow.qml`: image column under the row, sibling to `diagramArea` — `Repeater` of `Image`,
      `PreserveAspectFit`, column-width cap, 420 DIP height cap, aspect box reserved from the stored
      pixel size, asynchronous load, visible while editing; missing-image note in the diagram-error
      shape; each image one accessible element (Qt QML `Accessible.Graphic` — QML has no Image
      role; the spec delta's "role Image" aligns to this on archive), named by its alt text,
      outside the Tab chain.
- [x] 2.3 Ingestion routes: `Ctrl+V` with an image-only clipboard encodes to PNG in the shell and calls
      `attach_image` at the caret (a clipboard with plain text pastes the text, unchanged); drop of image
      files onto a block appends to its text in drop order as one undo step, non-images refused by name,
      drop on a heading or empty space a no-op; `/Image` slash command with a file picker replacing the
      token in the same undo step, and its entry in the shortcuts help. Refusals show one quiet line.
- [x] 2.4 Agenda, reference, and search rows render the alt text in brackets; board cards keep showing
      the block text with the same placeholder.
- [ ] 2.5 Live test: paste a screenshot and see it draw, undo removes the reference, text paste and
      image-plus-text paste unchanged, drop a PNG on a resting block, drop several files with a
      non-image among them, drop on a heading does nothing, `/Image` picks a JPEG, renamed file refused,
      wide image capped, text line hides the reference and click lands the caret, image-only block,
      editing beside the image, agenda and board-card placeholders, export/import round trip with the
      assets folder and a dangling reference counted. Update screenshots. Windows paste verified by
      hand before release. Tracked in #100.

## 3. Specs and docs

- [x] 3.1 Land the change under `openspec/changes/add-block-images/`; apply the deltas to `block-images`
      (new), `note-storage`, and `markdown-portability` on archive.
- [x] 3.2 Update `lognotes-core/SPEC.md` (schema v9, `attach_image`, scanner rule, sweep),
      `lognotes-qt/SPEC.md` (paste/drop/picker, `/Image` in the slash menu and help, image column,
      cache), `architecture.md` (assets in the
      database, one-file invariant kept), README (images in What it does; Status no longer implies none),
      and `goal-and-requirements.md` (capability added; images leave the out-of-scope line).
- [ ] 3.3 Gates: `make lint`, `make test`, `make qml-diagnostics`, `make livetest` (Wayland xcb path),
      `make spec-coverage`, `openspec validate --all`. Remaining checks tracked in #100.

## Size and labels

- Size: **L** (two dependent tickets: contract blocks UI; the core ticket alone is M).
- `frontend: true` for ticket 2; `frontend: false` for ticket 1.
