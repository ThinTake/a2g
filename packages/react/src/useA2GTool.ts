import { useEffect, useRef } from "react";
import type { VisualMode } from "@agentbus/core";
import { useAgentBus } from "./provider.js";

export interface ToolOpts<TArgs> {
  tier?: "read" | "mutate" | "destructive" | undefined;
  visualMode?: VisualMode | undefined;
  targetRef?: { current: HTMLElement | null } | undefined;
  undoable?: boolean | undefined;
  inputSchema?: Record<string, unknown> | undefined;
  makeUndo?: ((args: TArgs) => (() => void | Promise<void>) | undefined) | undefined;
}

/**
 * Mount/unmount tool + ref-stabilized handler. Capabilities re-patch only when
 * toolUri/tier/visualMode change — re-renders with a new closure send nothing.
 */
export function useA2GTool<TArgs = unknown, TResult = unknown>(
  toolUri: string,
  handler: (args: TArgs, ctx: { signal: AbortSignal }) => Promise<TResult>,
  opts?: ToolOpts<TArgs> | undefined,
): void {
  const client = useAgentBus();
  const handlerRef = useRef(handler);
  handlerRef.current = handler;
  const optsRef = useRef(opts);
  optsRef.current = opts;

  const tier = opts?.tier ?? "mutate";
  const visualMode = opts?.visualMode ?? (tier === "read" ? "fast" : tier === "destructive" ? "confirm" : "telegraph");

  useEffect(() => {
    const o = optsRef.current;
    client.registerTool(
      toolUri,
      ((args: unknown, ctx: { signal: AbortSignal }) =>
        (handlerRef.current as unknown as (a: unknown, c: { signal: AbortSignal }) => Promise<unknown>)(args, ctx)) as never,
      {
        ...(o?.tier !== undefined ? { tier: o.tier } : { tier }),
        ...(o?.visualMode !== undefined ? { visualMode: o.visualMode } : { visualMode }),
        ...(o?.undoable !== undefined ? { undoable: o.undoable } : {}),
        ...(o?.inputSchema !== undefined ? { inputSchema: o.inputSchema } : {}),
        target: o?.targetRef?.current ?? null,
        ...(o?.makeUndo !== undefined ? { makeUndo: o.makeUndo as (args: unknown) => (() => void | Promise<void>) | undefined } : {}),
      },
    );
    return () => client.unregisterTool(toolUri);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client, toolUri, tier, visualMode]);
}
