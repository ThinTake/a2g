// TauriBridge: Native-to-Webview bridge for Tauri v2 apps (§10, §13).

import type { ToolDesc } from "./capabilities.js";
import { locateDomElement } from "./visual/locate.js";
import { executeWithVisual, type TierOpt } from "./visual/synchronizer.js";
import { showUndoToast } from "./visual/overlay.js";
import type { CursorHint, VisualMode } from "./protocol.js";

export interface TauriInvokeFn {
  (cmd: string, args?: Record<string, unknown> | undefined): Promise<unknown>;
}

export interface TauriListenFn {
  (event: string, handler: (event: { payload: unknown }) => void): Promise<() => void>;
}

export interface TauriBridgeOpts {
  invoke?: TauriInvokeFn | undefined;
  listen?: TauriListenFn | undefined;
}

export interface RegisteredWebviewTool {
  desc: ToolDesc;
  handler: (args: unknown, ctx: { signal: AbortSignal }) => Promise<unknown>;
  tier: TierOpt;
  visualMode: VisualMode;
  defaultCursorHint?: CursorHint | undefined;
  target: HTMLElement | null;
  locateTarget?: ((args: unknown) => HTMLElement | null) | undefined;
  makeUndo?: ((args: unknown) => (() => void | Promise<void>) | undefined) | undefined;
}

export class TauriBridge {
  private invoke: TauriInvokeFn;
  private listen: TauriListenFn;
  private tools = new Map<string, RegisteredWebviewTool>();
  private undos = new Map<string, () => void | Promise<void>>();
  private unlistenFns: Array<() => void> = [];

  constructor(opts?: TauriBridgeOpts) {
    const tauri = (
      globalThis as unknown as {
        __TAURI__?: { core?: { invoke: TauriInvokeFn }; event?: { listen: TauriListenFn } };
      }
    ).__TAURI__;
    this.invoke =
      opts?.invoke ??
      tauri?.core?.invoke ??
      ((cmd) => Promise.reject(new Error(`Tauri invoke unavailable for ${cmd}`)));
    this.listen =
      opts?.listen ?? tauri?.event?.listen ?? (() => Promise.resolve(() => undefined));
  }

  async init(): Promise<void> {
    const unlistenInvoke = await this.listen("agentbus://invoke-tool", async (ev) => {
      const p = ev.payload as {
        requestId: string;
        target: string;
        arguments: unknown;
        visualMode?: VisualMode;
        reason?: string;
      };

      const tool = this.tools.get(p.target);
      if (!tool) {
        await this.invoke("plugin:agentbus|complete_tool_invoke", {
          requestId: p.requestId,
          error: { code: -32001, message: `ElementNotMounted: ${p.target}` },
        });
        return;
      }

      const controller = new AbortController();
      const execMode = p.visualMode ?? tool.visualMode;

      try {
        const resolvedTarget = tool.locateTarget ? tool.locateTarget(p.arguments) : tool.target;
        const { value, effectiveVisualMode } = await executeWithVisual({
          target: resolvedTarget,
          visualMode: execMode,
          reason: p.reason,
          tier: tool.tier,
          handler: (signal) => {
            const linked = new AbortController();
            const onAbort = () => linked.abort();
            controller.signal.addEventListener("abort", onAbort, { once: true });
            signal.addEventListener("abort", onAbort, { once: true });
            return tool.handler(p.arguments, { signal: linked.signal });
          },
        });

        const undoFromResult = (v: unknown): (() => void | Promise<void>) | undefined => {
          if (typeof v === "object" && v !== null && "undo" in v) {
            const u = (v as { undo?: unknown }).undo;
            if (typeof u === "function") return u as () => void | Promise<void>;
          }
          return undefined;
        };

        const undoFn = undoFromResult(value) ?? tool.makeUndo?.(p.arguments);
        let undoAvailable = false;
        if (undoFn) {
          undoAvailable = true;
          this.undos.set(p.target, undoFn);
          if (effectiveVisualMode === "telegraph" || effectiveVisualMode === "confirm") {
            try {
              showUndoToast(() => void undoFn(), 4000, `Agent updated ${p.target}`);
            } catch {
              /* ignore headless */
            }
          }
        }

        const data =
          typeof value === "object" && value !== null && "data" in value
            ? (value as { data: unknown }).data
            : value;

        await this.invoke("plugin:agentbus|complete_tool_invoke", {
          requestId: p.requestId,
          data: data ?? null,
          undoAvailable,
        });
      } catch (e: unknown) {
        const err = e as { code?: number; message?: string };
        await this.invoke("plugin:agentbus|complete_tool_invoke", {
          requestId: p.requestId,
          error: { code: err.code ?? -32005, message: err.message ?? "Invocation failed" },
        });
      }
    });

    const unlistenUndo = await this.listen("agentbus://undo-tool", async (ev) => {
      const p = ev.payload as { toolName: string };
      const fn = this.undos.get(p.toolName);
      if (fn) {
        this.undos.delete(p.toolName);
        await fn();
      }
    });

    const unlistenLocate = await this.listen("agentbus://locate-ui", async (ev) => {
      const p = ev.payload as {
        requestId: string;
        target: string;
        arguments?: unknown;
        scrollIntoView?: boolean;
      };
      const toolName = p.target.includes("/tools/")
        ? (p.target.split("/tools/").pop() ?? p.target)
        : p.target;
      const tool = this.tools.get(toolName) ?? this.tools.get(p.target);
      const el = tool ? (tool.locateTarget ? tool.locateTarget(p.arguments) : tool.target) : null;
      const result = await locateDomElement(el, {
        scrollIntoView: p.scrollIntoView,
        cursorHint: tool?.defaultCursorHint,
      });
      await this.invoke("plugin:agentbus|complete_ui_locate", {
        requestId: p.requestId,
        result,
      });
    });

    this.unlistenFns.push(unlistenInvoke, unlistenUndo, unlistenLocate);
  }

  registerTool(
    name: string,
    handler: (args: unknown, ctx: { signal: AbortSignal }) => Promise<unknown>,
    opts?: {
      description?: string;
      tier?: TierOpt;
      visualMode?: VisualMode;
      defaultCursorHint?: CursorHint;
      undoable?: boolean;
      target?: HTMLElement | null;
      locateTarget?: (args: unknown) => HTMLElement | null;
      makeUndo?: (args: unknown) => (() => void | Promise<void>) | undefined;
    },
  ): void {
    const tier = opts?.tier ?? "mutate";
    const visualMode =
      opts?.visualMode ??
      (tier === "read" ? "fast" : tier === "destructive" ? "confirm" : "telegraph");
    const desc: ToolDesc = {
      name,
      description: opts?.description ?? name,
      tier,
      defaultVisualMode: visualMode,
      ...(opts?.defaultCursorHint !== undefined ? { defaultCursorHint: opts.defaultCursorHint } : {}),
      executionMode: "sync",
      undoable: opts?.undoable ?? false,
      inputSchema: { type: "object" },
    };

    this.tools.set(name, {
      desc,
      handler,
      tier,
      visualMode,
      defaultCursorHint: opts?.defaultCursorHint,
      target: opts?.target ?? null,
      locateTarget: opts?.locateTarget,
      makeUndo: opts?.makeUndo,
    });

    void this.invoke("plugin:agentbus|register_webview_tools", { tools: [desc] });
  }

  destroy(): void {
    for (const unlisten of this.unlistenFns) {
      unlisten();
    }
    this.unlistenFns = [];
    this.tools.clear();
    this.undos.clear();
  }
}
