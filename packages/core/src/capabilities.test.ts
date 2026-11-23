import { describe, expect, it, vi } from "vitest";
import { CapabilityBatcher } from "./capabilities.js";

function tool(name: string) {
  return {
    name,
    description: name,
    tier: "mutate",
    defaultVisualMode: "telegraph",
    undoable: true,
    inputSchema: { type: "object" },
  };
}

describe("CapabilityBatcher", () => {
  it("coalesces 10 tools into 1 patch", async () => {
    const patches: unknown[] = [];
    const b = new CapabilityBatcher("a2g://app/win-1", (p) => void patches.push(p));
    for (let i = 0; i < 10; i++) b.registerTool(tool(`t${i}`));
    await Promise.resolve();
    await new Promise((r) => setTimeout(r, 0));
    expect(patches).toHaveLength(1);
    expect((patches[0] as { toolsAdded: unknown[] }).toolsAdded).toHaveLength(10);
    expect(b.flushes).toBe(1);
  });

  it("register+unregister same tick is a no-op", async () => {
    const patches: unknown[] = [];
    const b = new CapabilityBatcher("a2g://app/win-1", (p) => void patches.push(p));
    b.registerTool(tool("temp"));
    b.unregisterTool("temp");
    await new Promise((r) => setTimeout(r, 0));
    expect(patches).toHaveLength(0);
  });

  it("flushSync emits and counts", () => {
    const patches: unknown[] = [];
    const b = new CapabilityBatcher("a2g://app/win-1", (p) => void patches.push(p));
    b.registerTool(tool("a"));
    expect(b.flushSync()).toBe(true);
    expect(patches).toHaveLength(1);
    expect(b.flushSync()).toBe(false);
  });

  it("unregister-after-flush emits removal", () => {
    const patches: Array<{ toolsRemoved: string[] }> = [];
    const b = new CapabilityBatcher("a2g://app/win-1", (p) => void patches.push(p as never));
    b.registerTool(tool("a"));
    b.flushSync();
    b.unregisterTool("a");
    b.flushSync();
    expect(patches[1]?.toolsRemoved).toEqual(["a"]);
  });

  it("states and events batch", async () => {
    const patches: Array<{ statesAdded: unknown[]; eventsAdded: unknown[] }> = [];
    const b = new CapabilityBatcher("a2g://app/win-1", (p) => void patches.push(p as never));
    b.registerState({ name: "s", uri: "a2g://app/win-1/states/s", description: "s", schema: {}, revision: 1, initialSnapshot: {} });
    b.registerEvent({ topic: "a2g://app/win-1/events/e", description: "e", payloadSchema: {} });
    await new Promise((r) => setTimeout(r, 0));
    expect(patches).toHaveLength(1);
    expect(patches[0]?.statesAdded).toHaveLength(1);
    expect(patches[0]?.eventsAdded).toHaveLength(1);
    void vi;
  });
});
