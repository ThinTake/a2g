import { describe, it, expect } from "vitest";
import { A2GBridge } from "../src/client/a2g-bridge.js";
import { ConnectionManager } from "../src/transport/connection.js";
import type { A2GTransport } from "../src/transport/types.js";

class MemoryTransport implements A2GTransport {
  isConnected = true;
  sentMessages: string[] = [];
  private messageHandlers = new Set<(line: string) => void>();
  private closeHandlers = new Set<() => void>();
  private errorHandlers = new Set<(e: Error) => void>();

  async connect(): Promise<void> {
    this.isConnected = true;
  }
  async send(text: string): Promise<void> {
    this.sentMessages.push(text);
  }
  onMessage(h: (line: string) => void): () => void {
    this.messageHandlers.add(h);
    return () => this.messageHandlers.delete(h);
  }
  onError(h: (err: Error) => void): () => void {
    this.errorHandlers.add(h);
    return () => this.errorHandlers.delete(h);
  }
  onClose(h: () => void): () => void {
    this.closeHandlers.add(h);
    return () => this.closeHandlers.delete(h);
  }
  async close(): Promise<void> {
    this.isConnected = false;
    for (const h of this.closeHandlers) h();
  }

  simulateIncoming(json: unknown): void {
    const line = JSON.stringify(json);
    for (const h of this.messageHandlers) h(line);
  }

  findResponse(id: string | number): any {
    for (let i = this.sentMessages.length - 1; i >= 0; i--) {
      try {
        const parsed = JSON.parse(this.sentMessages[i]!);
        if (parsed.id === id) return parsed;
      } catch {
        /* ignore */
      }
    }
    return undefined;
  }
}

describe("A2GBridge", () => {
  it("initializes and handles session ping", async () => {
    const memory = new MemoryTransport();
    const connMgr = new ConnectionManager({ transport: "auto" });

    const bridge = new A2GBridge(connMgr, {
      appId: "com.microsoft.vscode",
      instanceId: "test-win",
    });

    (connMgr as any).bindTransport(memory);
    (connMgr as any).status = "ready";

    expect(bridge.canonicalInstanceUri).toBe("a2g://com.microsoft.vscode/test-win");

    // Simulate broker ping request
    memory.simulateIncoming({
      jsonrpc: "2.0",
      id: "ping-1",
      method: "a2g.session.ping",
    });

    await new Promise((r) => setTimeout(r, 10));

    const pingResp = memory.findResponse("ping-1");
    expect(pingResp).toEqual({
      jsonrpc: "2.0",
      id: "ping-1",
      result: { ok: true },
    });
  });

  it("registers tool and handles invocation", async () => {
    const memory = new MemoryTransport();
    const connMgr = new ConnectionManager({ transport: "auto" });

    const bridge = new A2GBridge(connMgr, { instanceId: "test-win" });
    (connMgr as any).bindTransport(memory);
    (connMgr as any).status = "ready";

    let invokedWith: any = null;
    bridge.registerTool(
      "test.greet",
      async (args) => {
        invokedWith = args;
        return { message: `Hello, ${args.name}!` };
      },
      {
        description: "Test tool",
        tier: "read",
        inputSchema: { type: "object", properties: { name: { type: "string" } } },
      },
    );

    // Call tool
    memory.simulateIncoming({
      jsonrpc: "2.0",
      id: "call-1",
      method: "a2g.tool.invoke",
      params: {
        target: "a2g://com.microsoft.vscode/test-win/tools/test.greet",
        arguments: { name: "Agent" },
      },
    });

    await new Promise((r) => setTimeout(r, 20));

    expect(invokedWith).toEqual({ name: "Agent" });
    const callResp = memory.findResponse("call-1");
    expect(callResp).toBeDefined();
    expect(callResp.result.status).toBe("completed");
    expect(callResp.result.data).toEqual({ message: "Hello, Agent!" });
  });

  it("handles tool undo with actionId", async () => {
    const memory = new MemoryTransport();
    const connMgr = new ConnectionManager({ transport: "auto" });

    const bridge = new A2GBridge(connMgr, { instanceId: "test-win" });
    (connMgr as any).bindTransport(memory);
    (connMgr as any).status = "ready";

    let undoCalled = false;
    bridge.registerTool(
      "test.mutate",
      async () => ({
        data: { updated: true },
        undo: () => {
          undoCalled = true;
        },
      }),
      {
        description: "Mutate",
        tier: "mutate",
        undoable: true,
      },
    );

    memory.simulateIncoming({
      jsonrpc: "2.0",
      id: "mutate-1",
      method: "a2g.tool.invoke",
      params: {
        target: "a2g://com.microsoft.vscode/test-win/tools/test.mutate",
        arguments: {},
      },
    });

    await new Promise((r) => setTimeout(r, 20));
    const invokeResp = memory.findResponse("mutate-1");
    expect(invokeResp).toBeDefined();
    expect(invokeResp.result.undoAvailable).toBe(true);
    const actionId = invokeResp.result.actionId;
    expect(typeof actionId).toBe("string");

    // Now call a2g.tool.undo
    memory.simulateIncoming({
      jsonrpc: "2.0",
      id: "undo-1",
      method: "a2g.tool.undo",
      params: { actionId },
    });

    await new Promise((r) => setTimeout(r, 20));
    expect(undoCalled).toBe(true);
    const undoResp = memory.findResponse("undo-1");
    expect(undoResp.result).toEqual({ reverted: true, actionId });
  });

  it("handles state registration and snapshot query", async () => {
    const memory = new MemoryTransport();
    const connMgr = new ConnectionManager({ transport: "auto" });

    const bridge = new A2GBridge(connMgr, { instanceId: "test-win" });
    (connMgr as any).bindTransport(memory);
    (connMgr as any).status = "ready";

    const uri = bridge.registerState("active_file", { file: "index.ts" }, { description: "Active file" });

    memory.simulateIncoming({
      jsonrpc: "2.0",
      id: "snap-1",
      method: "a2g.state.snapshot",
      params: { uri },
    });

    await new Promise((r) => setTimeout(r, 20));
    const snapResp = memory.findResponse("snap-1");
    expect(snapResp).toBeDefined();
    expect(snapResp.result).toEqual({ file: "index.ts" });
  });
});
