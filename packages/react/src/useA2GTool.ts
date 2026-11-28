import { useEffect, useRef } from "react";
import type { CursorHint, VisualMode } from "@agentbus/core";
import { useAgentBus } from "./provider.js";

export interface ToolOpts<TArgs> {
  tier?: "read" | "mutate" | "destructive" | undefined;
  /** Preferred; `defaultVisualMode` is accepted as a spec alias (§14). */
  visualMode?: VisualMode | undefined;
  defaultVisualMode?: VisualMode | undefined;
  defaultCursorHint?: CursorHint | undefined;
  description?: string | undefined;
  targetRef?: { current: HTMLElement | null } | undefined;
  locateTarget?: ((args: TArgs) => HTMLElement | null) | undefined;
  undoable?: boolean | undefined;
  inputSchema?: Record<string, unknown> | undefined;
  outputSchema?: Record<string, unknown> | undefined;
  executionMode?: string | undefined;
  makeUndo?: ((args: TArgs) => (() => void | Promise<void>) | undefined) | undefined;
}

export interface A2GToolSpec<TArgs = unknown, TResult = unknown> {
  name: string;
  description?: string | undefined;
  tier?: "read" | "mutate" | "destructive" | undefined;
  defaultVisualMode?: VisualMode | undefined;
  visualMode?: VisualMode | undefined;
  defaultCursorHint?: CursorHint | undefined;
  targetRef?: { current: HTMLElement | null } | undefined;
  locateTarget?: ((args: TArgs) => HTMLElement | null) | undefined;
  inputSchema?: Record<string, unknown> | undefined;
  outputSchema?: Record<string, unknown> | undefined;
  executionMode?: string | undefined;
  undoable?: boolean | undefined;
  makeUndo?: ((args: TArgs) => (() => void | Promise<void>) | undefined) | undefined;
  handler: (
    args: TArgs,
    ctx: { signal: AbortSignal; reportProgress?: (p: { jobId?: string; progress: number; message?: string }) => void },
  ) => Promise<TResult>;
}

type ToolCtx = {
  signal: AbortSignal;
  reportProgress?: ((p: { jobId?: string; progress: number; message?: string }) => void) | undefined;
};

/**
 * Mount/unmount tool + ref-stabilized handler. Capabilities re-patch only when
 * toolUri/tier/visualMode change — re-renders with a new closure send nothing.
 *
 * Spec form (§13): `useA2GTool({ name, description, tier, defaultVisualMode,
 * targetRef, inputSchema, handler })`. Legacy positional form
 * `useA2GTool(uri, handler, opts)` is still accepted.
 */
export function useA2GTool<TArgs = unknown, TResult = unknown>(spec: A2GToolSpec<TArgs, TResult>): void;
export function useA2GTool<TArgs = unknown, TResult = unknown>(
  toolUri: string,
  handler: (args: TArgs, ctx: ToolCtx) => Promise<TResult>,
  opts?: ToolOpts<TArgs> | undefined,
): void;
export function useA2GTool<TArgs = unknown, TResult = unknown>(
  toolUriOrSpec: string | A2GToolSpec<TArgs, TResult>,
  handlerOrUndefined?: ((args: TArgs, ctx: ToolCtx) => Promise<TResult>) | undefined,
  opts?: ToolOpts<TArgs> | undefined,
): void {
  const client = useAgentBus();
  const normalized = (
    typeof toolUriOrSpec === "string"
      ? { name: toolUriOrSpec, handler: handlerOrUndefined as (args: TArgs, ctx: ToolCtx) => Promise<TResult>, ...(opts ?? {}) }
      : (toolUriOrSpec as A2GToolSpec<TArgs, TResult>)
  ) as A2GToolSpec<TArgs, TResult>;
  const toolUri = normalized.name;
  const handler = normalized.handler;
  const handlerRef = useRef(handler);
  handlerRef.current = handler;
  const optsRef = useRef(normalized);
  optsRef.current = normalized;

  const tier = normalized.tier ?? "mutate";
  const visualMode =
    normalized.visualMode ??
    normalized.defaultVisualMode ??
    (tier === "read" ? "fast" : tier === "destructive" ? "confirm" : "telegraph");

  useEffect(() => {
    const o = optsRef.current;
    client.registerTool(
      toolUri,
      ((args: unknown, ctx: ToolCtx) =>
        (handlerRef.current as unknown as (a: unknown, c: ToolCtx) => Promise<unknown>)(args, ctx)) as never,
      {
        ...(o.description !== undefined ? { description: o.description } : { description: toolUri }),
        ...(o.tier !== undefined ? { tier: o.tier } : { tier }),
        ...(o.visualMode !== undefined || o.defaultVisualMode !== undefined
          ? { visualMode: (o.visualMode ?? o.defaultVisualMode) as VisualMode }
          : { visualMode: visualMode as VisualMode }),
        ...(o.defaultCursorHint !== undefined ? { defaultCursorHint: o.defaultCursorHint } : {}),
        ...(o.executionMode !== undefined ? { executionMode: o.executionMode } : {}),
        ...(o.undoable !== undefined ? { undoable: o.undoable } : {}),
        ...(o.inputSchema !== undefined ? { inputSchema: o.inputSchema } : {}),
        ...(o.outputSchema !== undefined ? { outputSchema: o.outputSchema } : {}),
        target: o.targetRef?.current ?? null,
        ...(o.locateTarget !== undefined || o.targetRef !== undefined
          ? {
              locateTarget: (args: unknown) =>
                optsRef.current.locateTarget
                  ? optsRef.current.locateTarget(args as TArgs)
                  : (optsRef.current.targetRef?.current ?? null),
            }
          : {}),
        ...(o.makeUndo !== undefined ? { makeUndo: o.makeUndo as (args: unknown) => (() => void | Promise<void>) | undefined } : {}),
      },
    );
    return () => client.unregisterTool(toolUri);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client, toolUri, tier, visualMode]);
}
