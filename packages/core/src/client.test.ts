import { describe, expect, it, vi } from "vitest";
import { A2GClient } from "./client.js";

// Minimal fake WebSocket: records sends, lets tests drive messages.
class FakeWS {
  static OPEN = 1;
  readyState = 1;
  sent: string[] = [];
  onopen: ((e: unknown) => void) | null = null;
  onmessage: ((e: { data: string }) => void) | null = null;
  onerror: ((e: unknown) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(
    public url: string,
    public protocols: string[],
  ) {
    setTimeout(() => this.onopen?.({}), 0);
  }
  send(s: string): void {
    this.sent.push(s);
  }
  close(): void {
    this.onclose?.();
  }
  peer(text: string): void {
    this.onmessage?.({ data: text });
  }
}

function makeClient(token = "tok") {
  let ws: FakeWS | null = null;
  const client = new A2GClient({
    token,
    appId: "studio.j2v.editor",
    instanceId: "win-1",
    wsFactory: ((url: string, protocols: string[]) => {
      ws = new FakeWS(url, protocols);
      return ws as unknown as WebSocket;
    }) as never,
  });
  return { client, getWs: () => ws as unknown as FakeWS | null };
}

describe("A2GClient", () => {
  it("stale dial that opens after close is shut, only newest socket lives", async () => {
    const sockets: Array<{ open: () => void; closed: boolean }> = [];
    const client = new A2GClient({
      token: "tok",
      appId: "studio.j2v.editor",
      instanceId: "win-1",
      wsFactory: (() => {
        let entry!: { open: () => void; closed: boolean };
        const ws = {
          readyState: 1,
          sent: [] as string[],
          onopen: null as null | ((e: unknown) => void),
          onmessage: null as null | ((e: { data: string }) => void),
          onerror: null as null | ((e: unknown) => void),
          onclose: null as null | (() => void),
          send(_s: string): void {},
          close(): void {
            entry.closed = true;
          },
          peer(_t: string): void {},
        };
        entry = {
          closed: false,
          open: () => ws.onopen?.({}),
        };
        sockets.push(entry);
        return ws as unknown as WebSocket;
      }) as never,
    });
    // First dial opens slowly: start connect, close before it opens, dial again.
    const first = client.connect();
    await client.close();
    const second = client.connect();
    // Late open of the superseded socket must close itself, not claim the client.
    sockets[0]?.open();
    await expect(first).rejects.toMatchObject({ code: -32005 });
    sockets[1]?.open();
    await second;
    await new Promise((r) => setTimeout(r, 10));
    expect(sockets[0]?.closed).toBe(true);
    expect(sockets[1]?.closed).toBe(false);
    await client.close();
  });

  it("connect sends subprotocols incl token", async () => {
    const { client, getWs } = makeClient("secret");
    await client.connect();
    expect(getWs()?.protocols).toContain("a2g.v1");
    expect(getWs()?.protocols).toContain("token.secret");
    await client.close();
  });

  it("reconnect redials restore registration plus full capabilities", async () => {
    const { client, getWs } = makeClient();
    await client.connect();
    let ws = getWs();
    if (!ws) throw new Error("no ws");
    // Initial explicit register (provider flow).
    const regP = client.register();
    const regLine = ws.sent[ws.sent.length - 1] ?? "";
    const regMsg = JSON.parse(regLine) as { id: string; method: string };
    expect(regMsg.method).toBe("a2g.session.register");
    ws.peer(JSON.stringify({ jsonrpc: "2.0", id: regMsg.id, result: { registered: true } }));
    await regP;

    client.registerTool("timeline.seek", async () => ({ ok: true }), { tier: "mutate" });
    client.registerState("timeline.state", { n: 1 });
    client.registerEvent("render.completed");
    await new Promise((r) => setTimeout(r, 10));

    // Drop and redial: the new dial must re-register and re-publish everything.
    await client.close();
    const second = client.connect();
    await new Promise((r) => setTimeout(r, 10));
    ws = getWs();
    if (!ws) throw new Error("no ws2");
    const regLine2 = ws.sent.find((s) => s.includes("a2g.session.register")) ?? "";
    expect(regLine2).not.toBe("");
    const regMsg2 = JSON.parse(regLine2) as { id: string };
    const done = second;
    ws.peer(JSON.stringify({ jsonrpc: "2.0", id: regMsg2.id, result: { registered: true } }));
    await done;
    const patchLine = ws.sent.find((s) => s.includes("a2g.capabilities.patch")) ?? "";
    expect(patchLine).not.toBe("");
    const patch = JSON.parse(patchLine) as {
      method: string;
      params: { toolsAdded: unknown[]; statesAdded: unknown[]; eventsAdded: unknown[] };
    };
    expect(patch.method).toBe("a2g.capabilities.patch");
    expect(patch.params.toolsAdded).toHaveLength(1);
    expect(patch.params.statesAdded).toHaveLength(1);
    expect(patch.params.eventsAdded).toHaveLength(1);
    await client.close();
  });

  it("initial register publishes pre-mounted capabilities snapshot", async () => {
    // Real mount order: children register tools/states BEFORE the parent's
    // connect effect opens the socket, so the batched patch flushes into the
    // void. register() must re-publish the full snapshot on success.
    const { client, getWs } = makeClient();
    client.registerTool("timeline.seek", async () => ({ ok: true }), { tier: "mutate" });
    client.registerState("timeline.state", { n: 1 });
    client.registerEvent("render.completed");
    await new Promise((r) => setTimeout(r, 10)); // let the premature batch flush drop
    await client.connect();
    const ws = getWs();
    if (!ws) throw new Error("no ws");
    const regP = client.register();
    const regLine = ws.sent[ws.sent.length - 1] ?? "";
    const regMsg = JSON.parse(regLine) as { id: string; method: string };
    expect(regMsg.method).toBe("a2g.session.register");
    ws.peer(JSON.stringify({ jsonrpc: "2.0", id: regMsg.id, result: { registered: true } }));
    await regP;
    const patchLine = ws.sent.find((s) => s.includes("a2g.capabilities.patch")) ?? "";
    expect(patchLine).not.toBe("");
    const patch = JSON.parse(patchLine) as {
      params: { toolsAdded: unknown[]; statesAdded: unknown[]; eventsAdded: unknown[] };
    };
    expect(patch.params.toolsAdded).toHaveLength(1);
    expect(patch.params.statesAdded).toHaveLength(1);
    expect(patch.params.eventsAdded).toHaveLength(1);
    await client.close();
  });

  it("register + invoke round-trip", async () => {
    const { client, getWs } = makeClient();
    await client.connect();
    const regP = client.register();
    const ws = getWs();
    if (!ws) throw new Error("no ws");
    const regLine = ws.sent[ws.sent.length - 1] ?? "";
    const regMsg = JSON.parse(regLine) as { id: string };
    ws.peer(JSON.stringify({ jsonrpc: "2.0", id: regMsg.id, result: { registered: true } }));
    await regP;

    const callP = client.invoke("a2g.session.ping", {});
    const line = ws.sent[ws.sent.length - 1] ?? "";
    const msg = JSON.parse(line) as { id: string };
    ws.peer(JSON.stringify({ jsonrpc: "2.0", id: msg.id, result: { ok: true } }));
    await expect(callP).resolves.toEqual({ ok: true });
    await client.close();
  });

  it("answers broker ping", async () => {
    const { client, getWs } = makeClient();
    await client.connect();
    const ws = getWs();
    if (!ws) throw new Error("no ws");
    ws.peer(JSON.stringify({ jsonrpc: "2.0", id: "ping-1", method: "a2g.session.ping" }));
    await new Promise((r) => setTimeout(r, 10));
    const last = ws.sent[ws.sent.length - 1] ?? "";
    expect(JSON.parse(last)).toMatchObject({ id: "ping-1", result: { ok: true } });
    await client.close();
  });

  it("unknown method -> -32601", async () => {
    const { client, getWs } = makeClient();
    await client.connect();
    const ws = getWs();
    if (!ws) throw new Error("no ws");
    ws.peer(JSON.stringify({ jsonrpc: "2.0", id: "u1", method: "nope.method" }));
    await new Promise((r) => setTimeout(r, 10));
    const last = JSON.parse(ws.sent[ws.sent.length - 1] ?? "{}") as { error: { code: number } };
    expect(last.error.code).toBe(-32601);
    await client.close();
  });

  it("tool invoke routes to handler + cancel aborts", async () => {
    const { client, getWs } = makeClient();
    await client.connect();
    const ws = getWs();
    if (!ws) throw new Error("no ws");
    const seen: string[] = [];
    client.registerTool("timeline.seek", async (_args, { signal }) => {
      await new Promise((_, rej) => {
        if (signal.aborted) rej(Object.assign(new Error("aborted"), { code: -32010 }));
        signal.addEventListener("abort", () => rej(Object.assign(new Error("aborted"), { code: -32010 })), { once: true });
      });
      seen.push("ran");
      return { ok: true };
    }, { tier: "mutate", visualMode: "fast" });
    // Broker -> app invoke (use correlation id distinct from controller).
    ws.peer(
      JSON.stringify({ jsonrpc: "2.0", id: "corr-1", method: "a2g.tool.invoke", params: { target: "a2g://studio.j2v.editor/win-1/tools/timeline.seek", arguments: {} } }),
    );
    await new Promise((r) => setTimeout(r, 20));
    // Cancel in flight.
    ws.peer(JSON.stringify({ jsonrpc: "2.0", method: "a2g.tool.cancel", params: { requestId: "corr-1" } }));
    await new Promise((r) => setTimeout(r, 20));
    expect(seen).toEqual([]);
    const last = JSON.parse(ws.sent[ws.sent.length - 1] ?? "{}") as { error: { code: number } };
    expect([-32010, -32005]).toContain(last.error.code);
    await client.close();
    void vi;
  });

  it("async_job returns accepted + streams a2g.tool.progress", async () => {
    const { client, getWs } = makeClient();
    await client.connect();
    const ws = getWs();
    if (!ws) throw new Error("no ws");
    client.registerTool(
      "render.export",
      async (_args, { reportProgress }) => {
        reportProgress?.({ jobId: "job-1", progress: 0.5, message: "half" });
        return { status: "accepted", jobId: "job-1", completionTopic: "a2g://studio.j2v.editor/win-1/events/render.completed" };
      },
      { tier: "mutate", visualMode: "fast", executionMode: "async_job" },
    );
    ws.peer(
      JSON.stringify({ jsonrpc: "2.0", id: "corr-async", method: "a2g.tool.invoke", params: { target: "a2g://studio.j2v.editor/win-1/tools/render.export", arguments: {} } }),
    );
    await new Promise((r) => setTimeout(r, 30));
    const lines = ws.sent.map((s) => JSON.parse(s) as { method?: string; params?: { requestId?: string; progress?: number }; result?: { status?: string; jobId?: string } });
    const progress = lines.find((l) => l.method === "a2g.tool.progress");
    expect(progress?.params?.requestId).toBe("corr-async");
    expect(progress?.params?.progress).toBe(0.5);
    const reply = lines.find((l) => l.result?.status === "accepted");
    expect(reply?.result?.jobId).toBe("job-1");
    await client.close();
  });

  it("telegraph invoke with undo shows 4000ms undo toast", async () => {
    const { client, getWs } = makeClient();
    await client.connect();
    const ws = getWs();
    if (!ws) throw new Error("no ws");
    client.registerTool("timeline.seek", async () => ({ data: { at: 3 }, undo: async () => undefined }), { tier: "mutate", visualMode: "telegraph" });
    ws.peer(
      JSON.stringify({ jsonrpc: "2.0", id: "corr-undo", method: "a2g.tool.invoke", params: { target: "a2g://studio.j2v.editor/win-1/tools/timeline.seek", arguments: {} } }),
    );
    await new Promise((r) => setTimeout(r, 400));
    const reply = ws.sent.map((s) => JSON.parse(s) as { id?: string; result?: { status?: string; undoAvailable?: boolean } }).find((l) => l.id === "corr-undo");
    expect(reply?.result?.status).toBe("completed");
    expect(reply?.result?.undoAvailable).toBe(true);
    // Toast host mounted (shadow DOM holds the pill; host presence proves showUndoToast ran).
    expect(document.getElementById("agentbus-visual-root")).not.toBeNull();
    await client.close();
  });

  it("handles a2g.ui.locate with dynamic locateTarget, screen coordinates, and null fallback", async () => {
    const { client, getWs } = makeClient();
    await client.connect();
    const ws = getWs();
    if (!ws) throw new Error("no ws");

    const rowEl = {
      getBoundingClientRect: () => ({ left: 40, top: 60, right: 180, bottom: 96, width: 140, height: 36 }),
      scrollIntoView: vi.fn(),
    } as unknown as HTMLElement;

    client.registerTool("timeline.seek", async () => ({ ok: true }), {
      tier: "mutate",
      defaultCursorHint: "pointer",
      locateTarget: (args) => ((args as { timestampMs?: number })?.timestampMs === 2400 ? rowEl : null),
    });
    client.registerTool("backend.headless", async () => ({ ok: true }), { tier: "read" });

    ws.peer(
      JSON.stringify({
        jsonrpc: "2.0",
        id: "loc-hit",
        method: "a2g.ui.locate",
        params: {
          target: "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
          arguments: { timestampMs: 2400 },
          scrollIntoView: true,
        },
      }),
    );
    ws.peer(
      JSON.stringify({
        jsonrpc: "2.0",
        id: "loc-miss",
        method: "a2g.ui.locate",
        params: {
          target: "a2g://studio.j2v.editor/win-1/tools/backend.headless",
          scrollIntoView: false,
        },
      }),
    );

    await new Promise((r) => setTimeout(r, 20));
    const replies = ws.sent.map((s) => JSON.parse(s) as { id?: string; result?: { targetRect?: { width: number } | null; cursorHint?: string; reason?: string } });
    const hit = replies.find((r) => r.id === "loc-hit");
    const miss = replies.find((r) => r.id === "loc-miss");
    expect(hit?.result?.targetRect?.width).toBe(140);
    expect(hit?.result?.cursorHint).toBe("pointer");
    expect(miss?.result?.targetRect).toBeNull();
    expect(miss?.result?.reason).toBe("no_visual_target");

    await client.close();
  });
});
