// Shadow-DOM overlay: highlight ring + reason pill + confirm/popover + undo toast.
// Single #agentbus-visual-root (closed shadow), pointer-events:none except buttons.

export type OverlayHandle = { dismiss: () => void };

function ensureRoot(): { host: HTMLElement; root: ShadowRoot } {
  const doc = globalThis.document;
  let host = doc.getElementById("agentbus-visual-root") as HTMLElement | null;
  if (!host) {
    host = doc.createElement("div");
    host.id = "agentbus-visual-root";
    host.setAttribute("data-a2g-overlay", "true");
    host.style.cssText = "position:fixed;inset:0;z-index:2147483647;pointer-events:none;";
    doc.body.appendChild(host);
  }
  let root: ShadowRoot | null = null;
  // jsdom lacks closed-shadow introspection; reuse open shadow when present.
  const anyHost = host as HTMLElement & { __a2gShadow?: ShadowRoot };
  if (anyHost.__a2gShadow) {
    root = anyHost.__a2gShadow;
  } else if (host.shadowRoot) {
    root = host.shadowRoot;
    anyHost.__a2gShadow = root;
  } else {
    try {
      root = host.attachShadow({ mode: "closed" });
    } catch {
      root = host.attachShadow({ mode: "open" });
    }
    anyHost.__a2gShadow = root;
  }
  return { host, root };
}

const STYLE_ID = "a2g-overlay-style";
function ensureStyle(root: ShadowRoot): void {
  if (root.getElementById(STYLE_ID)) return;
  const style = globalThis.document.createElement("style");
  style.id = STYLE_ID;
  style.textContent = [
    ":host{all:initial}",
    ".a2g-ring{position:fixed;border:2px solid #0075ff;border-radius:8px;box-shadow:0 0 0 4px rgba(0,117,255,.25);pointer-events:none;animation:a2g-pulse 250ms ease-in;}",
    "@keyframes a2g-pulse{from{opacity:0;transform:scale(.98)}to{opacity:1;transform:scale(1)}}",
    ".a2g-pill{position:fixed;max-width:280px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;background:#111;color:#fff;font:12px/1.4 system-ui,sans-serif;padding:6px 10px;border-radius:999px;pointer-events:none;}",
    ".a2g-toast{position:fixed;left:50%;bottom:24px;transform:translateX(-50%);background:#111;color:#fff;font:13px/1.4 system-ui,sans-serif;padding:8px 12px;border-radius:10px;display:flex;gap:10px;align-items:center;pointer-events:auto;}",
    ".a2g-toast button,.a2g-pop button{pointer-events:auto;cursor:pointer;border:0;border-radius:8px;padding:6px 10px;font:13px system-ui,sans-serif;}",
    ".a2g-pop{position:fixed;background:#fff;color:#111;font:13px/1.4 system-ui,sans-serif;border-radius:12px;box-shadow:0 8px 32px rgba(0,0,0,.3);padding:12px;display:flex;gap:8px;align-items:center;pointer-events:auto;}",
    ".a2g-badge{position:fixed;top:10px;right:10px;width:10px;height:10px;border-radius:50%;background:#0075ff;pointer-events:none;}",
  ].join("\n");
  root.appendChild(style);
}

function rectOf(el: HTMLElement): { x: number; y: number; w: number; h: number } {
  if (typeof el.getBoundingClientRect === "function") {
    const r = el.getBoundingClientRect();
    return { x: r.left, y: r.top, w: r.width, h: r.height };
  }
  return { x: 0, y: 0, w: 0, h: 0 };
}

export function showHighlight(el: HTMLElement | null, _color = "#0075ff"): OverlayHandle {
  if (typeof globalThis.document === "undefined" || !el) return { dismiss() {} };
  const { root } = ensureRoot();
  ensureStyle(root);
  const ring = globalThis.document.createElement("div");
  ring.className = "a2g-ring";
  ring.setAttribute("data-a2g-overlay", "ring");
  const r = rectOf(el);
  ring.style.cssText += `;left:${r.x - 4}px;top:${r.y - 4}px;width:${r.w + 8}px;height:${r.h + 8}px;`;
  root.appendChild(ring);
  return { dismiss: (): void => void ring.remove() };
}

