import React, { useState } from "react";
import { describe, expect, it, vi, afterEach } from "vitest";
import { render, screen, act, cleanup } from "@testing-library/react";
import { A2GClient } from "@agentbus/core";
import { AgentBusProvider, useAgentBus } from "./provider.js";
import { useA2GTool } from "./useA2GTool.js";
import { useA2GState } from "./useA2GState.js";
import { useA2GEvent } from "./useA2GEvent.js";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

// eslint-disable-next-line @typescript-eslint/no-explicit-any
const el = React.createElement as any;

describe("provider lifecycle", () => {
  it("connect + register once, close on unmount", async () => {
    const connect = vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    const register = vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({ registered: true } as never);
    const close = vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    const Probe = (): React.JSX.Element => {
      const c = useAgentBus();
      return el("div", { "data-testid": "uri" }, c.canonicalInstanceUri());
    };
    const { unmount } = render(el(AgentBusProvider, { token: "t", appId: "studio.j2v.editor", instanceId: "win-1" }, el(Probe, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    expect(connect).toHaveBeenCalledTimes(1);
    expect(register).toHaveBeenCalledTimes(1);
    expect((await screen.findByTestId("uri")).textContent).toBe("a2g://studio.j2v.editor/win-1");
    unmount();
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(close).toHaveBeenCalled();
  });

  it("StrictMode dev remount reconnects (regression: empty apps ls)", async () => {
    const connect = vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({ registered: true } as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    const Probe = (): React.JSX.Element => {
      const c = useAgentBus();
      return el("div", { "data-testid": "uri2" }, c.canonicalInstanceUri());
    };
    render(
      el(React.StrictMode, null, el(AgentBusProvider, { token: "t", appId: "studio.j2v.editor", instanceId: "win-1" }, el(Probe, null))),
    );
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20));
    });
    // StrictMode mounts, simulates unmount, remounts: provider must dial again
    // after the simulated unmount instead of staying closed (old mounted-guard
    // bug connected once then closed forever -> broker showed no apps).
    expect(connect.mock.calls.length).toBeGreaterThanOrEqual(2);
    expect(await screen.findByTestId("uri2")).toBeTruthy();
  });
});

