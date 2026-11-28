import { ConnectionManager } from "../transport/connection.js";
import { UndoManager } from "./undo-manager.js";
import type {
  CapabilityTier,
  EventDesc,
  StateDesc,
  ToolContext,
  ToolDesc,
  ToolHandler,
  UndoFn,
  VisualMode,
} from "./types.js";

export interface A2GBridgeOptions {
  appId?: string;
  appName?: string;
  appVersion?: string;
  instanceId?: string;
  pid?: number;
  windowTitle?: string;
  focused?: boolean;
}

export class A2GBridge {
  readonly appId: string;
  readonly appName: string;
  readonly appVersion: string;
  readonly instanceId: string;
  readonly pid: number;
  windowTitle: string;
  focused: boolean;

  readonly undo = new UndoManager();
  private seq = 1;
  private pending = new Map<string | number, { resolve: (v: unknown) => void; reject: (e: unknown) => void; timer: ReturnType<typeof setTimeout> }>();
  private tools = new Map<string, { desc: ToolDesc; handler: ToolHandler }>();
  private states = new Map<string, { desc: StateDesc; snapshot: unknown }>();
  private events = new Map<string, EventDesc>();
  private activeCancels = new Map<string, AbortController>();
  private hasRegistered = false;

  constructor(
    readonly connection: ConnectionManager,
    opts?: A2GBridgeOptions,
  ) {
    this.appId = opts?.appId ?? "com.microsoft.vscode";
    this.appName = opts?.appName ?? "Visual Studio Code";
    this.appVersion = opts?.appVersion ?? "1.85.0";
    this.instanceId = opts?.instanceId ?? `win-${process.pid}`;
    this.pid = opts?.pid ?? process.pid;
    this.windowTitle = opts?.windowTitle ?? "Visual Studio Code";
    this.focused = opts?.focused ?? true;

    this.connection.onMessage((line) => {
      void this.handleMessage(line);
    });

    this.connection.onStatusChange((status) => {
      if (status === "ready") {
        void this.registerAndSync();
      } else {
        this.hasRegistered = false;
      }
    });
  }

  get canonicalInstanceUri(): string {
    return `a2g://${this.appId}/${this.instanceId}`;
  }

  registerTool(
    name: string,
    handler: ToolHandler,
    opts: {
      description: string;
      tier?: CapabilityTier;
      defaultVisualMode?: VisualMode;
      undoable?: boolean;
      inputSchema?: Record<string, unknown>;
      outputSchema?: Record<string, unknown>;
    },
  ): void {
    const tier = opts.tier ?? "mutate";
    const defaultVisualMode =
      opts.defaultVisualMode ?? (tier === "read" ? "fast" : tier === "destructive" ? "confirm" : "telegraph");
    const desc: ToolDesc = {
      name,
      description: opts.description,
      tier,
      defaultVisualMode,
      executionMode: "sync",
      undoable: opts.undoable ?? false,
      inputSchema: opts.inputSchema ?? { type: "object" },
      ...(opts.outputSchema ? { outputSchema: opts.outputSchema } : {}),
    };
    this.tools.set(`${this.canonicalInstanceUri}/tools/${name}`, { desc, handler });
    if (this.hasRegistered) {
      this.publishPatch({ toolsAdded: [desc], toolsRemoved: [] });
    }
  }

  registerState(
    name: string,
    initialSnapshot: unknown,
    opts: { description: string; schema?: Record<string, unknown> },
  ): string {
    const uri = `${this.canonicalInstanceUri}/states/${name}`;
    const desc: StateDesc = {
      name,
      uri,
      description: opts.description,
      schema: opts.schema ?? { type: "object" },
      revision: 1,
      initialSnapshot,
    };
    this.states.set(uri, { desc, snapshot: initialSnapshot });
    if (this.hasRegistered) {
      this.publishPatch({ statesAdded: [desc], statesRemoved: [] });
    }
    return uri;
  }

