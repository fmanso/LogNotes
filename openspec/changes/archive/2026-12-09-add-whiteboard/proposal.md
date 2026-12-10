# Proposal

## Why

LogNotes holds a graph of pages, blocks, links, and tasks but has no surface where that graph becomes a
picture. The maker asked for a whiteboard in the spirit of Logseq, Excalidraw, and draw.io. Whiteboards
are currently listed as out of scope by decision, so this change reverses that decision for one surface
and says why.

## What Changes

- A named page can become a board. Opening it shows a canvas instead of the outline.
- The board's own blocks are cards. They lay out as a tidy tree until someone moves them, and the page
  outline still edits the same blocks.
- A block from any page can be added as a portal card. Its text, marker, schedule, links, and mermaid
  diagram are read live from the block and never copied.
- Cards connect with directed, labelled edges. Rectangles, ellipses, and diamonds are board-authored
  shapes. A sticky note is an owned card with a note style, so its text is still a block.
- Deleting an owned block removes its card. Deleting a portal's source block detaches the card, which
  offers Relink and Remove. Undo restores the block and the link in one step.
- The canvas supports pan, zoom, selection, marquee, drag, resize, connect, and label. Each gesture is
  one undo step.
- Export writes the board page's own blocks as Markdown and a `whiteboard:: true` marker. Layout, portal
  cards, shapes, and edge labels stay in LogNotes. Import recreates the board and its owned cards.
- Schema v4 adds `board`, `node`, and `edge`.
- Whiteboards move out of the out-of-scope lists in `goal-and-requirements.md` and `architecture.md`.

## Capabilities

### New Capabilities

- `whiteboard-canvas`: a named page can be a board, with a canvas of nodes, directed edges, geometry,
  selection, pan and zoom, one undo per gesture, keyboard paths, and theme colours.
- `whiteboard-cards`: owned and portal cards, live block text, detach and relink, sticky notes, and
  board-authored shape labels.
- `whiteboard-portability`: export, import, and backup of a board, including what survives the Markdown
  round trip and what does not.

### Modified Capabilities

- `page-lifecycle`: a board page is a named page. Rename rewrites links to it, and delete removes its
  board, nodes, and edges as one undoable action.
- `note-storage`: schema v4 adds the board tables and upgrades older files in place.
- `block-arrangement`: folding an owned card hides its children on the board, and folding stays outside
  undo.

## Impact

- `lognotes-core`: schema v4, a new `board` module for geometry and layout, board commands, undo actions,
  and export/import changes.
- `lognotes-qt`: `Mode::Board`, one board JSON payload, invokables, and a board view in QML.
- `lognotes-qt/qml/main.qml`: the board canvas, palette use, and dialogs.
- `architecture.md`, `goal-and-requirements.md`, `lognotes-core/SPEC.md`, `lognotes-qt/SPEC.md`, and
  `README.md`.
- No network, account, or new runtime dependency. Edges and shapes are drawn with Qt Quick `Canvas`, so
  the Qt SVG image plugin remains the only packaging requirement beyond the existing Qt modules.
