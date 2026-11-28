// Shared DOM screen-space locate helper (§11.1, v0.3.0).
// Used by both A2GClient and TauriBridge to avoid duplicated geometry logic.

import type { CursorHint, LogicalRect, UiLocateResult } from "../protocol.js";

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

export function visibilityRatio(el: HTMLElement): number {
  if (typeof el.getBoundingClientRect !== "function" || typeof globalThis.window === "undefined") {
    return 1;
  }
  try {
    const r = el.getBoundingClientRect();
    if (r.width <= 0 && r.height <= 0) return 1;
    const vh = globalThis.window.innerHeight || 800;
    const vw = globalThis.window.innerWidth || 1200;
    const visH = Math.max(0, Math.min(r.bottom, vh) - Math.max(r.top, 0));
    const visW = Math.max(0, Math.min(r.right, vw) - Math.max(r.left, 0));
    const area = Math.max(1, r.width * r.height);
    return (visH * visW) / area;
  } catch {
    return 1;
  }
}

export function getScreenSpaceRect(el: HTMLElement): LogicalRect {
  const r = el.getBoundingClientRect();
  const w = (globalThis.window ?? {}) as Partial<Window>;
  const winX = typeof w.screenX === "number" ? w.screenX : 0;
  const winY = typeof w.screenY === "number" ? w.screenY : 0;
  const outerW = typeof w.outerWidth === "number" ? w.outerWidth : 0;
  const innerW = typeof w.innerWidth === "number" ? w.innerWidth : 0;
  const outerH = typeof w.outerHeight === "number" ? w.outerHeight : 0;
  const innerH = typeof w.innerHeight === "number" ? w.innerHeight : 0;
  // Best-effort browser/webview frame + titlebar inset estimation.
  const chromeX = outerW > innerW && innerW > 0 ? Math.round((outerW - innerW) / 2) : 0;
  const chromeY = outerH > innerH && innerH > 0 ? Math.max(0, outerH - innerH) : 0;
  return {
    x: winX + chromeX + r.left,
    y: winY + chromeY + r.top,
    width: r.width,
    height: r.height,
  };
}

export async function locateDomElement(
  el: HTMLElement | null | undefined,
  opts?: { scrollIntoView?: boolean | undefined; cursorHint?: CursorHint | undefined },
): Promise<UiLocateResult> {
  if (!el || typeof el.getBoundingClientRect !== "function") {
    return { targetRect: null, reason: "no_visual_target" };
  }
  const scrollIntoView = opts?.scrollIntoView ?? true;
  if (scrollIntoView && visibilityRatio(el) < 0.8 && typeof el.scrollIntoView === "function") {
    try {
      el.scrollIntoView({ behavior: "smooth", block: "center" } as ScrollIntoViewOptions);
      // Settle fast enough to stay well within broker's strict 500ms timeout.
      await sleep(120);
    } catch {
      /* headless / jsdom */
    }
  }
  const targetRect = getScreenSpaceRect(el);
  return {
    targetRect,
    ...(opts?.cursorHint !== undefined ? { cursorHint: opts.cursorHint } : {}),
  };
}
