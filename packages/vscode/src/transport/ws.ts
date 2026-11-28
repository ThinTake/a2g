import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import type { A2GTransport } from "./types.js";

export function resolveToken(explicitToken?: string): string {
  if (explicitToken && explicitToken.trim()) {
    return explicitToken.trim();
  }

  // Precedence: $AGENTBUS_STATE_DIR/session.token -> $XDG_CONFIG_HOME/agentbus/session.token -> ~/.config/agentbus/session.token
  const candidates: (string | undefined)[] = [
    process.env.AGENTBUS_STATE_DIR ? path.join(process.env.AGENTBUS_STATE_DIR, "session.token") : undefined,
    process.env.XDG_CONFIG_HOME ? path.join(process.env.XDG_CONFIG_HOME, "agentbus", "session.token") : undefined,
    path.join(process.env.HOME ?? process.env.USERPROFILE ?? os.homedir(), ".config", "agentbus", "session.token"),
  ];

  for (const c of candidates) {
    if (c && fs.existsSync(c)) {
      try {
        const content = fs.readFileSync(c, "utf8").trim();
        if (content) return content;
      } catch {
        /* ignore */
      }
    }
  }

  return "";
}

export class WsTransport implements A2GTransport {
  private ws: WebSocket | null = null;
  private messageHandlers = new Set<(line: string) => void>();
  private errorHandlers = new Set<(err: Error) => void>();
  private closeHandlers = new Set<() => void>();

  constructor(
    readonly url: string = "ws://127.0.0.1:4120/v1/a2g",
    private explicitToken?: string,
  ) {}

  get isConnected(): boolean {
    return this.ws !== null && this.ws.readyState === 1;
  }

  onMessage(handler: (line: string) => void): () => void {
    this.messageHandlers.add(handler);
    return () => void this.messageHandlers.delete(handler);
  }

  onError(handler: (err: Error) => void): () => void {
    this.errorHandlers.add(handler);
    return () => void this.errorHandlers.delete(handler);
  }

  onClose(handler: () => void): () => void {
    this.closeHandlers.add(handler);
    return () => void this.closeHandlers.delete(handler);
  }

  connect(): Promise<void> {
    return new Promise((resolve, reject) => {
      this.close();

      const token = resolveToken(this.explicitToken);
      if (!token) {
        reject(new Error("Cannot connect via WebSocket: no session.token found"));
        return;
      }

      const protocols = ["a2g.v1", `token.${token}`];
      let ws: WebSocket;

      try {
        const WS = (globalThis as unknown as { WebSocket: new (u: string, p: string[]) => WebSocket }).WebSocket;
        if (!WS) {
          reject(new Error("globalThis.WebSocket is not available"));
          return;
        }
        ws = new WS(this.url, protocols);
      } catch (e) {
        reject(e instanceof Error ? e : new Error(String(e)));
        return;
      }

      this.ws = ws;
      let settled = false;

      const timeout = setTimeout(() => {
        if (!settled) {
          settled = true;
          try {
            ws.close();
          } catch {
            /* ignore */
          }
          this.ws = null;
          reject(new Error("WebSocket connection timed out"));
        }
      }, 10_000);

      ws.onopen = () => {
        if (settled) return;
        settled = true;
        clearTimeout(timeout);
        resolve();
      };

      ws.onerror = (ev: Event) => {
        const err = new Error(`WebSocket error: ${(ev as { message?: string }).message ?? "unknown"}`);
        if (!settled) {
          settled = true;
          clearTimeout(timeout);
          this.ws = null;
          reject(err);
        } else {
          for (const h of this.errorHandlers) h(err);
        }
      };

      ws.onclose = () => {
        this.ws = null;
        if (settled) {
          for (const h of this.closeHandlers) h();
        }
      };

      ws.onmessage = (ev: MessageEvent) => {
        const data = String(ev.data);
        for (const h of this.messageHandlers) {
          try {
            h(data);
          } catch (e) {
            console.error("WS message handler error:", e);
          }
        }
      };
    });
  }

  send(text: string): Promise<void> {
    if (!this.isConnected || !this.ws) {
      return Promise.reject(new Error("WebSocket not connected"));
    }
    this.ws.send(text);
    return Promise.resolve();
  }

  close(): Promise<void> {
    if (this.ws) {
      try {
        this.ws.close();
      } catch {
        /* ignore */
      }
      this.ws = null;
    }
    return Promise.resolve();
  }
}
