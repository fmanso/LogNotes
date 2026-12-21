# Tasks

## 1. Spike

- [x] 1.1 Build a throwaway `WebEngineView` with a local Excalidraw/React bundle, `QtWebEngineQuick::initialize()`, and a `QWebChannel` bridge. Verify the canvas opens offline and a document loads and saves.
- [x] 1.2 Prove `renderEmbeddable` draws a read-only block card with data from the bridge. Verify a screenshot shows the card with text, marker, source, and diagram.
- [x] 1.3 Prove an Excalidraw arrow binds to the embeddable card, or record the transparent-rectangle fallback. Verify the arrow follows the card when it moves.
- [x] 1.4 Prove a click on the card reaches the bridge and opens the block's page. Verify the caret lands in the block. If the spike fails on `renderEmbeddable` or arrow binding, stop and report before implementing the change.

## 2. Schema and core

- [x] 2.1 Add schema v5: `board.document`, drop `node` and `edge`, bump `SCHEMA_VERSION` to 5, add a v4 fixture and migration tests. Verify `cargo test -p lognotes-core --test migrations`.
- [x] 2.2 Replace the board commands with `board_document(page)`, `save_board_document(page, json)`, and `board_blocks(ids)`. Verify document load/save and a block map with html, marker, schedule, source, date, diagram, and missing.
- [x] 2.3 Extend `DeletePage` and `RestorePage` to capture and restore the board document. Verify one undo restores the page and its document.
- [x] 2.4 Delete the native board geometry, layout, route, SVG, edge commands, and their tests. Verify `cargo test -p lognotes-core` passes with no references to the old types.
- [x] 2.5 Update `lognotes-core/SPEC.md` with the v5 schema, the document commands, the block map, and the undo rules. Verify the document matches the code.

## 3. Bridge and build

- [x] 3.1 Add the `Bridge` QObject with `blocks`, `blocksChanged`, `document`, `saveDocument`, `openBlock`, `addBlock`, and theme. Verify the QML invokable scan includes every method.
- [x] 3.2 Add the `WebEngineView`, the `WebChannel` registration, and the `QtWebEngineQuick::initialize()` shim. Verify a board page loads a local test page and `bridge.blocks()` answers.
- [x] 3.3 Add the web bundle build to the repo: Excalidraw, React, the block card, `qwebchannel.js`, local fonts and assets, and `EXCALIDRAW_ASSET_PATH`. Verify `npm run build` produces a self-contained bundle.
- [x] 3.4 Load the bundle from a local `file://` URL (packaged `web/`, source `web/dist`, `LOGNOTES_WEB` override) and refuse remote content. Verify the canvas loads with networking disabled.

## 4. Web app

- [x] 4.1 Load the stored document into Excalidraw and save `onChange` with a debounce. Verify a shape survives close and reopen.
- [x] 4.2 Render the block card with `renderEmbeddable`: HTML, marker, schedule, source, diagram, missing state. Verify the card is read-only and its inner links are inert.
- [x] 4.3 Wire `openBlock`, add-block, relink, remove, and the block map store. Verify a block edit on its page updates every card without saving the document.
- [x] 4.4 Wire the light/dark theme and the app note font into the canvas and the card. Verify both themes in screenshots.

## 5. QML and main window

- [x] 5.1 Replace the native board branch in `main.qml` with the webview. Keep the board header, the outline toggle, the star, and the page menu. Verify opening a board and returning to the outline.
- [x] 5.2 Add the native block picker that searches blocks and asks the webview to create a card. Verify choosing a block adds a card at the viewport center.
- [x] 5.3 Delete `BoardView.qml` and the native board delegates. Verify the app still passes the live test with no board open.
- [x] 5.4 Update `lognotes-qt/SPEC.md` with the webview, the bridge, the document, and the block card. Verify the document names every invokable.

## 6. Export and import

- [x] 6.1 Write `boards/<name>.excalidraw` on export and keep the `whiteboard:: true` marker. Verify a board file and its document.
- [x] 6.2 Read the document on import with the marker, in the same transaction and undo. Verify a marked page with a document, without a document, and with an unreadable document.
- [x] 6.3 Verify a same-graph round trip keeps the cards attached and a different graph leaves them `Missing block`. Verify the drawing survives both.
- [x] 6.4 Update `lognotes-core/SPEC.md` and the portability docs with the board file rules.

## 7. Records and packaging

- [x] 7.1 Update `architecture.md` and `goal-and-requirements.md`: replace the native board decision, reverse the no-webview line, and state the QtWebEngine, Excalidraw, and block-card rules.
- [x] 7.2 Update `README.md` and the packaging files for QtWebEngine, QtWebChannel, the web bundle, and the Windows `QtWebEngineProcess` deployment. Linux is verified; verify a Windows build opens a board. Windows verified in PR #65 at 36b977e (fmanso/LogNotes#issuecomment-7714445549): the packaged zip opened a board, drew in Excalidraw offline, and clicked a card to its block; the first `windows.ps1` run had caught a Qt without WebEngine and passed once the modules were installed.

## 8. Verification

- [x] 8.1 Extend `lognotes-qt/src/livetest.rs` with the board scenario: open a board, add a block card, edit the block on its page, see the card update, click the card and land on the block, draw an arrow, delete the block, see `Missing block`, undo, export, import, and screenshot light and dark.
- [x] 8.2 Assert the SQLite side effects: the board document row, the saved document, and the page delete undo. Verify with the live test's database checks.
- [x] 8.3 Run `make test`, `make lint`, and `make livetest`. Verify all three pass and record the screenshot paths.
- [x] 8.4 Run `openspec validate replace-whiteboard-with-excalidraw --strict`. Verify no errors or warnings.

## Workflow follow-up

- Archive the change after the review requirements are satisfied.
- Verify the archived whiteboard capabilities against the new main specs.
