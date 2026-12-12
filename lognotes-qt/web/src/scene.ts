import {
  newElementWith,
  viewportCoordsToSceneCoords,
} from "@excalidraw/excalidraw";
import type { ExcalidrawImperativeAPI } from "@excalidraw/excalidraw/types";
import type {
  ExcalidrawElement,
  ExcalidrawEmbeddableElement,
} from "@excalidraw/excalidraw/element/types";
import type { Theme } from "./bridge";

export const CARD_WIDTH = 280;
export const CARD_HEIGHT = 180;

let elementCounter = 0;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function toBlockId(value: unknown): number | null {
  if (typeof value === "number") {
    return Number.isSafeInteger(value) && value > 0 ? value : null;
  }
  if (typeof value === "string" && /^\d+$/.test(value)) {
    const id = Number(value);
    return Number.isSafeInteger(id) && id > 0 ? id : null;
  }
  return null;
}

export function blockIdOf(element: {
  link?: string | null;
  customData?: unknown;
}): number | null {
  if (isRecord(element.customData)) {
    const id = toBlockId(element.customData.blockId);
    if (id !== null) {
      return id;
    }
  }
  const match = /^lognotes:\/\/block\/(\d+)(?:[/?#]|$)/.exec(element.link ?? "");
  return match ? toBlockId(match[1]) : null;
}

export function blockIdsOf(
  elements: readonly ExcalidrawElement[],
): number[] {
  const ids = new Set<number>();
  for (const element of elements) {
    if (element.type !== "embeddable") {
      continue;
    }
    const id = blockIdOf(element);
    if (id !== null) {
      ids.add(id);
    }
  }
  return [...ids];
}

function blockLink(blockId: number): string {
  return `lognotes://block/${blockId}`;
}

function nextElementId(): string {
  const uuid = globalThis.crypto?.randomUUID?.();
  if (uuid) {
    return `ln-${uuid}`;
  }
  elementCounter += 1;
  return `ln-${Date.now().toString(36)}-${elementCounter.toString(36)}`;
}

function randomSeed(): number {
  return Math.floor(Math.random() * 0x7fffffff);
}

export function createBlockElement(
  blockId: number,
  x: number,
  y: number,
  theme: Theme,
): ExcalidrawEmbeddableElement {
  return {
    id: nextElementId(),
    type: "embeddable",
    x,
    y,
    width: CARD_WIDTH,
    height: CARD_HEIGHT,
    angle: 0,
    // New cards take their colours from the active palette. Cards already saved in a document
    // keep the colours they were created with; nothing here recolours them.
    strokeColor: theme.palette.border,
    backgroundColor: theme.palette.panel,
    fillStyle: "solid",
    strokeWidth: 1,
    strokeStyle: "solid",
    roundness: { type: 3 },
    roughness: 0,
    opacity: 100,
    seed: randomSeed(),
    version: 1,
    versionNonce: randomSeed(),
    index: null,
    isDeleted: false,
    groupIds: [],
    frameId: null,
    boundElements: null,
    updated: Date.now(),
    link: blockLink(blockId),
    locked: false,
    customData: { blockId },
  } as ExcalidrawEmbeddableElement;
}

export function relinkBlockElement(
  elements: readonly ExcalidrawElement[],
  elementId: string,
  blockId: number,
): ExcalidrawElement[] | null {
  let found = false;
  const next = elements.map((element) => {
    if (element.id !== elementId) {
      return element;
    }
    found = true;
    const customData: Record<string, unknown> = isRecord(element.customData)
      ? { ...element.customData }
      : {};
    customData.blockId = blockId;
    return newElementWith(element, {
      link: blockLink(blockId),
      customData,
    });
  });
  return found ? next : null;
}

export function removeBlockElement(
  elements: readonly ExcalidrawElement[],
  elementId: string,
): ExcalidrawElement[] {
  const target = elements.find((element) => element.id === elementId);
  const doomed = new Set<string>([elementId]);
  for (const bound of target?.boundElements ?? []) {
    if (bound.type === "arrow") {
      doomed.add(bound.id);
    }
  }
  for (const element of elements) {
    if (
      element.type === "arrow" &&
      (element.startBinding?.elementId === elementId ||
        element.endBinding?.elementId === elementId)
    ) {
      doomed.add(element.id);
    }
  }
  return elements
    .filter((element) => !doomed.has(element.id))
    .map((element) => {
      const bound = element.boundElements;
      if (!bound || !bound.some((item) => doomed.has(item.id))) {
        return element;
      }
      return newElementWith(element, {
        boundElements: bound.filter((item) => !doomed.has(item.id)),
      });
    });
}

export function viewportCenter(api: ExcalidrawImperativeAPI): {
  x: number;
  y: number;
} {
  const appState = api.getAppState();
  return viewportCoordsToSceneCoords(
    {
      clientX: appState.offsetLeft + appState.width / 2,
      clientY: appState.offsetTop + appState.height / 2,
    },
    appState,
  );
}
