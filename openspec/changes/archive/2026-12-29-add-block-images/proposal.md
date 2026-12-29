# Proposal

## Why

LogNotes is meant to replace Logseq and OneNote at work, and the one OneNote habit it cannot take over
today is pasting a screenshot into a note. There is no way to put an image in a block: no paste, no drop,
no file picker, and the Markdown scanner has no image syntax. A meeting note with the whiteboard photo, an
error report with the dialog that failed, a runbook with the console output — all of those still live in
OneNote, which keeps the old tool open beside the new one.

## What Changes

- A block can carry images, written in its text as standard Markdown with an app-local scheme:
  `![alt text](asset:<sha256>)`. The block text stays the single source of truth for where an image sits;
  editing the text moves, duplicates, or removes the image like any other words.
- Image bytes live **inside the database**, in a new content-addressed `asset` table (schema v9): hash,
  MIME type, pixel size, and the bytes as a BLOB. The one-local-file invariant holds — a backup is still a
  copy of the database, a restore still brings everything back, and pasting the same screenshot twice
  stores it once.
- Three routes put an image in: **paste** (`Ctrl+V` with an image on the clipboard, in the block editor),
  **drop** an image file onto a block, and a **`/Image`** slash command with a file picker. Each inserts
  the Markdown at the caret and is one undo step.
- Accepted formats are PNG, JPEG, WebP, and GIF, validated by magic bytes in the core, with a size cap and
  a pixel cap. Anything else is refused with a quiet message and changes nothing. SVG is refused: it is a
  document, not a picture, and rendering it safely is its own decision.
- A block at rest draws its images under its text, in order, scaled to the column and capped in height —
  the same shape as the mermaid diagram area. The image stays visible while the block is edited, beside
  its raw Markdown. Agenda, reference, and search rows show the alt text as a placeholder instead of the
  picture, and the alt text is searchable.
- Export writes each used image under `assets/<hash>.<ext>` and rewrites the reference to
  `../assets/<hash>.<ext>`, the shape Logseq 0.x reads. Import reads `../assets/…` references back into
  the database and rewrites them to `asset:<hash>`; a missing file keeps its text and is reported.
- Orphaned assets — no block references them — are swept on startup, never during a session, so undo can
  never reach for an image that is gone.

## Out of scope

- Resizing syntax (`![alt|400](…)`), a full-screen viewer, copy-image-to-clipboard, and image cards on
  boards. Each is a later change once images exist.
- Attachments that are not images (PDFs, documents, archives). The `asset` table would carry them, but
  opening them is a different feature.
- Remote images: an `http(s)` image reference in imported Markdown stays text; the app fetches nothing.
- OCR or any reading of the image content. Search sees the alt text only.
- Sync. Images make the database bigger; they do not change where it lives.
