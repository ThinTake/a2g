// A2GClient: loopback WS JSON-RPC 2.0 router with reconnect + heartbeat.
// Browser + Node (global WebSocket). Transport text frame per object (§3.3).

import { CapabilityBatcher, type EventDesc, type StateDesc, type ToolDesc } from "./capabilities.js";
import {
  a2gError,
  type A2GError,
  type CursorHint,
  type RpcId,
  type UiLocateResult,
  type VisualMode,
} from "./protocol.js";
import { StateSync, type StateDelta } from "./state.js";
import { UndoRegistry } from "./undo.js";
import { locateDomElement } from "./visual/locate.js";
import { executeWithVisual, type TierOpt } from "./visual/synchronizer.js";
import { showUndoToast } from "./visual/overlay.js";

export interface A2GClientOpts {
  url?: string | undefined;
  token: string;
  appId: string;
  appName?: string | undefined;
  appVersion?: string | undefined;
  instanceId: string;
  pid?: number | undefined;
  windowTitle?: string | undefined;
  focused?: boolean | undefined;
  /** Inject a WebSocket factory (tests). Defaults to globalThis.WebSocket. */
  wsFactory?: ((url: string, protocols: string[]) => WebSocket) | undefined;
  telegraphMs?: number | undefined;
}

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void; timer: ReturnType<typeof setTimeout> };
type ToolHandler = (
  args: unknown,
  ctx: {
    signal: AbortSignal;
    /** Stream `a2g.tool.progress` for long-running / async_job tools (§5.5). */
    reportProgress?: ((p: { jobId?: string; progress: number; message?: string }) => void) | undefined;
  },
) => Promise<unknown>;
type NotificationHandler = (params: unknown) => void;

interface RegisteredTool {
  desc: ToolDesc;
  handler: ToolHandler;
  tier: TierOpt;
  visualMode: VisualMode;
  defaultCursorHint?: CursorHint | undefined;
  target: HTMLElement | null;
  locateTarget?: ((args: unknown) => HTMLElement | null) | undefined;
  makeUndo?: ((args: unknown) => (() => void | Promise<void>) | undefined) | undefined;
}

const REQ_TIMEOUT_MS = 30_000;

export class A2GClient {
  readonly url: string;
  private ws: WebSocket | null = null;
  private readonly opts: Omit<A2GClientOpts, "url"> & { url: string };
  private seq = 1;
  private pending = new Map<string, Pending>();
  private notifHandlers = new Map<string, Set<NotificationHandler>>();
  private tools = new Map<string, RegisteredTool>();
  private cancels = new Map<string, AbortController>();
  /**
   * True while a tool handler runs (routeRequest invoke path). React bindings
   * read this at setState call time so agent-caused mutations are attributed
   * `origin:"agent"` — otherwise every echo would look human and instantly
   * supersede the broker LIFO entry the call just created.
   */
  insideToolHandler = false;
  /** Topics registered via registerEvent (for reconnect resync). */
  private eventDescs = new Map<string, EventDesc>();
  /** State mount meta by full URI (for reconnect resync). */
  private stateMeta = new Map<string, { name: string; description?: string | undefined; schema?: Record<string, unknown> | undefined }>();
  /** Optional DOM target resolvers for registered states (used by `a2g.ui.locate`). */
  private stateTargets = new Map<string, { target?: HTMLElement | null | undefined; getTarget?: (() => HTMLElement | null) | undefined }>();
  /** True once register() has succeeded: later dials (reconnects) resync. */
  private hasRegistered = false;
  readonly capabilities: CapabilityBatcher;
  readonly states = new StateSync();
  readonly undo = new UndoRegistry();
  private closed = false;
  private reconnectAttempt = 0;
  /** Dial generation: stale dials (StrictMode remount, close-then-connect
   * races) must never claim `this.ws` or trigger reconnects. */
  private gen = 0;
  status: "connecting" | "ready" | "reconnecting" | "error" = "connecting";
  private statusListeners = new Set<(s: A2GClient["status"]) => void>();

