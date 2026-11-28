import { describe, it, expect } from "vitest";
import { defaultIpcEndpoint, MAX_LINE_LEN } from "../src/transport/ipc.js";
import { resolveToken } from "../src/transport/ws.js";
import type { A2GTransport } from "../src/transport/types.js";

describe("Transport Layer", () => {
  it("computes default IPC endpoint matching platform", () => {
    const ep = defaultIpcEndpoint();
    expect(typeof ep).toBe("string");
    if (process.platform === "win32") {
      expect(ep.startsWith("\\\\.\\pipe\\agentbus-")).toBe(true);
      expect(ep.endsWith("-v1")).toBe(true);
    } else {
      expect(ep).toMatch(/abusd\.sock$/);
    }
  });

  it("resolves token when explicit token is passed", () => {
    const token = resolveToken("custom-token-123");
    expect(token).toBe("custom-token-123");
  });

  it("handles mock transport connection and message passing", async () => {
    class MockTransport implements A2GTransport {
      isConnected = false;
      sent: string[] = [];
      handlers = new Set<(s: string) => void>();

      async connect(): Promise<void> {
        this.isConnected = true;
      }
      async send(text: string): Promise<void> {
        this.sent.push(text);
      }
      onMessage(h: (s: string) => void) {
        this.handlers.add(h);
        return () => this.handlers.delete(h);
      }
      onError() {
        return () => {};
      }
      onClose() {
        return () => {};
      }
      async close(): Promise<void> {
        this.isConnected = false;
      }
    }

    const t = new MockTransport();
    await t.connect();
    expect(t.isConnected).toBe(true);

    const received: string[] = [];
    t.onMessage((msg) => received.push(msg));

    for (const h of t.handlers) h('{"jsonrpc":"2.0","method":"ping"}');
    expect(received).toEqual(['{"jsonrpc":"2.0","method":"ping"}']);

    await t.send("hello");
    expect(t.sent).toEqual(["hello"]);
  });

  it("enforces MAX_LINE_LEN constant", () => {
    expect(MAX_LINE_LEN).toBe(16 * 1024 * 1024);
  });
});
