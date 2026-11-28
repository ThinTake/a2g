export { A2GClient } from "./client.js";
export type { A2GClientOpts } from "./client.js";
export { CapabilityBatcher } from "./capabilities.js";
export type { EventDesc, PatchEmitter, StateDesc, ToolDesc } from "./capabilities.js";
export { StateSync } from "./state.js";
export type { StateDelta } from "./state.js";
export { UndoRegistry } from "./undo.js";
export type { UndoFn } from "./undo.js";
export { executeWithVisual } from "./visual/synchronizer.js";
export type { TierOpt, VisualExecOpts, VisualExecResult, VisualModeOpt } from "./visual/synchronizer.js";
export { locateDomElement, getScreenSpaceRect } from "./visual/locate.js";
export * from "./visual/overlay.js";
export { armTakeover } from "./visual/takeover.js";
export { a2gError } from "./protocol.js";
export type {
  A2GError,
  CapabilityTier,
  CursorGestureType,
  CursorHint,
  ExecutionContext,
  LogicalRect,
  SurfacePolicy,
  UiLocateParams,
  UiLocateResult,
  VisualMode,
} from "./protocol.js";
export { TauriBridge } from "./tauri.js";
export type { TauriBridgeOpts, TauriInvokeFn, TauriListenFn } from "./tauri.js";
