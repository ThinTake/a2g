import { describe, expect, it } from "vitest";
import { UndoRegistry } from "./undo.js";

describe("UndoRegistry", () => {
  it("LIFO order", async () => {
    const order: string[] = [];
    const u = new UndoRegistry();
    u.push("a", () => void order.push("a"));
    u.push("b", () => void order.push("b"));
    expect(await u.popAndUndo()).toBe(true);
    expect(order).toEqual(["b"]);
    expect(await u.popAndUndo()).toBe(true);
    expect(order).toEqual(["b", "a"]);
    expect(await u.popAndUndo()).toBe(false);
  });

  it("expected id mismatch restores", async () => {
    const u = new UndoRegistry();
    u.push("a", () => {});
    expect(await u.popAndUndo("b")).toBe(false);
    expect(u.size()).toBe(1);
    expect(await u.popAndUndo("a")).toBe(true);
  });

  it("cap eviction drops oldest", async () => {
    const u = new UndoRegistry(2);
    u.push("a", () => {});
    u.push("b", () => {});
    u.push("c", () => {});
    expect(u.size()).toBe(2);
    expect(u.top()).toBe("c");
  });
});
