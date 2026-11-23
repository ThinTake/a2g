// Local LIFO undo registry (mirrors broker §5.4 semantics).

export type UndoFn = () => Promise<void> | void;

export class UndoRegistry {
  private stack: Array<{ actionId: string; undo: UndoFn }> = [];
  constructor(private readonly cap = 50) {}

  push(actionId: string, undo: UndoFn): void {
    this.stack.push({ actionId, undo });
    while (this.stack.length > this.cap) this.stack.shift();
  }

  top(): string | null {
    return this.stack.length > 0 ? (this.stack[this.stack.length - 1]?.actionId ?? null) : null;
  }

  size(): number {
    return this.stack.length;
  }

  /** Pop and run the top undo. Returns false when empty or double-undo. */
  async popAndUndo(expectedActionId?: string): Promise<boolean> {
    const top = this.stack.pop();
    if (!top) return false;
    if (expectedActionId && top.actionId !== expectedActionId) {
      // Strict LIFO: wrong id is not run; restore and report miss.
      this.stack.push(top);
      return false;
    }
    await top.undo();
    return true;
  }

  clear(): void {
    this.stack.length = 0;
  }
}