  constructor(opts: A2GClientOpts) {
    const url = opts.url ?? "ws://127.0.0.1:4120/v1/a2g";
    // Tokens are pasted from the session.token file (trailing newline) or
    // env vars — always trim; an all-whitespace token fails fast at dial.
    const token = opts.token.trim();
    this.opts = { ...opts, url, token };
    this.url = url;
    this.capabilities = new CapabilityBatcher(
      `a2g://${this.opts.appId}/${this.opts.instanceId}`,
      (patch) => this.notify("a2g.capabilities.patch", patch),
    );
  }

  onStatus(fn: (s: A2GClient["status"]) => void): () => void {
    this.statusListeners.add(fn);
    return () => void this.statusListeners.delete(fn);
  }

  private setStatus(s: A2GClient["status"]): void {
    this.status = s;
    for (const fn of this.statusListeners) fn(s);
  }

  canonicalInstanceUri(): string {
    return `a2g://${this.opts.appId}/${this.opts.instanceId}`;
  }

  onNotification(method: string, fn: NotificationHandler): () => void {
    let set = this.notifHandlers.get(method);
    if (!set) {
      set = new Set();
      this.notifHandlers.set(method, set);
    }
    set.add(fn);
    return () => void set.delete(fn);
  }

  private emitNotification(method: string, params: unknown): void {
    for (const fn of this.notifHandlers.get(method) ?? []) fn(params);
  }

  async connect(): Promise<void> {
    this.closed = false;
    const g = ++this.gen;
    await this.dial(g);
  }

  private dial(g: number): Promise<void> {
    return new Promise((resolve, reject) => {
      const factory =
        this.opts.wsFactory ??
        ((url: string, protocols: string[]): WebSocket => new (globalThis as unknown as { WebSocket: new (u: string, p: string[]) => WebSocket }).WebSocket(url, protocols));
      let ws: WebSocket;
      try {
        ws = factory(this.url, ["a2g.v1", `token.${this.opts.token}`]);
      } catch (e) {
        reject(e);
        return;
      }
      const stale = (): boolean => this.closed || g !== this.gen;
      const to = setTimeout(() => reject(a2gError(-32005, "WS connect timeout")), 10_000);
      ws.onopen = () => {
        clearTimeout(to);
        if (stale()) {
          // Lost the race (unmounted / superseded by a newer dial): never
          // claim the socket, just close it so no ghost connection lingers.
          try {
            ws.close();
          } catch {
            /* ignore */
          }
          reject(a2gError(-32005, "WS connect superseded"));
          return;
        }
        this.ws = ws;
        this.reconnectAttempt = 0;
        this.setStatus("ready");
        // A redial after a drop must restore the broker-side session (same
        // instance, new conn) or emits flow while discovery is empty.
        const resync = this.hasRegistered ? this.resyncSession().catch(() => undefined) : Promise.resolve();
        void resync.then(() => resolve());
      };
      ws.onerror = () => {
        clearTimeout(to);
        if (stale()) {
          reject(a2gError(-32005, "WS connect failed"));
          return;
        }
        if (!this.ws) reject(a2gError(-32005, "WS connect failed"));
        else this.scheduleReconnect();
      };
      ws.onclose = () => {
        if (stale()) return;
        if (this.ws === ws) this.ws = null;
        this.scheduleReconnect();
      };
      ws.onmessage = (ev: MessageEvent) => {
        if (stale()) return;
        void this.route(String((ev as MessageEvent).data));
      };
    });
  }

  private scheduleReconnect(): void {
    if (this.closed) return;
    const g = this.gen;
    this.setStatus("reconnecting");
    this.reconnectAttempt += 1;
    if (this.reconnectAttempt > 10) {
      this.setStatus("error");
      return;
    }
    const backoff = Math.min(10_000, 500 * 2 ** (this.reconnectAttempt - 1)) + Math.random() * 200;
    setTimeout(() => {
      if (this.closed || g !== this.gen) return;
      this.dial(g).catch(() => this.scheduleReconnect());
    }, backoff);
  }