export function showReasonPill(el: HTMLElement | null, text: string): OverlayHandle {
  if (typeof globalThis.document === "undefined" || !el) return { dismiss() {} };
  const { root } = ensureRoot();
  ensureStyle(root);
  const pill = globalThis.document.createElement("div");
  pill.className = "a2g-pill";
  pill.setAttribute("data-a2g-overlay", "reason");
  pill.textContent = text;
  const r = rectOf(el);
  pill.style.cssText += `;left:${Math.max(8, r.x)}px;top:${Math.max(8, r.y - 34)}px;`;
  root.appendChild(pill);
  return { dismiss: (): void => void pill.remove() };
}

export function showActivityBadge(): OverlayHandle {
  if (typeof globalThis.document === "undefined") return { dismiss() {} };
  const { root } = ensureRoot();
  ensureStyle(root);
  const b = globalThis.document.createElement("div");
  b.className = "a2g-badge";
  b.setAttribute("data-a2g-overlay", "badge");
  root.appendChild(b);
  const t = setTimeout(() => b.remove(), 1500);
  return { dismiss: (): void => { clearTimeout(t); b.remove(); } };
}

export function showUndoToast(onUndo: () => void, ms = 4000, pillText = "Agent updated target"): OverlayHandle & { clickUndo: () => void } {
  if (typeof globalThis.document === "undefined") {
    return { dismiss() {}, clickUndo: () => {} };
  }
  const { root } = ensureRoot();
  ensureStyle(root);
  const toast = globalThis.document.createElement("div");
  toast.className = "a2g-toast";
  toast.setAttribute("data-a2g-overlay", "undo-toast");
  toast.setAttribute("aria-live", "polite");
  const label = globalThis.document.createElement("span");
  label.textContent = `${pillText} •`;
  const btn = globalThis.document.createElement("button");
  btn.textContent = "Undo";
  btn.setAttribute("data-a2g-overlay", "undo-button");
  const clickUndo = (): void => {
    onUndo();
    dismiss();
  };
  btn.addEventListener("click", (e) => {
    e.stopPropagation();
    clickUndo();
  });
  toast.append(label, btn);
  root.appendChild(toast);
  const t = setTimeout(() => toast.remove(), ms);
  const dismiss = (): void => {
    clearTimeout(t);
    toast.remove();
  };
  return { dismiss, clickUndo };
}

