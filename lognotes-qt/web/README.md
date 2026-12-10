# The board canvas

Excalidraw, the block card, and the bridge client that the Qt window loads for a board page. The app is a
React + TypeScript app built by Vite into one classic script, so it loads from `file://` with no module
fetch and no network.

`dist/` is committed so `cargo run` and the packaged app need no Node. After changing `src/`, rebuild it:

```sh
cd lognotes-qt/web
npm install
npm run build
```

The build copies `qwebchannel.js` and the Excalidraw fonts into `dist` through `scripts/copy-assets.mjs`.
The app resolves `dist/index.html` from the source tree, or `web/index.html` beside the executable in a
package; `LOGNOTES_WEB` overrides both.

## Contract with the app

The QML window registers the `Journal` object as `bridge` on a `QWebChannel` and calls these globals:

| Global | Direction | Effect |
| --- | --- | --- |
| `lognotesInit(documentJson, theme)` | app → page | Load the stored document and theme once the page is ready. |
| `lognotesLoad(documentJson)` | app → page | Replace the scene after an undo or an import. |
| `lognotesBlocks(json)` | app → page | Push the block map; cards re-render without a document save. |
| `lognotesTheme(theme)` | app → page | `"light"` or `"dark"`. |
| `lognotesAddBlock(blockId)` | app → page | Add a card at the viewport centre. |
| `lognotesRelink(elementId, blockId)` | app → page | Point a missing card at a block. |

The page calls `bridge.saveDocument(json)`, `bridge.blocks(idsJson)`, `bridge.openBlock(blockId, page,
date)`, and `bridge.pickBlock(elementId)`. A card is an `embeddable` element with
`link = lognotes://block/<id>` and `customData.blockId`; it never stores block text.

When `window.qt` is absent the page uses a mock bridge and seeds a few cards, which is what `npm run dev`
and the headless checks use.
