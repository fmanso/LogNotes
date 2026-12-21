# Proposal

## Why

The native whiteboard was built and tested, and the maker rejected it. Its canvas, block cards, arrow
handling, and shape editing were not good enough, and improving them means rebuilding a whiteboard from
scratch. Excalidraw is MIT, embeds as a React component, and exposes `renderEmbeddable`, which can render a
custom read-only block card inside an `embeddable` element. That is the missing piece: LogNotes can show
live blocks and open their page without writing a canvas engine.

## What Changes

- **BREAKING** Replace the native board canvas with an embedded Excalidraw document. The board page keeps
  its name and its place in the graph; the canvas becomes Excalidraw.
- **BREAKING** Schema v5: `board` holds one Excalidraw JSON document. The `node` and `edge` tables are
  dropped. Existing v4 board rows open with an empty document; the old layout is not migrated.
- A block on the canvas is an Excalidraw `embeddable` element with `link = lognotes://block/<id>` and
  `customData.blockId`. It renders a read-only card from a live block map. Clicking it opens the block's
  page or journal day with the caret in that block.
- The block map is pushed by the app. Editing a block on its page updates every card on every board without
  saving the board document. A block that is gone renders `Missing block` and can be removed or relinked.
- QtWebEngine hosts a bundled, offline Excalidraw build. A `QWebChannel` bridge carries the block map,
  document saves, block opens, add-block requests, and the theme.
- The canvas owns its undo. The app's undo history does not cross into Excalidraw; the board document is
  saved outside the app's undo stack.
- Export writes the board document as an `.excalidraw` file beside the Markdown and keeps the
  `whiteboard:: true` marker. Import reads it back. Block cards use local block ids and may detach on
  import; the drawing and its shapes survive.
- Remove the owned and portal card distinction, the native tidy layout, the native arrow and shape
  commands, and `BoardView.qml`'s canvas. Keep the board page, its header, the outline toggle, the page
  picker, `open_block`, the theme, and the export marker.
- Package QtWebEngine and QtWebChannel on Windows and Linux. The Windows zip carries `QtWebEngineProcess`,
  its resources, and locales; the Linux package depends on `qt6-webengine`.

## Capabilities

### New Capabilities

<!-- None. This change replaces the behavior of existing whiteboard capabilities. -->

### Modified Capabilities

- `whiteboard-canvas`: the canvas is an embedded Excalidraw document, not a native node-and-edge canvas.
  The requirements for authored node frames, paint order, native edges, per-gesture app undo, and native
  keyboard reach are replaced by the Excalidraw document, its own undo, and the bridge.
- `whiteboard-cards`: a card is a read-only `embeddable` block reference. The owned and portal card
  requirements are removed. Cards read live, open the block's page, and show `Missing block` when the block
  is gone.
- `whiteboard-portability`: the board exports and imports as an `.excalidraw` document beside the Markdown,
  not as a layout that is lost. Block references are local ids and may detach on import.
- `note-storage`: schema v5 replaces `board`, `node`, and `edge` with a `board` row that carries the
  Excalidraw document.
- `page-lifecycle`: deleting a board page removes its document and restores it with the page in one undo.
  Renaming a board keeps its document.
- `markdown-portability`: export writes the board document file; import reads it and the marker.
- `block-arrangement`: remove the owned-card folding requirement, because there are no owned cards.

## Impact

- `lognotes-qt`: QtWebEngine and QtWebChannel dependencies, `QtWebEngineQuick::initialize()`, a `Bridge`
  QObject, a bundled Excalidraw/React app, `WebEngineView`, and the board header. `BoardView.qml` and the
  native canvas go away.
- `lognotes-core`: schema v5, board document commands, block-map query, and export/import of the board
  document. The board geometry, layout, and edge-undo code is deleted.
- `lognotes-qt/src/livetest.rs`: a board scenario that opens Excalidraw, adds a block card, edits the block,
  opens the page from the card, draws an arrow, exports, and imports.
- `lognotes-qt/qml/main.qml`: the board branch loads the webview instead of the native canvas.
- `architecture.md`, `goal-and-requirements.md`, both `SPEC.md` files, `README.md`, and the packaging files.
- `QtWebEngineProcess`, its resources, locales, and QtWebChannel are new packaging requirements.
