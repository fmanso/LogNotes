import type {
  AppState,
  BinaryFiles,
  ExcalidrawImperativeAPI,
} from "@excalidraw/excalidraw/types";
import type { ExcalidrawElement } from "@excalidraw/excalidraw/element/types";
import { createBlockElement, toBlockId } from "./scene";

export type Palette = {
  page: string;
  panel: string;
  border: string;
  text: string;
  [key: string]: string;
};

/** The board's theme: the resolved palette from the bridge plus its luminance verdict. */
export type Theme = {
  palette: Palette;
  isDark: boolean;
};

const LIGHT_PALETTE: Palette = {
  page: "#faf9f7",
  panel: "#f2efe9",
  border: "#ddd8ce",
  text: "#242424",
};

const DARK_PALETTE: Palette = {
  page: "#17181a",
  panel: "#1f2124",
  border: "#34383d",
  text: "#e6e3dc",
};

export const LIGHT_THEME: Theme = { palette: LIGHT_PALETTE, isDark: false };
export const DARK_THEME: Theme = { palette: DARK_PALETTE, isDark: true };

function paletteOr(value: unknown, fallback: Palette): Palette {
  if (!isRecord(value)) {
    return fallback;
  }
  const text = (key: string, fallbackValue: string): string => {
    const field = value[key];
    return typeof field === "string" && field !== "" ? field : fallbackValue;
  };
  return {
    page: text("page", fallback.page),
    panel: text("panel", fallback.panel),
    border: text("border", fallback.border),
    text: text("text", fallback.text),
  };
}

/** A theme off the wire: the palette object the app sends now, or the light/dark string it used
 *  to. Either way the result carries a palette, so card colours never key off the bool alone. */
export function parseTheme(value: unknown): Theme {
  if (typeof value === "string") {
    return value === "dark" ? DARK_THEME : LIGHT_THEME;
  }
  if (isRecord(value)) {
    const isDark = value.isDark === true;
    return {
      palette: paletteOr(value.palette, isDark ? DARK_PALETTE : LIGHT_PALETTE),
      isDark,
    };
  }
  return LIGHT_THEME;
}

export type BlockData = {
  blockId: number;
  html: string;
  marker: string;
  scheduled: string;
  source: string;
  date: string;
  missing: boolean;
  diagram: string;
  diagramError: string;
};

export type BlockMap = Record<string, BlockData>;

export type ParsedDocument = {
  elements: ExcalidrawElement[];
  appState: Partial<AppState>;
  files: BinaryFiles;
};

export type Bridge = {
  saveDocument(json: string): void;
  blocks(idsJson: string): void;
  openBlock(blockId: number, pageName: string, journalDate: string): void;
  pickBlock(elementId: string): void;
};

export type MockCall =
  | { method: "blocks"; ids: number[] }
  | {
      method: "openBlock";
      blockId: number;
      pageName: string;
      journalDate: string;
    }
  | { method: "pickBlock"; elementId: string };

type QWebChannelChannel = { objects: Record<string, unknown> };
type QWebChannelConstructor = new (
  transport: unknown,
  init: (channel: QWebChannelChannel) => void,
) => unknown;

declare global {
  interface Window {
    qt?: { webChannelTransport: unknown };
    QWebChannel?: QWebChannelConstructor;
    lognotesInit?: (documentJson: string, theme: Theme | string) => void;
    lognotesLoad?: (documentJson: string) => void;
    lognotesBlocks?: (json: string) => void;
    lognotesTheme?: (theme: Theme | string) => void;
    lognotesAddBlock?: (blockId: number | string) => void;
    lognotesRelink?: (elementId: string, blockId: number | string) => void;
    lognotesFlush?: () => void;
    __excalidrawApi?: ExcalidrawImperativeAPI;
    __lognotesMockCalls?: MockCall[];
  }
}

