# Design

## Context

The native whiteboard is built, archived, and rejected. Its canvas, block cards, arrow handling, and shape
editing were not good enough. Rebuilding them means writing a canvas engine, which is the work this change
avoids.

Excalidraw is MIT. It embeds as a React component and exposes `renderEmbeddable`, a render prop that replaces
the default `<iframe>` for an `embeddable` element. That lets LogNotes draw a custom, read-only block card
inside an Excalidraw element. The card references a block, reads live data from the app, and opens the block's
page. Excalidraw already has shapes, freehand, arrows with bindings, frames, sticky notes, text, pan, zoom,
selection, and its own undo.

QtWebEngine 6.140 and QtWebChannel are installed on this machine. Node 26 and npm 11 are available to build
the web bundle. The app currently has no web engine; this change reverses that decision for the board
surface.

The current board code to remove: `lognotes-qt/qml/BoardView.qml`, `lognotes-core/src/board.rs` (layout,
routes, hit testing, SVG), the `board`, `node`, and `edge` schema, the `Action::Board` commands, the
`board_snapshot` bridge path, and the native board tests. The board page, its header, the outline toggle, the
page picker, `open_block`, the theme, and the `whiteboard:: true` marker stay.

## Goals / Non-Goals

**Goals:**

- A board is a page with one Excalidraw document.
- A block on the canvas is a read-only card that reads its block live and opens the block's page or journal
  day.
- Excalidraw runs offline from a bundled local build, inside a QtWebEngine view.
- A block edit updates every card without saving the board document.
- A block that is gone leaves a `Missing block` card with Relink and Remove.
- The canvas owns its undo. The app does not pretend its undo stack covers a stroke.
- Export and import carry the `.excalidraw` document beside the Markdown, and the folder stays the shape
  Logseq 0.x reads.
- The app still works offline, with one SQLite file and one writer.

**Non-Goals:**

- Editing a block's text inside the canvas. Read the card, open the block, edit there.
- A second canvas engine, a native fallback, or a hybrid board.
- Real-time collaboration, sync, accounts, or a remote Excalidraw server.
- Migrating version 4 board layout into the new document. Old boards open empty.
- Images and assets in the board document in v1. The document can carry them later; the bridge starts with
  shapes, arrows, text, and block cards.
- A native theme for every Excalidraw control. The canvas theme and the card theme are enough for v1.

## Decisions

### A board is a page with one Excalidraw document

The `board` row keeps the page identity and carries the document:

```sql
CREATE TABLE board (
  page_id    INTEGER PRIMARY KEY REFERENCES page (id) ON DELETE CASCADE,
  document   TEXT NOT NULL DEFAULT '{"type":"excalidraw","version":2,"elements":[],"appState":{}}',
  background TEXT NOT NULL DEFAULT 'grid',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);
```

`node` and `edge` are gone. The document is the canvas: elements, arrows, text, sticky notes, frames, and
`embeddable` block cards. The app never parses the document to understand a shape. It only reads the block
ids the webview reports and stores the JSON.

The page row remains the address, the name, the star, the visit order, the rename, the delete, and the link
target. A journal day is never a board. The board page's own blocks stay in the outline; they are not placed
on the canvas automatically.

### The block card is an Excalidraw embeddable

A block card is an `embeddable` element:

```json
{
  "type": "embeddable",
  "link": "lognotes://block/42",
  "customData": { "blockId": 42 },
  "x": 120,
  "y": 80,
  "width": 280,
  "height": 140
}
```

The custom renderer:

```tsx
<Excalidraw
  renderEmbeddable={(element) => <BlockCard element={element} />}
  validateEmbeddable={(link) => link.startsWith('lognotes://block/')}
  onLinkOpen={(element, event) => { event.preventDefault(); openBlock(element) }}
  onChange={saveSoon}
  initialData={document}
  theme={theme}
/>
```

`BlockCard` reads `element.customData.blockId` or the id in `element.link`, looks it up in the block map, and
renders a card with the block's HTML, marker, schedule, source page, and mermaid SVG. The body uses
`dangerouslySetInnerHTML` with the app's already-escaped HTML and `pointer-events: none`, so the card's own
click wins over an inner link. Clicking the card calls the bridge and opens the block.

The card is not editable. It has no text editor and no block write path. The block is edited on its page. A
missing block renders `Missing block`, with Relink and Remove actions backed by the bridge.

The card may be duplicated. The old "one card per block" rule is gone. A block can appear as many times as
the user wants, on one board or many.

### The block map is pushed, not stored in the document

The document keeps only the block id. The app owns the text. The bridge carries a map:

```json
{
  "blockId": 42,
  "html": "<p>Login</p>",
  "marker": "TODO",
  "scheduled": "2026-12-10",
  "source": "Project Alpha",
  "date": "",
  "missing": false,
  "diagram": "data:image/svg+xml;base64,..."
}
```

