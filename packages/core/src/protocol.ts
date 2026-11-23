// A2G wire envelopes (minimal JSON-RPC 2.0 surface used by the SDK).
// Full canonical types live in ./generated (ts-rs output); these are the
// transport-level shapes the client routes.

export type RpcId = string | number;

export interface RpcRequest {
  jsonrpc: "2.0";
  id: RpcId;
  method: string;
  params?: unknown;
}

export interface RpcResponse {
  jsonrpc: "2.0";
  id: RpcId;
  result?: unknown;
  error?: { code: number; message: string; data?: unknown };
}

export interface RpcNotification {
  jsonrpc: "2.0";
  method: string;
  params?: unknown;
}

export type VisualMode = "fast" | "telegraph" | "confirm" | "step_by_step";
export type CapabilityTier = "read" | "mutate" | "destructive";
export type SurfacePolicy = "ensure_visible" | "focus_and_raise" | "background";

export interface ExecutionContext {
  agentId: string;
  visualMode?: VisualMode;
  surfacePolicy?: SurfacePolicy;
  reason?: string;
}

export interface ToolInvokeIncoming {
  target: string;
  arguments: unknown;
  expectedStateRevisions?: Record<string, number> | undefined;
  executionContext?: ExecutionContext | undefined;
}

export interface A2GError extends Error {
  code: number;
  data?: unknown;
}

export function a2gError(code: number, message: string, data?: unknown): A2GError {
  const e = new Error(message) as A2GError;
  e.code = code;
  e.data = data;
  return e;
}
