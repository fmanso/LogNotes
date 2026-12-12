import { useSyncExternalStore } from "react";
import { createRoot } from "react-dom/client";
import { Excalidraw } from "@excalidraw/excalidraw";
import "@excalidraw/excalidraw/index.css";
import { controller } from "./controller";
import { DARK_THEME, LIGHT_THEME, mockDocument } from "./bridge";
import { blockIdOf } from "./scene";
import { BlockCard } from "./BlockCard";
import "./styles.css";

const lognotesLink = /^lognotes:\/\/block\/\d+$/;

function validateEmbeddable(link: string): boolean {
  return lognotesLink.test(link);
}

function App() {
  const state = useSyncExternalStore(
    controller.subscribe,
    controller.getSnapshot,
  );

  if (state.status === "error") {
    return <div className="ln-status ln-status--error">{state.message}</div>;
  }

  if (state.status === "idle") {
    return <div className="ln-status">Opening board…</div>;
  }

  return (
    <div className="ln-app">
      <Excalidraw
        initialData={state.initialData}
        theme={state.theme.isDark ? "dark" : "light"}
        excalidrawAPI={controller.attach}
        validateEmbeddable={validateEmbeddable}
        renderEmbeddable={(element, appState) => {
          const blockId = blockIdOf(element);
          if (blockId === null) {
            return null;
          }
          return (
            <BlockCard
              elementId={element.id}
              blockId={blockId}
              theme={state.theme.isDark ? "dark" : "light"}
              selected={Boolean(appState.selectedElementIds[element.id])}
              onOpen={controller.openBlock}
              onRelink={controller.pickBlock}
              onRemove={controller.remove}
            />
          );
        }}
        onLinkOpen={(element, event) => {
          const blockId = blockIdOf(element);
          if (blockId === null) {
            return;
          }
          event.preventDefault();
          controller.openBlock(blockId);
        }}
        onChange={controller.handleChange}
      />
    </div>
  );
}

window.lognotesInit = (documentJson, theme) => {
  controller.init(documentJson, theme);
};
window.lognotesLoad = (documentJson) => {
  controller.load(documentJson);
};
window.lognotesBlocks = (json) => {
  controller.receiveBlocks(json);
};
window.lognotesTheme = (theme) => {
  controller.setTheme(theme);
};
window.lognotesAddBlock = (blockId) => {
  controller.addBlock(blockId);
};
window.lognotesRelink = (elementId, blockId) => {
  controller.relink(elementId, blockId);
};

window.lognotesFlush = () => {
  controller.flushSave();
};

window.addEventListener("beforeunload", () => controller.flushSave());

const rootElement = document.getElementById("root");
if (!rootElement) {
  throw new Error("LogNotes board: #root is missing.");
}
createRoot(rootElement).render(<App />);

if (!window.qt) {
  window.setTimeout(() => {
    if (controller.isInitialized()) {
      return;
    }
    const theme = window.matchMedia("(prefers-color-scheme: dark)").matches
      ? DARK_THEME
      : LIGHT_THEME;
    window.lognotesInit?.(mockDocument(), theme);
  }, 0);
}