describe("useA2GTool", () => {
  it("mount registers, re-render with new closure sends no extra patch, unmount unregisters", async () => {
    vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({} as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    const notifySpy = vi.spyOn(A2GClient.prototype, "notify").mockImplementation(() => undefined);
    const flushSpy = vi.spyOn(A2GClient.prototype, "registerTool");

    const Tool = ({ tick }: { tick: number }): React.JSX.Element => {
      useA2GTool(
        "timeline.seek",
        async () => {
          void tick;
          return { ok: tick };
        },
        { tier: "mutate" },
      );
      return el("div", { "data-testid": "tick" }, String(tick));
    };
    const Wrap = (): React.JSX.Element => {
      const [tick, setTick] = useState(0);
      (globalThis as unknown as { __setTick?: (n: number) => void }).__setTick = (n: number) => setTick(n);
      return el(Tool, { tick });
    };
    const { unmount } = render(el(AgentBusProvider, { token: "t", appId: "a", instanceId: "w" }, el(Wrap, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    expect(flushSpy.mock.calls.length).toBe(1);

    const setTick = (globalThis as unknown as { __setTick: (n: number) => void }).__setTick;
    await act(async () => {
      setTick(1);
    });
    await act(async () => {
      setTick(2);
    });
    await act(async () => {
      setTick(3);
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    expect(flushSpy.mock.calls.length).toBe(1);
    expect(notifySpy.mock.calls.filter((c) => c[0] === "a2g.capabilities.patch").length).toBeLessThanOrEqual(2);

    unmount();
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
  });

  it("handler reads fresh state (no stale closure)", async () => {
    vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({} as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    let captured: ((args: unknown, ctx: { signal: AbortSignal }) => Promise<unknown>) | null = null;
    vi.spyOn(A2GClient.prototype, "registerTool").mockImplementation(function (
      _name: string,
      handler: (args: unknown, ctx: { signal: AbortSignal }) => Promise<unknown>,
    ) {
      captured = handler;
    } as never);
    vi.spyOn(A2GClient.prototype, "unregisterTool").mockImplementation(() => undefined);
    const Comp = (): React.JSX.Element => {
      const [n, setN] = useState(0);
      (globalThis as unknown as { __setN?: typeof setN }).__setN = setN;
      useA2GTool("counter.bump", async () => ({ n }), {});
      return el("div", null, String(n));
    };
    render(el(AgentBusProvider, { token: "t", appId: "a", instanceId: "w" }, el(Comp, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    const setN = (globalThis as unknown as { __setN: (v: number) => void }).__setN;
    await act(async () => {
      setN(7);
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 0));
    });
    const fn = captured as unknown as (args: unknown, ctx: { signal: AbortSignal }) => Promise<{ n: number }>;
    const out = await fn({}, { signal: new AbortController().signal });
    expect(out.n).toBe(7);
  });
});

describe("useA2GState", () => {
  it("registers, emits delta on set, debounces rapid sets, unmounts cleanly", async () => {
    vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({} as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    const notifySpy = vi.spyOn(A2GClient.prototype, "notify").mockImplementation(() => undefined);
    const Comp = (): React.JSX.Element => {
      const [v, setV] = useA2GState("timeline.state", { n: 0 }, { debounceMs: 20 });
      (globalThis as unknown as { __setV?: typeof setV }).__setV = setV;
      return el("div", { "data-testid": "v" }, String((v as { n: number }).n));
    };
    const { unmount } = render(el(AgentBusProvider, { token: "t", appId: "a", instanceId: "w" }, el(Comp, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    const setV = (globalThis as unknown as { __setV: (v: { n: number }) => void }).__setV;
    await act(async () => {
      for (let i = 1; i <= 5; i++) setV({ n: i });
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 60));
    });
    const deltas = notifySpy.mock.calls.filter((c) => c[0] === "a2g.state.delta");
    expect(deltas.length).toBeGreaterThanOrEqual(1);
    expect(deltas.length).toBeLessThanOrEqual(2);
    unmount();
  });

  it("attributes tool-handler-driven changes as agent (no LIFO supersede)", async () => {
    vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({} as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    const notifySpy = vi.spyOn(A2GClient.prototype, "notify").mockImplementation(() => undefined);
    let clientRef!: A2GClient;
    const Comp = (): React.JSX.Element => {
      const c = useAgentBus();
      clientRef = c;
      const [v, setV] = useA2GState("timeline.state", { n: 0 });
      (globalThis as unknown as { __setV?: typeof setV }).__setV = setV;
      return el("div", { "data-testid": "v" }, String((v as { n: number }).n));
    };
    const { unmount } = render(el(AgentBusProvider, { token: "t", appId: "a", instanceId: "w" }, el(Comp, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    const setV = (globalThis as unknown as { __setV: (v: { n: number }) => void }).__setV;
    // Set from inside a tool handler: origin is captured at call time, so even
    // though the effect (and emit) runs after the flag resets, it stays agent.
    await act(async () => {
      clientRef.insideToolHandler = true;
      setV({ n: 9 });
      clientRef.insideToolHandler = false;
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    const deltas = notifySpy.mock.calls.filter((c) => c[0] === "a2g.state.delta");
    expect(deltas.length).toBeGreaterThanOrEqual(1);
    expect((deltas[deltas.length - 1] as Array<{ origin?: string }>)[1]).toMatchObject({ origin: "agent" });
    unmount();
  });
});

describe("useA2GEvent", () => {
  it("emit identity is stable across re-renders", async () => {
    vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({} as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "notify").mockImplementation(() => undefined);
    const seen: Array<(p: unknown) => void> = [];
    const Comp = ({ k }: { k: number }): React.JSX.Element => {
      const emit = useA2GEvent("render.completed");
      seen.push(emit);
      return el("div", null, String(k));
    };
    const Wrap = (): React.JSX.Element => {
      const [k, setK] = useState(0);
      (globalThis as unknown as { __setK?: typeof setK }).__setK = setK;
      return el(Comp, { k });
    };
    render(el(AgentBusProvider, { token: "t", appId: "a", instanceId: "w" }, el(Wrap, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    const setK = (globalThis as unknown as { __setK: (n: number) => void }).__setK;
    await act(async () => {
      setK(1);
    });
    await act(async () => {
      setK(2);
    });
    expect(seen.length).toBeGreaterThanOrEqual(3);
    expect(seen[0]).toBe(seen[seen.length - 1]);
  });
});

describe("spec object forms (§13)", () => {
  it("useA2GTool({ name, description, ... }) registers with description", async () => {
    vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({} as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "notify").mockImplementation(() => undefined);
    const registerSpy = vi.spyOn(A2GClient.prototype, "registerTool");
    const Comp = (): React.JSX.Element => {
      useA2GTool({
        name: "timeline.seek",
        description: "Moves the playhead",
        tier: "mutate",
        defaultVisualMode: "telegraph",
        inputSchema: { type: "object" },
        handler: async () => ({ ok: true }),
      });
      return el("div", null, "tool");
    };
    const { unmount } = render(el(AgentBusProvider, { token: "t", appId: "a", instanceId: "w" }, el(Comp, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    expect(registerSpy).toHaveBeenCalledTimes(1);
    expect(registerSpy.mock.calls[0]?.[0]).toBe("timeline.seek");
    expect(registerSpy.mock.calls[0]?.[2]).toMatchObject({ description: "Moves the playhead" });
    unmount();
  });

  it("useA2GState({ name, description, value }) syncs external value", async () => {
    vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({} as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    const notifySpy = vi.spyOn(A2GClient.prototype, "notify").mockImplementation(() => undefined);
    const Comp = ({ playheadMs }: { playheadMs: number }): React.JSX.Element => {
      useA2GState({ name: "timeline.state", description: "playhead", value: { playheadMs } });
      return el("div", null, String(playheadMs));
    };
    const Wrap = (): React.JSX.Element => {
      const [ms, setMs] = useState(0);
      (globalThis as unknown as { __setMs?: typeof setMs }).__setMs = setMs;
      return el(Comp, { playheadMs: ms });
    };
    const { unmount } = render(el(AgentBusProvider, { token: "t", appId: "a", instanceId: "w" }, el(Wrap, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });
    const setMs = (globalThis as unknown as { __setMs: (n: number) => void }).__setMs;
    await act(async () => {
      setMs(2400);
    });
    await act(async () => {
      await new Promise((r) => setTimeout(r, 20));
    });
    const deltas = notifySpy.mock.calls.filter((c) => c[0] === "a2g.state.delta");
    expect(deltas.length).toBeGreaterThanOrEqual(1);
    unmount();
  });

  it("supports v0.3.0 defaultCursorHint, locateTarget, and useA2GState targetRef", async () => {
    vi.spyOn(A2GClient.prototype, "connect").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "register").mockResolvedValue({} as never);
    vi.spyOn(A2GClient.prototype, "close").mockResolvedValue(undefined);
    vi.spyOn(A2GClient.prototype, "notify").mockImplementation(() => undefined);
    const registerToolSpy = vi.spyOn(A2GClient.prototype, "registerTool");
    const registerStateSpy = vi.spyOn(A2GClient.prototype, "registerState");

    const fakeEl = {
      getBoundingClientRect: () => ({ left: 10, top: 20, right: 90, bottom: 50, width: 80, height: 30 }),
    } as unknown as HTMLElement;
    const ref = { current: fakeEl };

    const Comp = (): React.JSX.Element => {
      useA2GState({
        name: "timeline.state",
        description: "state",
        targetRef: ref,
        value: { playheadMs: 0 },
      });
      useA2GTool({
        name: "timeline.seek",
        tier: "mutate",
        defaultCursorHint: "pointer",
        targetRef: ref,
        locateTarget: () => fakeEl,
        handler: async () => ({ ok: true }),
      });
      return el("div", null, "v03");
    };

    const { unmount } = render(el(AgentBusProvider, { token: "t", appId: "a", instanceId: "w" }, el(Comp, null)));
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10));
    });

    expect(registerToolSpy.mock.calls[0]?.[2]).toMatchObject({
      defaultCursorHint: "pointer",
      locateTarget: expect.any(Function),
    });
    expect(registerStateSpy.mock.calls[0]?.[2]).toMatchObject({
      getTarget: expect.any(Function),
    });
    unmount();
  });
});
