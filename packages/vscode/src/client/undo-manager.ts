import type { UndoFn } from "./types.js";

interface UndoEntry {
  actionId: string;
  undo: UndoFn;
  createdAt: number;
}

export class UndoManager {
  private stack: UndoEntry[] = [];
  private readonly maxEntries = 50;
  private readonly ttlMs = 10 * 60 * 1000; // 10 minutes

  push(actionId: string, undo: UndoFn): void {
    this.cleanup();
    this.stack.push({
      actionId,
      undo,
      createdAt: Date.now(),
    });
    if (this.stack.length > this.maxEntries) {
      this.stack.shift();
    }
  }

  async popAndUndo(actionId: string): Promise<boolean> {
    this.cleanup();
    const idx = this.stack.findIndex((e) => e.actionId === actionId);
    if (idx === -1) {
      // If actionId not found, check if top of stack can be undone if actionId is latest
      return false;
    }
    const [entry] = this.stack.splice(idx, 1);
    if (!entry) return false;

    try {
      await entry.undo();
      return true;
    } catch (e) {
      console.error(`Undo failed for action ${actionId}:`, e);
      return false;
    }
  }

  clear(): void {
    this.stack = [];
  }

  private cleanup(): void {
    const now = Date.now();
    this.stack = this.stack.filter((e) => now - e.createdAt < this.ttlMs);
  }
}