Flow:

```text
worker snapshot / block write
        |
        v
Journal emits blocksChanged
        |
        v
Bridge -> webview "blocks changed"
        |
        v
React asks bridge.blocks(ids)
        |
        v
worker builds the map with markdown + Diagrams
        |
        v
cards rerender; the document is not saved
```

The webview reports the block ids it has on load and after a document save. The worker builds the map for
those ids only. A board with no block cards asks for nothing.

### A QWebChannel bridge is the only app-to-canvas channel

The webview gets a `Bridge` QObject:

| Member | Direction | Effect |
| --- | --- | --- |
| `blocks(idsJson)` | JS -> app | Returns the block map for the ids |
| `blocksChanged(json)` | app -> JS | Signals that a block changed; the webview refetches |
| `document()` | JS -> app | Returns the stored document |
| `saveDocument(json)` | JS -> app | Stores the document, outside app undo, debounced |
| `openBlock(blockId)` | JS -> app | Opens the block's page or day with the caret in the block |
| `addBlock(blockId, x, y)` | app -> JS | Creates a block card at a canvas point |
| `theme` / `setTheme` | both | Applies the light or dark theme |

The bridge is a QObject exposed to QML. The QML `WebEngineView` gets a `WebChannel` with the bridge
registered. The page loads `qwebchannel.js` from the bundle and subscribes.

`openBlock` calls the existing `open_block` path on the GUI thread, so the page/day logic is not duplicated.
`saveDocument` runs on the worker thread like the other store writes. The document save is outside the app's
undo stack, just like `set_collapsed` or a visit.

### The canvas is one offline local bundle

The React app is built with Vite into a small static bundle. It includes Excalidraw, React, the block card,
the bridge client, and `qwebchannel.js`. The fonts and Excalidraw assets are local. `EXCALIDRAW_ASSET_PATH`
points at the bundle. The `WebEngineView` loads it from a `file://` URL: `web/` beside the executable in a
package, `web/dist` in a development tree, and `LOGNOTES_WEB` for a smoke test. It is not served from the
network; remote content is refused by the page settings.

`QtWebEngineQuick::initialize()` is called before `QGuiApplication` is created. The build links
`Qt6::WebEngineQuick` and `Qt6::WebChannel`. The QML module imports `QtWebEngine` and `QtWebChannel`.

The page has no remote URL, no cookies, no persistent cache, and no service worker. A request to a remote
host would be a bug; the profile can block it. The bridge is the only data path.

### The canvas owns its undo

Excalidraw's history is the canvas history. The app's `Ctrl+Z` does not cross into a stroke. When the canvas
has focus, `Ctrl+Z` is Excalidraw's. The app's undo still covers notes, pages, imports, and the other
non-canvas edits.

The board document save is not an app undo step. It is a debounced write of the current snapshot. The page
delete is an app undo step and captures the whole document, so deleting a board page and pressing undo once
restores the page and its canvas. A shape drawn after the delete is not part of that.

The board page's blocks remain ordinary blocks. Deleting the page deletes them, and the cards on other boards
that referenced them show `Missing block`. The page delete is refused while `block_link` has a reference, as
before; block cards are not `block_link` rows, so they do not block the delete.

### Export and import carry the document as a file

The export writes:

```text
pages/Auth flow.md          whiteboard:: true, the page's own bullets
boards/Auth flow.excalidraw the Excalidraw document
```

`boards/` is an extra folder. Logseq 0.x ignores it, and `pages/` and `journals/` keep their exact shape. The
file name uses the same escaping as pages.

The import reads the raw page marker before the block parser, then reads `boards/<name>.excalidraw` when it
exists. A marked page without a document becomes an empty board. The document and the page import in one
transaction and one undo. An unreadable or invalid JSON file stops the import before writing.

Block ids are local. A document imported into a different graph may point at ids that do not exist. Those
cards show `Missing block`; the drawing, shapes, arrows, and text survive. A same-graph round trip with the
same block ids keeps the cards attached. Remapping foreign block ids needs a stable block address, which this
change does not add.

The old `whiteboard:: true` marker stays. The old warning about losing layout is replaced by the
block-reference caveat.

### The old native board is removed, not kept beside the new one

The native board is not a fallback. Keeping both would mean two board data models, two undo stories, two
tests, and a decision at every board operation. The old `node`/`edge` model, the `BoardView.qml` canvas, the
`board::layout` and `board::route` code, the `Action::Board` commands, and the native board tests are
deleted. The board page, page header, outline toggle, block picker, `open_block`, theme, export marker, and
the `board` table identity are reused.

The version 4 board rows open with an empty document. The old layout is not migrated. The feature was not
released, so there is no user graph to preserve beyond test data.

### The spike is the first task

The design rests on four unproven facts:

