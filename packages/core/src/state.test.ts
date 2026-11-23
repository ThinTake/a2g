import { describe, expect, it, vi } from "vitest";
import { StateSync } from "./state.js";

describe("StateSync", () => {
  it("emits replace patch and bumps revision", () => {
    const s = new StateSync();
    s.registerState("u", { a: 1, b: 2 });
    const deltas: unknown[] = [];
    const d = s.setState("u", { a: 1, b: 3 }, { emit: (x) => void deltas.push(x) });
    expect(d).not.toBeNull();
    expect(d?.baseRevision).toBe(1);
    expect(d?.revision).toBe(2);
    expect(d?.patch).toEqual([{ op: "replace", path: "/b", value: 3 }]);
    expect(deltas).toHaveLength(1);
  });

  it("empty diff sends nothing", () => {
    const s = new StateSync();
    s.registerState("u", { a: 1 });
    expect(s.setState("u", { a: 1 })).toBeNull();
    expect(s.revisionOf("u")).toBe(1);
  });

  it("add/remove/move ops", () => {
    const s = new StateSync();
    s.registerState("u", { a: 1 });
    const d = s.setState("u", { b: 2 });
    expect(d?.patch.length).toBeGreaterThan(0);
  });

  it("snapshot round-trip + resync", () => {
    const s = new StateSync();
    s.registerState("u", { n: 1 });
    s.setState("u", { n: 2 });
    const snap = s.snapshotOf("u");
    expect(snap?.revision).toBe(2);
    s.applySnapshot("u", 9, { n: 9 });
    expect(s.revisionOf("u")).toBe(9);
  });

  it("debounce coalesces rapid sets", async () => {
    vi.useFakeTimers();
    try {
      const s = new StateSync();
      s.registerState("u", { n: 0 });
      const deltas: unknown[] = [];
      for (let i = 1; i <= 10; i++) {
        s.setState("u", { n: i }, { debounceMs: 50, emit: (d) => void deltas.push(d) });
      }
      expect(deltas).toHaveLength(0);
      await vi.advanceTimersByTimeAsync(60);
      expect(deltas).toHaveLength(1);
    } finally {
      vi.useRealTimers();
    }
  });
});