export const MOCK_STORAGE_KEY = "lognotes-excalidraw-board-document";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function parseJsonObject(json: string): Record<string, unknown> | null {
  try {
    const parsed: unknown = JSON.parse(json);
    return isRecord(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function isStoredElement(value: unknown): value is ExcalidrawElement {
  return isRecord(value) && typeof value.type === "string" && typeof value.id === "string";
}

function viewState(raw: unknown): Partial<AppState> {
  const source = isRecord(raw) ? raw : {};
  const appState: Partial<AppState> = {};
  if (typeof source.scrollX === "number") {
    appState.scrollX = source.scrollX;
  }
  if (typeof source.scrollY === "number") {
    appState.scrollY = source.scrollY;
  }
  if (typeof source.viewBackgroundColor === "string") {
    appState.viewBackgroundColor = source.viewBackgroundColor;
  }
  if (typeof source.gridSize === "number") {
    appState.gridSize = source.gridSize;
  }
  if (typeof source.gridModeEnabled === "boolean") {
    appState.gridModeEnabled = source.gridModeEnabled;
  }
  return appState;
}

export function parseDocument(json: string): ParsedDocument {
  const parsed = parseJsonObject(json);
  const elements = Array.isArray(parsed?.elements)
    ? parsed.elements.filter(isStoredElement)
    : [];
  return {
    elements,
    appState: viewState(parsed?.appState),
    files: isRecord(parsed?.files) ? (parsed.files as BinaryFiles) : {},
  };
}

export function parseBlockMap(json: string): BlockMap | null {
  const parsed = parseJsonObject(json);
  if (!parsed) {
    return null;
  }
  const map: BlockMap = {};
  for (const [key, value] of Object.entries(parsed)) {
    const blockId = toBlockId(key);
    if (blockId === null || !isRecord(value)) {
      continue;
    }
    map[String(blockId)] = {
      blockId,
      html: text(value.html),
      marker: text(value.marker),
      scheduled: text(value.scheduled),
      source: text(value.source),
      date: text(value.date),
      missing: value.missing === true,
      diagram: text(value.diagram),
      diagramError: text(value.diagramError),
    };
  }
  return map;
}

export function parseBlockIds(idsJson: string): number[] {
  try {
    const parsed: unknown = JSON.parse(idsJson);
    if (!Array.isArray(parsed)) {
      return [];
    }
    return parsed
      .map(toBlockId)
      .filter((id): id is number => id !== null);
  } catch {
    return [];
  }
}

function bridgeMethod(
  source: Record<string, unknown>,
  name: string,
): ((this: unknown, ...args: unknown[]) => unknown) | null {
  const method = source[name];
  return typeof method === "function"
    ? (method as (this: unknown, ...args: unknown[]) => unknown)
    : null;
}

function asBridge(value: unknown): Bridge | null {
  if (!isRecord(value)) {
    return null;
  }
  const saveDocument = bridgeMethod(value, "saveDocument");
  const blocks = bridgeMethod(value, "blocks");
  const openBlock = bridgeMethod(value, "openBlock");
  const pickBlock = bridgeMethod(value, "pickBlock");
  if (!saveDocument || !blocks || !openBlock || !pickBlock) {
    return null;
  }
  return {
    saveDocument(json) {
      saveDocument.call(value, json);
    },
    blocks(idsJson) {
      blocks.call(value, idsJson);
    },
    openBlock(blockId, pageName, journalDate) {
      openBlock.call(value, blockId, pageName, journalDate);
    },
    pickBlock(elementId) {
      pickBlock.call(value, elementId);
    },
  };
}

export function connectBridge(): Promise<Bridge> {
  const qt = window.qt;
  if (!qt) {
    return Promise.resolve(createMockBridge());
  }
  const WebChannel = window.QWebChannel;
  if (typeof WebChannel !== "function") {
    return Promise.reject(
      new Error(
        "The LogNotes bridge cannot start because window.QWebChannel is missing.",
      ),
    );
  }
  return new Promise((resolve, reject) => {
    try {
      new WebChannel(qt.webChannelTransport, (channel) => {
        const bridge = asBridge(channel.objects.bridge);
        if (!bridge) {
          reject(new Error("The QWebChannel object `bridge` is missing."));
          return;
        }
        resolve(bridge);
      });
    } catch (error: unknown) {
      reject(error instanceof Error ? error : new Error(String(error)));
    }
  });
}

const DIAGRAM =
  "data:image/svg+xml," +
  encodeURIComponent(
    "<svg xmlns='http://www.w3.org/2000/svg' width='160' height='70'>" +
      "<rect width='160' height='70' rx='6' fill='#e8edf7'/>" +
      "<path d='M14 54 L52 20 L86 44 L122 14 L146 38' fill='none' stroke='#5568b8' stroke-width='3'/>" +
      "<circle cx='86' cy='44' r='4' fill='#5568b8'/>" +
      "</svg>",
  );

function mockBlock(
  blockId: number,
  html: string,
  marker: string,
  scheduled: string,
  source: string,
  date: string,
  diagram: string,
): BlockData {
  return {
    blockId,
    html,
    marker,
    scheduled,
    source,
    date,
    missing: false,
    diagram,
    diagramError: "",
  };
}

const mockBlocks: BlockMap = {
  "1": mockBlock(
    1,
    "<p>Login</p>",
    "TODO",
    "2026-12-10",
    "Project Alpha",
    "",
    "",
  ),
  "2": mockBlock(
    2,
    "<p>Email sign-up flow</p>",
    "DONE",
    "",
    "Project Alpha",
    "",
    "",
  ),
  "3": mockBlock(
    3,
    "<p>Auth sequence</p>",
    "NOTE",
    "",
    "2026-12-09",
    "2026-12-09",
    DIAGRAM,
  ),
};

function missingBlock(blockId: number): BlockData {
  return {
    blockId,
    html: "",
    marker: "",
    scheduled: "",
    source: "",
    date: "",
    missing: true,
    diagram: "",
    diagramError: "",
  };
}

function seedDocument(): string {
  const elements: ExcalidrawElement[] = [
    createBlockElement(1, 120, 140, LIGHT_THEME),
    createBlockElement(2, 120, 380, LIGHT_THEME),
    createBlockElement(3, 900, 140, LIGHT_THEME),
    createBlockElement(99, 900, 380, LIGHT_THEME),
  ];
  return JSON.stringify({
    type: "excalidraw",
    version: 2,
    elements,
    appState: {},
    files: {},
  });
}

export function mockDocument(): string {
  try {
    const stored = window.localStorage.getItem(MOCK_STORAGE_KEY);
    if (stored) {
      return stored;
    }
  } catch {
    // Some file:// profiles deny localStorage. The seed still loads.
  }
  return seedDocument();
}

function createMockBridge(): Bridge {
  const calls = (window.__lognotesMockCalls ??= []);
  return {
    saveDocument(json) {
      try {
        window.localStorage.setItem(MOCK_STORAGE_KEY, json);
      } catch (error: unknown) {
        console.error("The mock board could not save its document.", error);
      }
    },
    blocks(idsJson) {
      const ids = parseBlockIds(idsJson);
      calls.push({ method: "blocks", ids });
      window.setTimeout(() => {
        const map: BlockMap = {};
        for (const id of ids) {
          map[String(id)] = mockBlocks[String(id)] ?? missingBlock(id);
        }
        window.lognotesBlocks?.(JSON.stringify(map));
      }, 0);
    },
    openBlock(blockId, pageName, journalDate) {
      calls.push({ method: "openBlock", blockId, pageName, journalDate });
      window.dispatchEvent(
        new CustomEvent("lognotes:open-block", { detail: blockId }),
      );
    },
    pickBlock(elementId) {
      calls.push({ method: "pickBlock", elementId });
    },
  };
}
