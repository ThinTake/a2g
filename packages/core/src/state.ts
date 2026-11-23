// RFC 6902 state sync: track { revision, lastSnapshot } per URI,
// diff with fast-json-patch, emit a2g.state.delta.

import { compare, type Operation } from "fast-json-patch";

export interface StateDelta {
  uri: string;
  baseRevision: number;
  revision: number;
  origin?: "human" | "agent" | "system" | undefined;
  patch: Operation[];
}

function clone<T>(v: T): T {
  if (typeof structuredClone === "function") return structuredClone(v);
  return JSON.parse(JSON.stringify(v)) as T;
}

export class StateSync {
  private revisions = new Map<string, number>();
  private snapshots = new Map<string, unknown>();
  private debouncers = new Map<string, { timer: ReturnType<typeof setTimeout> | null; pending: unknown; hasPending: boolean }>();

  registerState(uri: string, snapshot: unknown, revision = 1): void {
    this.revisions.set(uri, revision);
    this.snapshots.set(uri, clone(snapshot));
  }

  unregisterState(uri: string): void {
    this.revisions.delete(uri);
    this.snapshots.delete(uri);
    const d = this.debouncers.get(uri);
    if (d?.timer) clearTimeout(d.timer);
    this.debouncers.delete(uri);
  }

  revisionOf(uri: string): number | undefined {
    return this.revisions.get(uri);
  }

  /**
   * Diff `next` against the last snapshot. Returns a delta when non-empty,
   * otherwise null (no traffic). Updates revision + snapshot on emit.
   */
  setState(uri: string, next: unknown, opts?: { origin?: "human" | "agent" | "system" | undefined; debounceMs?: number | undefined; emit?: ((d: StateDelta) => void) | undefined }): StateDelta | null {
    if (opts?.debounceMs && opts.debounceMs > 0) {
      let d = this.debouncers.get(uri);
      if (!d) {
        d = { timer: null, pending: undefined, hasPending: false };
        this.debouncers.set(uri, d);
      }
      d.pending = clone(next);
      d.hasPending = true;
      if (d.timer) clearTimeout(d.timer);
      const emit = opts.emit;
      const origin = opts.origin;
      d.timer = setTimeout(() => {
        d!.timer = null;
        if (!d!.hasPending) return;
        d!.hasPending = false;
        const delta = this.setState(uri, d!.pending, { origin, emit });
        void delta;
      }, opts.debounceMs);
      return null;
    }
    const prev = this.snapshots.get(uri);
    const base = this.revisions.get(uri) ?? 1;
    if (prev === undefined) {
      this.revisions.set(uri, base);
      this.snapshots.set(uri, clone(next));
      return null;
    }
    const patch = compare(prev as object, next as object, false) as Operation[];
    if (patch.length === 0) return null;
    const revision = base + 1;
    this.revisions.set(uri, revision);
    this.snapshots.set(uri, clone(next));
    const delta: StateDelta = {
      uri,
      baseRevision: base,
      revision,
      ...(opts?.origin ? { origin: opts.origin } : {}),
      patch,
    };
    opts?.emit?.(delta);
    return delta;
  }

  /** Flush a pending debounced write immediately (unmount path). */
  flush(uri: string, emit?: ((d: StateDelta) => void) | undefined, origin?: ("human" | "agent" | "system") | undefined): StateDelta | null {
    const d = this.debouncers.get(uri);
    if (!d?.hasPending) return null;
    if (d.timer) clearTimeout(d.timer);
    d.timer = null;
    d.hasPending = false;
    return this.setState(uri, d.pending, { origin, emit });
  }

  /** Live per-URI revision + snapshot (used for reconnect resync). */
  listStates(): Array<{ uri: string; revision: number; snapshot: unknown }> {
    const out: Array<{ uri: string; revision: number; snapshot: unknown }> = [];
    for (const [uri, revision] of this.revisions) {
      const snap = this.snapshots.get(uri);
      if (snap !== undefined) out.push({ uri, revision, snapshot: clone(snap) });
    }
    return out;
  }

  snapshotOf(uri: string): { uri: string; revision: number; snapshot: unknown } | null {
    const rev = this.revisions.get(uri);
    const snap = this.snapshots.get(uri);
    if (rev === undefined || snap === undefined) return null;
    return { uri, revision: rev, snapshot: clone(snap) };
  }

  /** Apply a broker-requested resync baseline. */
  applySnapshot(uri: string, revision: number, snapshot: unknown): void {
    this.revisions.set(uri, revision);
    this.snapshots.set(uri, clone(snapshot));
  }
}
