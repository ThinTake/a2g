import { describe, expect, it, vi } from "vitest";
import { executeWithVisual } from "./synchronizer.js";

describe("synchronizer", () => {
  it("destructive forces confirm even when fast requested", async () => {
    let sawMode = "";
    const ui = {
      badge: () => ({ dismiss() {} }),
      highlight: () => ({ dismiss() {} }),
      reasonPill: () => ({ dismiss() {} }),
      undoToast: () => ({ dismiss() {}, clickUndo() {} }),
      confirm: ((): unknown => ({
        promise: Promise.resolve(true),
        dismiss() {},
        clickApprove() {},
        clickReject() {},
      })) as never,
      step: ((): unknown => ({
        promise: Promise.resolve(true),
        dismiss() {},
        clickNext() {},
        clickCancel() {},
      })) as never,
    };
    const r = await executeWithVisual({
      tier: "destructive",
      visualMode: "fast",
      handler: async () => 42,
      ui: ui as never,
    });
    sawMode = r.effectiveVisualMode;
    expect(sawMode).toBe("confirm");
    expect(r.effectiveSurfacePolicy).toBe("focus_and_raise");
  });

  it("fast runs handler immediately", async () => {
    const r = await executeWithVisual({
      tier: "read",
      visualMode: "fast",
      handler: async () => "ok",
    });
    expect(r.value).toBe("ok");
  });

  it("confirm reject maps to -32002", async () => {
    const ui = {
      confirm: (() => ({
        promise: Promise.resolve(false),
        dismiss() {},
        clickApprove() {},
        clickReject() {},
      })) as never,
    };
    await expect(
      executeWithVisual({ tier: "mutate", visualMode: "confirm", handler: async () => 1, ui: ui as never }),
    ).rejects.toMatchObject({ code: -32002 });
  });

  it("telegraph preempt maps to -32010 when takeover fires", async () => {
    // Simulate preemption by dispatching pointerdown on target during window.
    const el = document.createElement("div");
    document.body.appendChild(el);
    const p = executeWithVisual({
      tier: "mutate",
      visualMode: "telegraph",
      target: el,
      telegraphMs: 60,
      handler: async () => 1,
    });
    setTimeout(() => el.dispatchEvent(new Event("pointerdown", { bubbles: true })), 10);
    await expect(p).rejects.toMatchObject({ code: -32010 });
    el.remove();
    void vi;
  });

  it("step cancel maps to -32002", async () => {
    const ui = {
      step: (() => ({
        promise: Promise.resolve(false),
        dismiss() {},
        clickNext() {},
        clickCancel() {},
      })) as never,
    };
    await expect(
      executeWithVisual({ tier: "mutate", visualMode: "step_by_step", handler: async () => 1, ui: ui as never }),
    ).rejects.toMatchObject({ code: -32002 });
  });

  it("confirm timeout maps to -32003 (not -32002)", async () => {
    const ui = {
      confirm: (() => ({
        promise: Promise.resolve(false),
        timedOut: true,
        dismiss() {},
        clickApprove() {},
        clickReject() {},
      })) as never,
    };
    await expect(
      executeWithVisual({ tier: "mutate", visualMode: "confirm", handler: async () => 1, ui: ui as never }),
    ).rejects.toMatchObject({ code: -32003 });
  });

  it("telegraph input during scroll settlement preempts (-32010)", async () => {
    // No visible target: scrollIntoView path still armed before the 150ms
    // settle, so a wheel event during settle aborts before the handler runs.
    const el = document.createElement("div");
    document.body.appendChild(el);
    let ran = false;
    const p = executeWithVisual({
      tier: "mutate",
      visualMode: "telegraph",
      target: el,
      telegraphMs: 60,
      handler: async () => {
        ran = true;
        return 1;
      },
    });
    setTimeout(() => document.dispatchEvent(new Event("wheel", { bubbles: true })), 10);
    await expect(p).rejects.toMatchObject({ code: -32010 });
    expect(ran).toBe(false);
    el.remove();
  });
});
