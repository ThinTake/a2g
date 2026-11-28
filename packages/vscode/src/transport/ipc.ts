import * as net from "node:net";
import * as os from "node:os";
import * as path from "node:path";
import type { A2GTransport } from "./types.js";

export const MAX_LINE_LEN = 16 * 1024 * 1024; // 16 MB per spec §3.3

export function defaultIpcEndpoint(): string {
  if (process.platform === "win32") {
    const user = process.env.USERNAME ?? process.env.USER ?? "default";
    const safe = user.replace(/[^a-zA-Z0-9]/g, "_");
    return `\\\\.\\pipe\\agentbus-${safe}-v1`;
  }

  if (process.env.XDG_RUNTIME_DIR) {
    return path.join(process.env.XDG_RUNTIME_DIR, "agentbus", "abusd.sock");
  }

  if (process.platform === "darwin") {
    const home = process.env.HOME ?? os.homedir();
    return path.join(home, "Library", "Application Support", "agentbus", "abusd.sock");
  }

  const uid = typeof process.getuid === "function" ? process.getuid() : 1000;
  return `/tmp/agentbus-${uid}/abusd.sock`;
}

export class IpcTransport implements A2GTransport {
  private socket: net.Socket | null = null;
  private messageHandlers = new Set<(line: string) => void>();
  private errorHandlers = new Set<(err: Error) => void>();
  private closeHandlers = new Set<() => void>();
  private buffer = "";

  constructor(readonly endpoint: string = defaultIpcEndpoint()) {}

  get isConnected(): boolean {
    return this.socket !== null && !this.socket.destroyed && this.socket.readyState === "open";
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
      this.closeInternal();
      this.buffer = "";

      const socket = net.connect(this.endpoint);
      this.socket = socket;

      let connected = false;

      const onConnect = (): void => {
        connected = true;
        socket.removeListener("error", onInitialError);
        resolve();
      };

      const onInitialError = (err: Error): void => {
        if (!connected) {
          socket.destroy();
          this.socket = null;
          reject(err);
        }
      };

      socket.once("connect", onConnect);
      socket.once("error", onInitialError);

      socket.on("data", (chunk: Buffer) => {
        this.buffer += chunk.toString("utf8");
        if (this.buffer.length > MAX_LINE_LEN) {
          const err = new Error(`Framing error: message exceeded ${MAX_LINE_LEN} bytes`);
          this.emitError(err);
          this.closeInternal();
          return;
        }

        let newlineIndex: number;
        while ((newlineIndex = this.buffer.indexOf("\n")) !== -1) {
          const line = this.buffer.slice(0, newlineIndex).trim();
          this.buffer = this.buffer.slice(newlineIndex + 1);
          if (line.length > 0) {
            for (const h of this.messageHandlers) {
              try {
                h(line);
              } catch (e) {
                console.error("IPC message handler error:", e);
              }
            }
          }
        }
      });

      socket.on("error", (err: Error) => {
        if (connected) {
          this.emitError(err);
        }
      });

      socket.on("close", () => {
        const wasConnected = connected;
        this.socket = null;
        if (wasConnected) {
          for (const h of this.closeHandlers) h();
        }
      });
    });
  }

  send(text: string): Promise<void> {
    return new Promise((resolve, reject) => {
      if (!this.isConnected || !this.socket) {
        reject(new Error("IPC socket not connected"));
        return;
      }

      // Compact NDJSON terminated by 0x0A (§3.3)
      const data = text.endsWith("\n") ? text : text + "\n";
      this.socket.write(data, "utf8", (err) => {
        if (err) reject(err);
        else resolve();
      });
    });
  }

  close(): Promise<void> {
    this.closeInternal();
    return Promise.resolve();
  }

  private closeInternal(): void {
    if (this.socket) {
      try {
        this.socket.destroy();
      } catch {
        /* ignore */
      }
      this.socket = null;
    }
    this.buffer = "";
  }

  private emitError(err: Error): void {
    for (const h of this.errorHandlers) h(err);
  }
}