  async register(): Promise<unknown> {
    const manifest = {
      protocolVersion: "0.3.0",
      appId: this.opts.appId,
      appName: this.opts.appName ?? this.opts.appId,
      ...(this.opts.appVersion ? { appVersion: this.opts.appVersion } : {}),
      instanceId: this.opts.instanceId,
      pid: this.opts.pid ?? 0,
      windowTitle: this.opts.windowTitle ?? "",
      focused: this.opts.focused ?? true,
      capabilities: { tools: [], states: [], events: [] as unknown[] },
    };
    const result = await this.invoke("a2g.session.register", { manifest });
    this.hasRegistered = true;
    // Publish everything mounted so far: child effects (tools/states) run
    // before the parent's connect effect, so the batched patch flushed while
    // the socket was still down and was dropped. Without this snapshot the
    // app registers with empty capabilities and `inspect` shows nothing.
    this.publishSnapshot();
    return result;
  }

  /** Re-publish the FULL current capability set + live state snapshots. */
  publishSnapshot(): void {
    const toolsAdded = [...this.tools.values()].map((t) => t.desc);
    const statesAdded = this.states.listStates().map((s) => {
      const meta = this.stateMeta.get(s.uri);
      const name = meta?.name ?? s.uri.split("/states/").pop() ?? s.uri;
      return {
        name,
        uri: s.uri,
        description: meta?.description ?? name,
        schema: meta?.schema ?? { type: "object" },
        revision: s.revision,
        initialSnapshot: s.snapshot,
      };
    });
    const eventsAdded = [...this.eventDescs.values()];
    if (toolsAdded.length === 0 && statesAdded.length === 0 && eventsAdded.length === 0) return;
    this.notify("a2g.capabilities.patch", {
      instanceUri: this.canonicalInstanceUri(),
      toolsAdded,
      toolsRemoved: [],
      statesAdded,
      statesRemoved: [],
      eventsAdded,
      eventsRemoved: [],
    });
  }

  /**
   * Re-establish broker-side session after a reconnect: re-register (same
   * canonical instance, new conn) then re-publish the FULL current capability
   * set + live state snapshots. Without this, a dropped socket that redials
   * can emit events while `apps ls` is empty and invokes fail `-32005`.
   */
  private async resyncSession(): Promise<void> {
    // register() re-publishes the full snapshot on success.
    await this.register().catch(() => undefined);
  }

