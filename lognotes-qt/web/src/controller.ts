import { CaptureUpdateAction } from "@excalidraw/excalidraw";
import type {
  AppState,
  BinaryFiles,
  ExcalidrawImperativeAPI,
} from "@excalidraw/excalidraw/types";
import type { OrderedExcalidrawElement } from "@excalidraw/excalidraw/element/types";
import {
  LIGHT_THEME,
  connectBridge,
  parseBlockMap,
  parseDocument,
  parseTheme,
  type Bridge,
  type ParsedDocument,
  type Theme,
} from "./bridge";
import { blockStore } from "./blockStore";
import {
  CARD_HEIGHT,
  CARD_WIDTH,
  blockIdsOf,
  createBlockElement,
  relinkBlockElement,
  removeBlockElement,
  toBlockId,
  viewportCenter,
} from "./scene";

const SAVE_DELAY = 400;

export type ControllerState =
  | { status: "idle" }
  | { status: "ready"; initialData: ParsedDocument; theme: Theme }
  | { status: "error"; message: string };

function messageOf(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

class BoardController {
  private readonly listeners = new Set<() => void>();
  private readonly bridgePromise: Promise<Bridge>;
  private readonly pending: Array<(api: ExcalidrawImperativeAPI) => void> = [];
  private snapshot: ControllerState = { status: "idle" };
  private theme: Theme = LIGHT_THEME;
  private api: ExcalidrawImperativeAPI | null = null;
  private initialized = false;
  private fatal = false;
  private saveTimer: number | undefined;
  private pendingSave: string | null = null;
  private blockKey = "";

  constructor() {
    this.bridgePromise = connectBridge();
    this.bridgePromise.catch((reason: unknown) => this.fail(messageOf(reason)));
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): ControllerState => this.snapshot;

  isInitialized = (): boolean => this.initialized;

  init = (documentJson: string, theme: unknown): void => {
    if (this.fatal) {
      return;
    }
    this.setTheme(theme);
    if (this.api) {
      this.load(documentJson);
      return;
    }
    const document = parseDocument(documentJson);
    this.initialized = true;
    this.blockKey = "";
    this.snapshot = { status: "ready", initialData: document, theme: this.theme };
    this.emit();
    this.requestBlocks(blockIdsOf(document.elements));
  };

  load = (documentJson: string): void => {
    if (this.fatal) {
      return;
    }
    const document = parseDocument(documentJson);
    if (!this.api) {
      this.initialized = true;
      this.blockKey = "";
      this.snapshot = {
        status: "ready",
        initialData: document,
        theme: this.theme,
      };
      this.emit();
      this.requestBlocks(blockIdsOf(document.elements));
      return;
    }
    this.api.updateScene({
      elements: document.elements,
      captureUpdate: CaptureUpdateAction.NEVER,
    });
    this.api.history.clear();
    this.requestBlocks(blockIdsOf(document.elements), true);
  };

  setTheme = (theme: unknown): void => {
    const next = parseTheme(theme);
    this.applyTheme(next);
    if (
      this.snapshot.status === "ready" &&
      (this.snapshot.theme.isDark !== next.isDark ||
        JSON.stringify(this.snapshot.theme.palette) !==
          JSON.stringify(next.palette))
    ) {
      this.snapshot = { ...this.snapshot, theme: next };
      this.emit();
    }
  };

  receiveBlocks = (json: string): void => {
    const map = parseBlockMap(json);
    if (!map) {
      console.error("LogNotes board: lognotesBlocks did not receive a block map.");
      return;
    }
    blockStore.merge(map);
  };

  attach = (api: ExcalidrawImperativeAPI): void => {
    this.api = api;
    window.__excalidrawApi = api;
    document.title = "LogNotes board";
    const pending = this.pending.splice(0);
    for (const operation of pending) {
      try {
        operation(api);
      } catch (error: unknown) {
        console.error("LogNotes board: a queued canvas operation failed.", error);
      }
    }
  };

  handleChange = (
    elements: readonly OrderedExcalidrawElement[],
    appState: AppState,
    files: BinaryFiles,
  ): void => {
    if (!this.initialized || this.fatal) {
      return;
    }
    this.scheduleSave(elements, appState, files);
    this.requestBlocks(blockIdsOf(elements));
  };

  flushSave = (): void => {
    window.clearTimeout(this.saveTimer);
    this.saveTimer = undefined;
    const json = this.pendingSave;
    this.pendingSave = null;
    if (json === null) {
      return;
    }
    this.withBridge((bridge) => bridge.saveDocument(json));
  };

  openBlock = (blockId: number): void => {
    const block = blockStore.getSnapshot()[String(blockId)];
    if (!block || block.missing) {
      return;
    }
    const pageName = block.date ? "" : block.source;
    this.withBridge((bridge) =>
      bridge.openBlock(blockId, pageName, block.date),
    );
  };

  pickBlock = (elementId: string): void => {
    this.withBridge((bridge) => bridge.pickBlock(elementId));
  };

  addBlock = (rawId: number | string): void => {
    if (this.fatal) {
      return;
    }
    const blockId = toBlockId(rawId);
    if (blockId === null) {
      return;
    }
    this.withApi((api) => {
      const center = viewportCenter(api);
      // Cascade duplicates a little, so adding the same block twice is visible rather than a stack.
      const existing = api.getSceneElements().filter((element) => element.type === "embeddable").length;
      const offset = (existing % 6) * 24;
      const element = createBlockElement(
        blockId,
        center.x - CARD_WIDTH / 2 + offset,
        center.y - CARD_HEIGHT / 2 + offset,
        this.theme,
      );
      const elements = [...api.getSceneElements(), element];
      api.updateScene({
        elements,
        captureUpdate: CaptureUpdateAction.IMMEDIATELY,
      });
      this.requestBlocks(blockIdsOf(elements));
    });
  };

  relink = (elementId: string, rawId: number | string): void => {
    if (this.fatal) {
      return;
    }
    const blockId = toBlockId(rawId);
    if (blockId === null) {
      return;
    }
    this.withApi((api) => {
      const next = relinkBlockElement(
        api.getSceneElements(),
        elementId,
        blockId,
      );
      if (!next) {
        return;
      }
      api.updateScene({
        elements: next,
        captureUpdate: CaptureUpdateAction.IMMEDIATELY,
      });
      this.requestBlocks(blockIdsOf(next), true);
    });
  };

  remove = (elementId: string): void => {
    if (this.fatal) {
      return;
    }
    this.withApi((api) => {
      const next = removeBlockElement(api.getSceneElements(), elementId);
      api.updateScene({
        elements: next,
        appState: { selectedElementIds: {} },
        captureUpdate: CaptureUpdateAction.IMMEDIATELY,
      });
    });
  };

  private emit(): void {
    for (const listener of this.listeners) {
      listener();
    }
  }

  private applyTheme(theme: Theme): void {
    this.theme = theme;
    document.documentElement.dataset.theme = theme.isDark ? "dark" : "light";
  }

  private withApi(operation: (api: ExcalidrawImperativeAPI) => void): void {
    if (this.api) {
      operation(this.api);
      return;
    }
    this.pending.push(operation);
  }

  private withBridge(operation: (bridge: Bridge) => void): void {
    this.bridgePromise
      .then(operation)
      .catch((reason: unknown) => this.fail(messageOf(reason)));
  }

  private requestBlocks(ids: readonly number[], force = false): void {
    const unique = [...new Set(ids)].sort((left, right) => left - right);
    if (unique.length === 0) {
      return;
    }
    const key = unique.join(",");
    if (!force && key === this.blockKey) {
      return;
    }
    this.blockKey = key;
    this.withBridge((bridge) => bridge.blocks(JSON.stringify(unique)));
  }

  private scheduleSave(
    elements: readonly OrderedExcalidrawElement[],
    appState: AppState,
    files: BinaryFiles,
  ): void {
    try {
      this.pendingSave = JSON.stringify({
        type: "excalidraw",
        version: 2,
        elements,
        appState,
        files,
      });
    } catch (error: unknown) {
      console.error(
        "LogNotes board: could not serialize the document.",
        error,
      );
      return;
    }
    window.clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(this.flushSave, SAVE_DELAY);
  }

  private fail(message: string): void {
    if (this.fatal) {
      return;
    }
    this.fatal = true;
    console.error(`LogNotes board: ${message}`);
    this.snapshot = { status: "error", message };
    this.emit();
  }
}

export const controller = new BoardController();