  setState(name: string, next: unknown): void {
    const uri = `${this.canonicalInstanceUri}/states/${name}`;
    const item = this.states.get(uri);
    if (!item) return;

    item.desc.revision += 1;
    item.snapshot = next;

    this.notify("a2g.state.delta", {
      stateUri: uri,
      fromRevision: item.desc.revision - 1,
      toRevision: item.desc.revision,
      patch: [
        {
          op: "replace",
          path: "",
          value: next,
        },
      ],
      timestamp: Date.now(),
    });
  }

  getStateSnapshot(uri: string): unknown | undefined {
    return this.states.get(uri)?.snapshot;
  }

  registerEvent(
    topic: string,
    opts: { description: string; payloadSchema?: Record<string, unknown> },
  ): (payload: unknown) => void {
    const fullTopic = `${this.canonicalInstanceUri}/events/${topic}`;
    const desc: EventDesc = {
      topic: fullTopic,
      description: opts.description,
      payloadSchema: opts.payloadSchema ?? { type: "object" },
    };
    this.events.set(fullTopic, desc);
    if (this.hasRegistered) {
      this.publishPatch({ eventsAdded: [desc], eventsRemoved: [] });
    }
    return (payload: unknown) => {
      this.notify("a2g.events.emit", {
        topic: fullTopic,
        timestamp: Date.now(),
        payload,
      });
    };
  }

  emitEvent(topic: string, payload: unknown): void {
    const fullTopic = topic.startsWith("a2g://") ? topic : `${this.canonicalInstanceUri}/events/${topic}`;
    this.notify("a2g.events.emit", {
      topic: fullTopic,
      timestamp: Date.now(),
      payload,
    });
  }

  sendRaw(v: unknown): void {
    try {
      void this.connection.send(JSON.stringify(v));
    } catch {
      /* ignore */
    }
  }

  notify(method: string, params?: unknown): void {
    this.sendRaw({ jsonrpc: "2.0", method, params: params ?? {} });
  }