  invoke(method: string, params?: unknown): Promise<unknown> {
    const ws = this.ws;
    if (!ws || ws.readyState !== 1) return Promise.reject(a2gError(-32005, "not connected"));
    const id = `c-${this.seq++}`;
    const line = JSON.stringify({ jsonrpc: "2.0", id, method, params: params ?? {} });
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(String(id));
        reject(a2gError(-32005, `request ${String(id)} timed out`));
      }, REQ_TIMEOUT_MS);
      this.pending.set(String(id), { resolve, reject, timer });
      ws.send(line);
    });
  }

  notify(method: string, params?: unknown): void {
    const ws = this.ws;
    if (!ws || ws.readyState !== 1) return;
    ws.send(JSON.stringify({ jsonrpc: "2.0", method, params: params ?? {} }));
  }

  registerTool(
    name: string,
    handler: ToolHandler,
    opts?: {
      description?: string;
      tier?: TierOpt;
      visualMode?: VisualMode;
      defaultCursorHint?: CursorHint;
      executionMode?: string;
      undoable?: boolean;
      inputSchema?: Record<string, unknown>;
      outputSchema?: Record<string, unknown>;
      target?: HTMLElement | null;
      locateTarget?: (args: unknown) => HTMLElement | null;
      makeUndo?: (args: unknown) => (() => void | Promise<void>) | undefined;
    },
  ): void {
    const tier = opts?.tier ?? "mutate";
    const visualMode = opts?.visualMode ?? (tier === "read" ? "fast" : tier === "destructive" ? "confirm" : "telegraph");
    const desc: ToolDesc = {
      name,
      description: opts?.description ?? name,
      tier,
      defaultVisualMode: visualMode,
      ...(opts?.defaultCursorHint !== undefined ? { defaultCursorHint: opts.defaultCursorHint } : {}),
      executionMode: opts?.executionMode ?? "sync",
      undoable: opts?.undoable ?? false,
      inputSchema: opts?.inputSchema ?? { type: "object" },
      ...(opts?.outputSchema !== undefined ? { outputSchema: opts.outputSchema } : {}),
    };
    this.tools.set(`${this.canonicalInstanceUri()}/tools/${name}`, {
      desc,
      handler,
      tier,
      visualMode,
      defaultCursorHint: opts?.defaultCursorHint,
      target: opts?.target ?? null,
      locateTarget: opts?.locateTarget,
      makeUndo: opts?.makeUndo,
    });
    this.capabilities.registerTool(desc);
  }

  unregisterTool(name: string): void {
    this.tools.delete(`${this.canonicalInstanceUri()}/tools/${name}`);
    this.capabilities.unregisterTool(name);
  }

  registerState(
    name: string,
    snapshot: unknown,
    opts?: {
      description?: string;
      schema?: Record<string, unknown>;
      revision?: number;
      target?: HTMLElement | null;
      getTarget?: () => HTMLElement | null;
    },
  ): string {
    const uri = `${this.canonicalInstanceUri()}/states/${name}`;
    const desc: StateDesc = {
      name,
      uri,
      description: opts?.description ?? name,
      schema: opts?.schema ?? { type: "object" },
      revision: opts?.revision ?? 1,
      initialSnapshot: snapshot,
    };
    this.stateMeta.set(uri, {
      name,
      ...(opts?.description !== undefined ? { description: opts.description } : {}),
      ...(opts?.schema !== undefined ? { schema: opts.schema } : {}),
    });
    if (opts?.target !== undefined || opts?.getTarget !== undefined) {
      this.stateTargets.set(uri, { target: opts?.target, getTarget: opts?.getTarget });
    }
    this.states.registerState(uri, snapshot, desc.revision);
    this.capabilities.registerState(desc);
    return uri;
  }

  setStateByName(name: string, next: unknown, stateOpts?: { origin?: "human" | "agent" | "system"; debounceMs?: number }): StateDelta | null {
    const uri = `${this.canonicalInstanceUri()}/states/${name}`;
    return this.states.setState(uri, next, {
      ...stateOpts,
      emit: (d) => this.notify("a2g.state.delta", d),
    });
  }

  registerEvent(topic: string, opts?: { description?: string; payloadSchema?: Record<string, unknown> }): (payload: unknown) => void {
    const desc: EventDesc = {
      topic: `${this.canonicalInstanceUri()}/events/${topic}`,
      description: opts?.description ?? topic,
      payloadSchema: opts?.payloadSchema ?? { type: "object" },
    };
    this.eventDescs.set(desc.topic, desc);
    this.capabilities.registerEvent(desc);
    return (payload: unknown) =>
      this.notify("a2g.events.emit", { topic: desc.topic, timestamp: Date.now(), payload });
  }

  /** Emit a built-in window lifecycle event (§10.5). */
  emitWindowFocus(focused: boolean): void {
    this.notify("a2g.events.emit", {
      topic: `${this.canonicalInstanceUri()}/events/window.focus_changed`,
      timestamp: Date.now(),
      payload: { focused, timestamp: Date.now() },
    });
  }

  /** Emit `window.state_changed` (§10.5). */
  emitWindowState(previousState: string, state: string): void {
    this.notify("a2g.events.emit", {
      topic: `${this.canonicalInstanceUri()}/events/window.state_changed`,
      timestamp: Date.now(),
      payload: { previousState, state },
    });
  }

  /** Emit `window.bounds_changed` (§10.5, debounced 250ms by the caller). */
  emitWindowBounds(bounds: unknown, displayId = "display-primary", snapZone: unknown = null): void {
    this.notify("a2g.events.emit", {
      topic: `${this.canonicalInstanceUri()}/events/window.bounds_changed`,
      timestamp: Date.now(),
      payload: { bounds, displayId, snapZone },
    });
  }

  /**
   * Auto-emit the three §10.5 window events in browsers (focus/blur,
   * resize with 250ms debounce, visibilitychange). No-op headless.
   * Returns an untrack function.
   */
  trackWindow(): () => void {
    if (typeof globalThis.window === "undefined" || typeof globalThis.document === "undefined") {
      return () => undefined;
    }
    const w = globalThis.window as Window & typeof globalThis;
    const onFocus = (): void => this.emitWindowFocus(true);
    const onBlur = (): void => this.emitWindowFocus(false);
    let boundsTimer: ReturnType<typeof setTimeout> | undefined;
    const onResize = (): void => {
      if (boundsTimer) clearTimeout(boundsTimer);
      boundsTimer = setTimeout(() => {
        this.emitWindowBounds(
          { x: w.screenX ?? 0, y: w.screenY ?? 0, width: w.innerWidth, height: w.innerHeight },
          "display-primary",
          null,
        );
      }, 250);
    };
    const onVis = (): void => {
      const hidden = (globalThis.document as Document).hidden;
      if (typeof hidden === "boolean") this.emitWindowFocus(!hidden);
    };
    w.addEventListener?.("focus", onFocus);
    w.addEventListener?.("blur", onBlur);
    w.addEventListener?.("resize", onResize);
    (globalThis.document as Document).addEventListener?.("visibilitychange", onVis);
    // Emit the initial state so controllers see focus without waiting.
    this.emitWindowFocus(!(globalThis.document as Document).hidden);
    return () => {
      w.removeEventListener?.("focus", onFocus);
      w.removeEventListener?.("blur", onBlur);
      w.removeEventListener?.("resize", onResize);
      (globalThis.document as Document).removeEventListener?.("visibilitychange", onVis);
      if (boundsTimer) clearTimeout(boundsTimer);
    };
  }

  private async route(text: string): Promise<void> {
    let msg: { id?: RpcId; method?: string; params?: unknown; result?: unknown; error?: { code: number; message: string; data?: unknown } };
    try {
      msg = JSON.parse(text) as typeof msg;
    } catch {
      this.sendRaw({ jsonrpc: "2.0", id: 0, error: { code: -32700, message: "Parse error" } });
      return;
    }
    if (msg.method && msg.id !== undefined) {
      await this.routeRequest(msg.id, msg.method, msg.params);
      return;
    }
    if (msg.method) {
      this.routeNotification(msg.method, msg.params);
      return;
    }
    if (msg.id !== undefined) {
      const key = String(msg.id);
      const p = this.pending.get(key);
      if (!p) return;
      this.pending.delete(key);
      clearTimeout(p.timer);
      if (msg.error) {
        const e = a2gError(msg.error.code, msg.error.message, (msg.error as { data?: unknown }).data) as A2GError;
        p.reject(e);
      } else {
        p.resolve(msg.result);
      }
    }
  }

  private sendRaw(v: unknown): void {
    try {
      this.ws?.send(JSON.stringify(v));
    } catch {
      /* ignore */
    }
  }

  private async routeRequest(id: RpcId, method: string, params: unknown): Promise<void> {
    try {
      if (method === "a2g.session.ping") {
        this.sendRaw({ jsonrpc: "2.0", id, result: { ok: true } });
        return;
      }
      if (method === "a2g.tool.invoke") {
        const p = params as { target: string; arguments: unknown; executionContext?: { visualMode?: VisualMode; surfacePolicy?: string; reason?: string } };
        const tool = this.tools.get(p.target);
        if (!tool) {
          this.sendRaw({ jsonrpc: "2.0", id, error: { code: -32001, message: `ElementNotMounted: ${p.target}` } });
          return;
        }
        const callId = String(id);
        const controller = new AbortController();
        this.cancels.set(callId, controller);
        const startedAt = Date.now();
        const execMode = p.executionContext?.visualMode ?? tool.visualMode;
        // Progress streaming (§5.5): handlers call reportProgress to emit
        // `a2g.tool.progress` with the broker correlation id.
        const reportProgress = (prog: { jobId?: string; progress: number; message?: string }): void => {
          this.notify("a2g.tool.progress", {
            requestId: callId,
            ...(prog.jobId !== undefined ? { jobId: prog.jobId } : {}),
            progress: prog.progress,
            ...(prog.message !== undefined ? { message: prog.message } : {}),
          });
        };
        this.insideToolHandler = true;
        try {
          const resolvedTarget = tool.locateTarget ? tool.locateTarget(p.arguments) : tool.target;
          const { value, effectiveVisualMode } = await executeWithVisual({
            target: resolvedTarget,
            visualMode: execMode,
            surfacePolicy: p.executionContext?.surfacePolicy,
            reason: p.executionContext?.reason,
            tier: tool.tier,
            telegraphMs: this.opts.telegraphMs,
            handler: (signal) => {
              const linked = new AbortController();
              const onAbort = (): void => linked.abort();
              controller.signal.addEventListener("abort", onAbort, { once: true });
              signal.addEventListener("abort", onAbort, { once: true });
              return Promise.resolve(
                tool.handler(p.arguments, { signal: linked.signal, reportProgress }) as Promise<unknown>,
              );
            },
            undo: undefined,
          });
          const undoFromResult = (v: unknown): (() => void | Promise<void>) | undefined => {
            if (typeof v === "object" && v !== null && "undo" in v) {
              const u = (v as { undo?: unknown }).undo;
              if (typeof u === "function") return u as () => void | Promise<void>;
            }
            return undefined;
          };
          const dataOf = (v: unknown): unknown => {
            if (typeof v === "object" && v !== null && "data" in v && "undo" in v) {
              return (v as { data?: unknown }).data ?? null;
            }
            return v ?? null;
          };
          const acceptedOf = (
            v: unknown,
          ): { jobId: string; completionTopic?: string } | undefined => {
            if (typeof v !== "object" || v === null) return undefined;
            const o = v as { status?: unknown; jobId?: unknown; completionTopic?: unknown };
            if (o.status !== "accepted" || typeof o.jobId !== "string") return undefined;
            return {
              jobId: o.jobId,
              ...(typeof o.completionTopic === "string" ? { completionTopic: o.completionTopic } : {}),
            };
          };
          const undoFn = undoFromResult(value) ?? tool.makeUndo?.(p.arguments);
          let actionId: string | undefined;
          let undoAvailable = false;
          if (undoFn) {
            actionId = `act-${Date.now().toString(36)}${Math.floor(Math.random() * 1e4)}`;
            const captured = undoFn;
            this.undo.push(actionId, captured);
            undoAvailable = true;
            // §8.2 step 6: post-execution rollback affordance (4000ms). The
            // synchronizer can't show it (opts.undo is unknown until the
            // handler returns), so the client triggers the toast here.
            if (effectiveVisualMode === "telegraph" || effectiveVisualMode === "confirm") {
              const toolName = p.target.split("/").pop() ?? "target";
              try {
                showUndoToast(() => void captured(), 4000, `Agent updated ${toolName}`);
              } catch {
                /* headless: ignore */
              }
            }
          }
          const accepted = acceptedOf(value);
          // Async jobs (§5.3): handler returned accepted+jobId; report it
          // verbatim instead of forcing completed.
          if (accepted ?? tool.desc.executionMode === "async_job") {
            const jobId =
              accepted?.jobId ?? `job-${Date.now().toString(36)}${Math.floor(Math.random() * 1e4)}`;
            const completionTopic =
              accepted?.completionTopic ??
              `${this.canonicalInstanceUri()}/events/job.completed`;
            this.sendRaw({
              jsonrpc: "2.0",
              id,
              result: {
                status: "accepted",
                resolvedInstance: this.canonicalInstanceUri(),
                ...(actionId ? { actionId } : {}),
                jobId,
                completionTopic,
              },
            });
            return;
          }
          this.sendRaw({
            jsonrpc: "2.0",
            id,
            result: {
              status: "completed",
              resolvedInstance: this.canonicalInstanceUri(),
              ...(actionId ? { actionId } : {}),
              undoAvailable,
              durationMs: Date.now() - startedAt,
              data: dataOf(value),
            },
          });
        } catch (e) {
          const err = e as A2GError;
          this.sendRaw({
            jsonrpc: "2.0",
            id,
            error: { code: typeof err?.code === "number" ? err.code : -32005, message: err?.message ?? "invoke failed" },
          });
        } finally {
          this.insideToolHandler = false;
          this.cancels.delete(callId);
        }
        return;
      }
      if (method === "a2g.tool.undo") {
        const p = params as { actionId: string };
        const ok = await this.undo.popAndUndo(p.actionId);
        if (!ok) {
          this.sendRaw({ jsonrpc: "2.0", id, error: { code: -32004, message: "UndoUnavailable" } });
          return;
        }
        this.sendRaw({ jsonrpc: "2.0", id, result: { reverted: true, actionId: p.actionId } });
        return;
      }
      if (method === "a2g.state.snapshot") {
        const p = params as { uri: string };
        const snap = this.states.snapshotOf(p.uri);
        if (!snap) {
          this.sendRaw({ jsonrpc: "2.0", id, error: { code: -32001, message: `unknown state ${p.uri}` } });
          return;
        }
        this.sendRaw({ jsonrpc: "2.0", id, result: snap });
        return;
      }
      if (method === "a2g.ui.locate") {
        const p = params as { target: string; arguments?: unknown; scrollIntoView?: boolean };
        const tool = this.tools.get(p.target);
        let el: HTMLElement | null = null;
        let cursorHint: CursorHint | undefined;
        if (tool) {
          el = tool.locateTarget ? tool.locateTarget(p.arguments) : tool.target;
          cursorHint = tool.defaultCursorHint;
        } else {
          const st = this.stateTargets.get(p.target);
          if (st) el = st.getTarget ? st.getTarget() : (st.target ?? null);
        }
        const res: UiLocateResult = await locateDomElement(el, {
          scrollIntoView: p.scrollIntoView,
          cursorHint,
        });
        this.sendRaw({ jsonrpc: "2.0", id, result: res });
        return;
      }
      this.sendRaw({ jsonrpc: "2.0", id, error: { code: -32601, message: `unknown method ${method}` } });
    } catch (e) {
      const err = e as Error;
      this.sendRaw({ jsonrpc: "2.0", id, error: { code: -32005, message: err.message } });
    }
  }

  private routeNotification(method: string, params: unknown): void {
    if (method === "a2g.tool.cancel") {
      const p = params as { requestId?: string };
      if (p?.requestId && this.cancels.has(String(p.requestId))) {
        this.cancels.get(String(p.requestId))?.abort();
      }
      return;
    }
    if (method === "a2g.state.snapshot") {
      // Broker resync broadcast (defensive): ignore, per-request path handles it.
      return;
    }
    this.emitNotification(method, params);
  }

  async close(): Promise<void> {
    this.closed = true;
    this.gen += 1; // invalidate in-flight dials so a late onopen can't claim ws
    this.capabilities.flushSync();
    try {
      (this.ws as WebSocket | null)?.close();
    } catch {
      /* ignore */
    }
    this.ws = null;
    for (const [, p] of this.pending) {
      clearTimeout(p.timer);
      p.reject(a2gError(-32005, "client closed"));
    }
    this.pending.clear();
  }
}
