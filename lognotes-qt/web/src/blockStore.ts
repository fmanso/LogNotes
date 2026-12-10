import type { BlockData } from "./bridge";

let blocks: Record<string, BlockData> = {};
const listeners = new Set<() => void>();

function emit() {
  for (const listener of listeners) {
    listener();
  }
}

export const blockStore = {
  subscribe(listener: () => void) {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
  getSnapshot() {
    return blocks;
  },
  merge(next: Record<string, BlockData>) {
    blocks = { ...blocks, ...next };
    emit();
  },
};
