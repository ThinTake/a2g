export type VisualMode = "fast" | "telegraph" | "confirm" | "step_by_step";
export type CapabilityTier = "read" | "mutate" | "destructive";

export interface ToolDesc {
  name: string;
  description: string;
  tier: CapabilityTier;
  defaultVisualMode: VisualMode;
  executionMode?: "sync" | "async_job";
  undoable: boolean;
  targetElementHint?: string | null;
  inputSchema: Record<string, unknown>;
  outputSchema?: Record<string, unknown>;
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

export interface ToolExecutionContext {
  visualMode?: VisualMode;
  surfacePolicy?: string;
  reason?: string;
}

export interface ToolInvokeParams {
  target: string;
  arguments: unknown;
  executionContext?: ToolExecutionContext;
}

export interface ToolContext {
  signal: AbortSignal;
  reportProgress?: (progress: { jobId?: string; progress: number; message?: string }) => void;
}

export type UndoFn = () => void | Promise<void>;

export type ToolHandlerResult = unknown | { data: unknown; undo?: UndoFn };

export type ToolHandler = (args: any, ctx: ToolContext) => Promise<ToolHandlerResult>;