  invoke(method: string, params?: unknown): Promise<unknown> {
    const id = `c-${this.seq++}`;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`RPC timeout for ${method} (${id})`));
      }, 30_000);

      this.pending.set(id, { resolve, reject, timer });
      this.sendRaw({ jsonrpc: "2.0", id, method, params: params ?? {} });
    });
  }

  private async registerAndSync(): Promise<void> {
    try {
      const manifest = {
        protocolVersion: "0.3.0",
        appId: this.appId,
        appName: this.appName,
        appVersion: this.appVersion,
        instanceId: this.instanceId,
        pid: this.pid,
        windowTitle: this.windowTitle,
        focused: this.focused,
        capabilities: { tools: [], states: [], events: [] },
      };

      await this.invoke("a2g.session.register", { manifest });
      this.hasRegistered = true;
      this.publishFullCapabilities();
    } catch (e) {
      console.error("Session registration failed:", e);
    }
  }

  private publishFullCapabilities(): void {
    const toolsAdded = [...this.tools.values()].map((t) => t.desc);
    const statesAdded = [...this.states.values()].map((s) => s.desc);
    const eventsAdded = [...this.events.values()];

    this.notify("a2g.capabilities.patch", {
      instanceUri: this.canonicalInstanceUri,
      toolsAdded,
      toolsRemoved: [],
      statesAdded,
      statesRemoved: [],
      eventsAdded,
      eventsRemoved: [],
    });
  }

  private publishPatch(patch: {
    toolsAdded?: ToolDesc[];
    toolsRemoved?: string[];
    statesAdded?: StateDesc[];
    statesRemoved?: string[];
    eventsAdded?: EventDesc[];
    eventsRemoved?: string[];
  }): void {
    this.notify("a2g.capabilities.patch", {
      instanceUri: this.canonicalInstanceUri,
      toolsAdded: patch.toolsAdded ?? [],
      toolsRemoved: patch.toolsRemoved ?? [],
      statesAdded: patch.statesAdded ?? [],
      statesRemoved: patch.statesRemoved ?? [],
      eventsAdded: patch.eventsAdded ?? [],
      eventsRemoved: patch.eventsRemoved ?? [],
    });
  }

  private async handleMessage(text: string): Promise<void> {
    let msg: any;
    try {
      msg = JSON.parse(text);
    } catch {
      this.sendRaw({ jsonrpc: "2.0", id: 0, error: { code: -32700, message: "Parse error" } });
      return;
    }

    // Response correlation
    if (msg.id !== undefined && msg.method === undefined) {
      const p = this.pending.get(msg.id);
      if (p) {
        this.pending.delete(msg.id);
        clearTimeout(p.timer);
        if (msg.error) p.reject(new Error(msg.error.message));
        else p.resolve(msg.result);
      }
      return;
    }

    // Inbound Request
    if (msg.id !== undefined && msg.method) {
      await this.handleRequest(msg.id, msg.method, msg.params);
      return;
    }

    // Inbound Notification
    if (msg.method) {
      this.handleNotification(msg.method, msg.params);
    }
  }

  private async handleRequest(id: string | number, method: string, params: any): Promise<void> {
    if (method === "a2g.session.ping") {
      this.sendRaw({ jsonrpc: "2.0", id, result: { ok: true } });
      return;
    }

    if (method === "a2g.tool.invoke") {
      const tool = this.tools.get(params?.target);
      if (!tool) {
        this.sendRaw({
          jsonrpc: "2.0",
          id,
          error: { code: -32001, message: `ElementNotMounted: ${params?.target}` },
        });
        return;
      }

      const callId = String(id);
      const controller = new AbortController();
      this.activeCancels.set(callId, controller);
      const start = Date.now();

      const toolCtx: ToolContext = {
        signal: controller.signal,
        reportProgress: (prog) => {
          this.notify("a2g.tool.progress", {
            requestId: callId,
            progress: prog.progress,
            message: prog.message,
          });
        },
      };

      try {
        const rawResult = await tool.handler(params?.arguments, toolCtx);
        let data: unknown = rawResult;
        let undoFn: UndoFn | undefined;

        if (typeof rawResult === "object" && rawResult !== null && "data" in rawResult) {
          data = (rawResult as { data: unknown }).data;
          if ("undo" in rawResult && typeof (rawResult as { undo: unknown }).undo === "function") {
            undoFn = (rawResult as { undo: UndoFn }).undo;
          }
        }

        let actionId: string | undefined;
        let undoAvailable = false;
        if (undoFn) {
          actionId = `act-${Date.now().toString(36)}-${Math.floor(Math.random() * 1e4)}`;
          this.undo.push(actionId, undoFn);
          undoAvailable = true;
        }

        this.sendRaw({
          jsonrpc: "2.0",
          id,
          result: {
            status: "completed",
            resolvedInstance: this.canonicalInstanceUri,
            ...(actionId ? { actionId } : {}),
            undoAvailable,
            durationMs: Date.now() - start,
            data: data ?? null,
          },
        });
      } catch (err: any) {
        const code = typeof err?.code === "number" ? err.code : -32005;
        this.sendRaw({
          jsonrpc: "2.0",
          id,
          error: { code, message: err?.message ?? "Tool invocation failed" },
        });
      } finally {
        this.activeCancels.delete(callId);
      }
      return;
    }

    if (method === "a2g.tool.undo") {
      const actionId = params?.actionId;
      if (!actionId || !(await this.undo.popAndUndo(actionId))) {
        this.sendRaw({
          jsonrpc: "2.0",
          id,
          error: { code: -32004, message: "UndoUnavailable" },
        });
        return;
      }
      this.sendRaw({
        jsonrpc: "2.0",
        id,
        result: { reverted: true, actionId },
      });
      return;
    }

    if (method === "a2g.state.snapshot") {
      const uri = params?.uri;
      const state = this.states.get(uri);
      if (!state) {
        this.sendRaw({
          jsonrpc: "2.0",
          id,
          error: { code: -32001, message: `unknown state ${uri}` },
        });
        return;
      }
      this.sendRaw({
        jsonrpc: "2.0",
        id,
        result: state.snapshot,
      });
      return;
    }

    this.sendRaw({
      jsonrpc: "2.0",
      id,
      error: { code: -32601, message: `Method not found: ${method}` },
    });
  }

  private handleNotification(method: string, params: any): void {
    if (method === "a2g.tool.cancel") {
      const reqId = params?.requestId;
      if (reqId && this.activeCancels.has(String(reqId))) {
        this.activeCancels.get(String(reqId))?.abort();
      }
    }
  }
}
