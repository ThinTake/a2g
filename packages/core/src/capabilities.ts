// Batched a2g.capabilities.patch emitter.
// Mounting a React tree with N tools must send 1 patch, not N (microtask debounce).

import type { CursorHint } from "./protocol.js";

export interface ToolDesc {
  name: string;
  description: string;
  tier: string;
  defaultVisualMode: string;
  defaultCursorHint?: CursorHint | undefined;
  executionMode?: string;
  undoable: boolean;
  targetElementHint?: string | null;
  inputSchema: Record<string, unknown>;
  outputSchema?: Record<string, unknown> | undefined;
}

export interface StateDesc {
  name: string;
  uri: string;
  description: string;
  schema: Record<string, unknown>;
  revision: number;
  initialSnapshot: unknown;
}

export interface EventDesc {
  topic: string;
  description: string;
  payloadSchema: Record<string, unknown>;
}

export interface PatchEmitter {
  (patch: {
    instanceUri: string;
    toolsAdded: ToolDesc[];
    toolsRemoved: string[];
    statesAdded: StateDesc[];
    statesRemoved: string[];
    eventsAdded: EventDesc[];
    eventsRemoved: string[];
  }): void;
}

export class CapabilityBatcher {
  private toolsAdded = new Map<string, ToolDesc>();
  private toolsRemoved = new Set<string>();
  private statesAdded = new Map<string, StateDesc>();
  private statesRemoved = new Set<string>();
  private eventsAdded = new Map<string, EventDesc>();
  private eventsRemoved = new Set<string>();
  private scheduled = false;
  private flushCount = 0;

  constructor(
    private readonly instanceUri: string,
    private readonly emit: PatchEmitter,
  ) {}

  get flushes(): number {
    return this.flushCount;
  }

  registerTool(desc: ToolDesc): void {
    this.toolsRemoved.delete(desc.name);
    this.toolsAdded.set(desc.name, desc);
    this.schedule();
  }

  unregisterTool(name: string): void {
    if (this.toolsAdded.delete(name)) {
      // register+unregister in the same tick coalesce to no-op.
    } else {
      this.toolsRemoved.add(name);
    }
    this.schedule();
  }

  registerState(desc: StateDesc): void {
    this.statesRemoved.delete(desc.name);
    this.statesAdded.set(desc.name, desc);
    this.schedule();
  }

  unregisterState(name: string): void {
    if (!this.statesAdded.delete(name)) {
      this.statesRemoved.add(name);
    }
    this.schedule();
  }

  registerEvent(desc: EventDesc): void {
    this.eventsRemoved.delete(desc.topic);
    this.eventsAdded.set(desc.topic, desc);
    this.schedule();
  }

  unregisterEvent(topic: string): void {
    if (!this.eventsAdded.delete(topic)) {
      this.eventsRemoved.add(topic);
    }
    this.schedule();
  }

  /** Flush synchronously (tests / unmount paths). */
  flushSync(): boolean {
    if (
      this.toolsAdded.size === 0 &&
      this.toolsRemoved.size === 0 &&
      this.statesAdded.size === 0 &&
      this.statesRemoved.size === 0 &&
      this.eventsAdded.size === 0 &&
      this.eventsRemoved.size === 0
    ) {
      this.scheduled = false;
      return false;
    }
    const patch = {
      instanceUri: this.instanceUri,
      toolsAdded: [...this.toolsAdded.values()],
      toolsRemoved: [...this.toolsRemoved],
      statesAdded: [...this.statesAdded.values()],
      statesRemoved: [...this.statesRemoved],
      eventsAdded: [...this.eventsAdded.values()],
      eventsRemoved: [...this.eventsRemoved],
    };
    this.toolsAdded.clear();
    this.toolsRemoved.clear();
    this.statesAdded.clear();
    this.statesRemoved.clear();
    this.eventsAdded.clear();
    this.eventsRemoved.clear();
    this.scheduled = false;
    this.flushCount += 1;
    this.emit(patch);
    return true;
  }

  private schedule(): void {
    if (this.scheduled) return;
    this.scheduled = true;
    const run = (): void => {
      this.flushSync();
    };
    // queueMicrotask in all runtimes; rAF is a browser progressive
    // enhancement (not needed for the 1-patch guarantee).
    if (typeof queueMicrotask === "function") queueMicrotask(run);
    else Promise.resolve().then(run);
  }
}
