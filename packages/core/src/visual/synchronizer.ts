// Visual Synchronizer state machine (§8): fast | telegraph | confirm | step_by_step.
// Destructive tier always forces confirm + focus_and_raise (§11.2).

import { a2gError } from "../protocol.js";
import {
  showActivityBadge,
  showConfirmPopover,
  showHighlight,
  showReasonPill,
  showStepPopover,
  showUndoToast,
} from "./overlay.js";
import { armTakeover } from "./takeover.js";

export type VisualModeOpt = "fast" | "telegraph" | "confirm" | "step_by_step";
export type TierOpt = "read" | "mutate" | "destructive";

export interface VisualExecOpts<T> {
  target?: HTMLElement | null | undefined;
  visualMode: VisualModeOpt;
  surfacePolicy?: string | undefined;
  reason?: string | undefined;
  tier: TierOpt;
  telegraphMs?: number | undefined;
  handler: (signal: AbortSignal) => Promise<T>;
  undo?: (() => Promise<void> | void) | undefined;
  /** Test seam: replaces overlay + takeover (jsdom-safe). */
  ui?: {
    highlight?: typeof showHighlight;
    reasonPill?: typeof showReasonPill;
    undoToast?: typeof showUndoToast;
    confirm?: typeof showConfirmPopover;
    step?: typeof showStepPopover;
    badge?: typeof showActivityBadge;
  } | undefined;
}

export interface VisualExecResult<T> {
  value: T;
  effectiveVisualMode: VisualModeOpt;
  effectiveSurfacePolicy: string | undefined;
}

function visibilityOf(el: HTMLElement | null | undefined): number {
  if (!el || typeof el.getBoundingClientRect !== "function") return 1;
  if (typeof window === "undefined") return 1;
  try {
    const r = el.getBoundingClientRect();
    const vh = window.innerHeight || 800;
    const vw = window.innerWidth || 1200;
    const visH = Math.max(0, Math.min(r.bottom, vh) - Math.max(r.top, 0));
    const visW = Math.max(0, Math.min(r.right, vw) - Math.max(r.left, 0));
    const area = Math.max(1, r.width * r.height);
    return (visH * visW) / area;
  } catch {
    return 1;
  }
}

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

export async function executeWithVisual<T>(opts: VisualExecOpts<T>): Promise<VisualExecResult<T>> {
  let mode = opts.visualMode;
  let surface = opts.surfacePolicy;
  // §11.2 enforcement: destructive always confirms.
  if (opts.tier === "destructive") {
    mode = "confirm";
    surface = "focus_and_raise";
  }
  const ui = opts.ui ?? {};
  const highlight = ui.highlight ?? showHighlight;
  const pill = ui.reasonPill ?? showReasonPill;
  const toast = ui.undoToast ?? showUndoToast;
  const confirm = ui.confirm ?? showConfirmPopover;
  const step = ui.step ?? showStepPopover;
  const badge = ui.badge ?? showActivityBadge;

  if (mode === "fast") {
    const b = badge();
    try {
      const value = await opts.handler(new AbortController().signal);
      return { value, effectiveVisualMode: mode, effectiveSurfacePolicy: surface };
    } finally {
      b.dismiss();
    }
  }

  if (mode === "confirm") {
    const c = confirm(opts.target ?? null, opts.reason ?? "Agent action needs approval");
    const ok = await c.promise;
    if (!ok) {
      throw a2gError(
        c.timedOut ? -32003 : -32002,
        c.timedOut ? "ConfirmationTimeout" : "UserRejectedAction",
      );
    }
    return telegraphTail(opts, mode, surface, { highlight, reasonPill: pill, undoToast: toast });
  }

  if (mode === "step_by_step") {
    const s = step(opts.target ?? null, opts.reason ?? "Next step");
    const ok = await s.promise;
    if (!ok) throw a2gError(-32002, "UserRejectedAction");
    return telegraphTail(opts, mode, surface, { highlight, reasonPill: pill, undoToast: toast });
  }

  // telegraph (default for mutate).
  return telegraphTail(opts, mode, surface, { highlight, reasonPill: pill, undoToast: toast });
}

async function telegraphTail<T>(
  opts: VisualExecOpts<T>,
  mode: VisualModeOpt,
  surface: string | undefined,
  ui: {
    highlight: typeof showHighlight;
    reasonPill: typeof showReasonPill;
    undoToast: typeof showUndoToast;
  },
): Promise<VisualExecResult<T>> {
  const target = opts.target ?? null;
  // Arm takeover BEFORE scroll settlement (§8.2 step 4 / §8.3): human input
  // during scrollIntoView + 150ms settle must preempt, not slip through.
  const controller = new AbortController();
  let preempted = false;
  const armed = armTakeover(target, () => {
    preempted = true;
    controller.abort();
  });
  if (target && visibilityOf(target) < 0.8) {
    try {
      target.scrollIntoView({ behavior: "smooth", block: "center" } as ScrollIntoViewOptions);
      await sleep(150);
    } catch {
      /* jsdom / headless: ignore */
    }
  }
  // Pre-execution cue + highlight window (still armed).
  const h = ui.highlight(target);
  const p = opts.reason ? ui.reasonPill(target, opts.reason) : null;
  await sleep(opts.telegraphMs ?? 250);
  armed.disarm();
  if (preempted || controller.signal.aborted) {
    h.dismiss();
    p?.dismiss();
    throw a2gError(-32010, "HumanPreempted");
  }
  try {
    const value = await opts.handler(controller.signal);
    if (opts.undo) {
      ui.undoToast(() => void opts.undo?.(), 4000);
    }
    return { value, effectiveVisualMode: mode, effectiveSurfacePolicy: surface };
  } finally {
    h.dismiss();
    p?.dismiss();
  }
}