export function showConfirmPopover(
  el: HTMLElement | null,
  preview: string,
  opts?: { timeoutMs?: number },
): {
  promise: Promise<boolean>;
  dismiss: () => void;
  clickApprove: () => void;
  clickReject: () => void;
  /** True when the 60s timer fired (§12: -32003 vs -32002). */
  timedOut: boolean;
} {
  if (typeof globalThis.document === "undefined") {
    return {
      promise: Promise.resolve(true),
      dismiss() {},
      clickApprove() {},
      clickReject() {},
      timedOut: false,
    };
  }
  const { root } = ensureRoot();
  ensureStyle(root);
  const pop = globalThis.document.createElement("div");
  pop.className = "a2g-pop";
  pop.setAttribute("data-a2g-overlay", "confirm");
  pop.tabIndex = -1;
  const label = globalThis.document.createElement("span");
  label.textContent = preview;
  const approve = globalThis.document.createElement("button");
  approve.textContent = "Approve";
  approve.setAttribute("data-a2g-overlay", "approve");
  const reject = globalThis.document.createElement("button");
  reject.textContent = "Reject";
  reject.setAttribute("data-a2g-overlay", "reject");
  pop.append(label, approve, reject);
  const r = el ? rectOf(el) : { x: 100, y: 100, w: 0, h: 0 };
  pop.style.cssText += `;left:${Math.max(8, r.x)}px;top:${r.y + r.h + 8}px;`;
  root.appendChild(pop);
  let done = false;
  let resolve!: (v: boolean) => void;
  const promise = new Promise<boolean>((res) => {
    resolve = res;
  });
  const dismiss = (): void => {
    if (done) return;
    done = true;
    clearTimeout(timer);
    pop.remove();
  };
  const clickApprove = (): void => {
    if (done) return;
    done = true;
    clearTimeout(timer);
    pop.remove();
    resolve(true);
  };
  const clickReject = (): void => {
    if (done) return;
    done = true;
    clearTimeout(timer);
    pop.remove();
    resolve(false);
  };
  approve.addEventListener("click", (e) => {
    e.stopPropagation();
    clickApprove();
  });
  reject.addEventListener("click", (e) => {
    e.stopPropagation();
    clickReject();
  });
  pop.addEventListener("keydown", (e) => {
    if ((e as KeyboardEvent).key === "Escape") {
      e.stopPropagation();
      clickReject();
    }
  });
  const handle: {
    promise: Promise<boolean>;
    dismiss: () => void;
    clickApprove: () => void;
    clickReject: () => void;
    timedOut: boolean;
  } = {
    promise,
    dismiss,
    clickApprove,
    clickReject,
    timedOut: false,
  };
  const timer = setTimeout(() => {
    handle.timedOut = true;
    clickReject();
  }, opts?.timeoutMs ?? 60_000);
  if (typeof (approve as HTMLElement).focus === "function") approve.focus();
  return handle;
}

export function showStepPopover(
  el: HTMLElement | null,
  preview: string,
): { promise: Promise<boolean>; dismiss: () => void; clickNext: () => void; clickCancel: () => void } {
  if (typeof globalThis.document === "undefined") {
    return { promise: Promise.resolve(true), dismiss() {}, clickNext() {}, clickCancel() {} };
  }
  const { root } = ensureRoot();
  ensureStyle(root);
  const pop = globalThis.document.createElement("div");
  pop.className = "a2g-pop";
  pop.setAttribute("data-a2g-overlay", "step");
  const label = globalThis.document.createElement("span");
  label.textContent = preview;
  const next = globalThis.document.createElement("button");
  next.textContent = "Next Step";
  next.setAttribute("data-a2g-overlay", "next-step");
  const cancel = globalThis.document.createElement("button");
  cancel.textContent = "Cancel";
  cancel.setAttribute("data-a2g-overlay", "cancel-step");
  pop.append(label, next, cancel);
  const r = el ? rectOf(el) : { x: 100, y: 100, w: 0, h: 0 };
  pop.style.cssText += `;left:${Math.max(8, r.x)}px;top:${r.y + r.h + 8}px;`;
  root.appendChild(pop);
  let done = false;
  let resolve!: (v: boolean) => void;
  const promise = new Promise<boolean>((res) => {
    resolve = res;
  });
  const dismiss = (): void => {
    if (done) return;
    done = true;
    pop.remove();
  };
  const clickNext = (): void => {
    if (done) return;
    done = true;
    pop.remove();
    resolve(true);
  };
  const clickCancel = (): void => {
    if (done) return;
    done = true;
    pop.remove();
    resolve(false);
  };
  next.addEventListener("click", (e) => {
    e.stopPropagation();
    clickNext();
  });
  cancel.addEventListener("click", (e) => {
    e.stopPropagation();
    clickCancel();
  });
  return { promise, dismiss, clickNext, clickCancel };
}

/** Test hook: last overlay action (dev-only, also powers E2E selectors). */
export function debugState(): { rootPresent: boolean } {
  if (typeof globalThis.document === "undefined") return { rootPresent: false };
  return { rootPresent: !!globalThis.document.getElementById("agentbus-visual-root") };
}