1. A local Excalidraw bundle loads in `WebEngineView` with no network.
2. `renderEmbeddable` draws a card with live data from the bridge.
3. An Excalidraw arrow binds to the embeddable card and follows it.
4. A click on the card opens the block's page through the bridge.

The first task is a throwaway spike that proves those four on the real window, with a screenshot. If arrow
binding to the embeddable fails, a transparent rectangle behind the card becomes the arrow target. If
`renderEmbeddable` does not render reliably, the change stops and the tldraw path is reconsidered, not
silently switched.

## Risks / Trade-offs

- **QtWebEngine is a Chromium in the binary.** The Windows zip grows by hundreds of MB and must carry
  `QtWebEngineProcess`, resources, locales, and ICU. Linux needs `qt6-webengine`. The release smoke test
  must open a board on both platforms.
- **The no-webview principle is reversed.** This is a deliberate, visible architecture change, not a detail.
  The rest of the app stays native.
- **Two undo histories.** The canvas and the app do not share a stack. The UI must make that clear; a user
  who presses `Ctrl+Z` in the canvas gets Excalidraw's undo.
- **The block card is read-only.** Editing moves to the page. This is the requirement, but it is a different
  flow from the native card.
- **The document can be large.** Excalidraw JSON grows with elements. The store writes it as one text field.
  At personal scale this is fine; a board with thousands of elements is the ceiling.
- **The card layout is fixed inside the element.** Long block text clips or scrolls inside the embeddable's
  width and height. The user resizes the card.
- **Block ids are local.** A document imported into another graph detaches its cards. The drawing survives.
  A stable block address is future work.
- **The document save is debounced.** Closing the window immediately after a stroke must flush the pending
  save, the same way the block editor flushes unsaved text.
- **The bundle is a new build step.** Node and npm are build-time requirements for the web bundle. The
  packaged app does not need Node.
- **The webview can crash or fail to load.** A failed load must show a quiet error and keep the rest of the
  app usable. The board page is not the whole app.
- **Theming is split.** Excalidraw's canvas theme and the card CSS follow the app theme. Excalidraw controls
  outside those may not match perfectly in v1.

## Migration Plan

1. **Spike.** Build a throwaway `WebEngineView` with a local Excalidraw bundle, a QWebChannel bridge, one
   block card, an arrow, a click, and a screenshot. Decide the arrow target and the local asset scheme.
2. **Core.** Schema v5: add `board.document`, drop `node` and `edge`, bump `SCHEMA_VERSION`. Replace the
   board commands with `board_document`, `save_board_document`, and `board_blocks(ids)`. Extend `DeletePage`
   and `RestorePage` to capture the document. Delete the board geometry, layout, edge commands, and native
   tests. Add migration and block-map tests.
3. **Bridge and build.** Add the `Bridge` QObject, the QWebChannel registration, the `WebEngineView`, the
   `QtWebEngineQuick::initialize()` shim, the web bundle build, and the local asset scheme.
4. **Web app.** Build the React/Excalidraw page: load the document, `renderEmbeddable` block cards, block
   map store, click to open, add block, theme, document save, missing/relink/remove.
5. **QML and main window.** Replace the native board branch with the webview, keep the board page header and
   outline toggle, add the block picker, and remove `BoardView.qml`.
6. **Export and import.** Write and read `boards/<name>.excalidraw`; keep the marker; handle missing and
   invalid documents; one-transaction import.
7. **Records.** Update `architecture.md`, `goal-and-requirements.md`, both `SPEC.md` files, `README.md`, and
   packaging. The old whiteboard decision and the no-webview line change.
8. **Live test.** Open a board, add a block, edit it on its page, see the card update, click the card, draw
   an arrow, delete the block, see `Missing block`, undo, export, import, theme light/dark, screenshots.
9. **Packaging.** Deploy WebEngine on Windows and Linux, smoke test a board, and document the size and the
   `qt6-webengine` dependency.

Rollback: the branch is the rollback. Schema v5 is not reversible by an older binary; the pre-migration copy
is the way back. The old whiteboard branch remains as history.

## Open Questions

- Does Excalidraw bind an arrow to an `embeddable` element directly, or does the card need a transparent
  rectangle target? The spike answers it.
- Does `renderEmbeddable` rerender when an external React store changes, or does the element need to be
  updated to force it? The spike answers it.
- Should the block card show the full HTML or a compact plain-text first line? The spike compares both.
- Should the board document include Excalidraw's `appState` (grid, background, scroll) or only `elements`?
  The spike saves both and checks the reopen.
- Should the block card be resizable without Excalidraw's default aspect ratio? The spike checks.
- Do we want a native `Block` button, a webview tool, or both? v1 starts with the native picker.
- Should a block id be remapped on import by matching page name and block text? Not in v1; the cards detach.
