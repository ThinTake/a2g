import { IpcTransport, defaultIpcEndpoint } from "./ipc.js";
import { WsTransport } from "./ws.js";
import type { A2GTransport, ConnectionStatus } from "./types.js";

export interface ConnectionConfig {
  transport: "ipc" | "ws" | "auto";
  socketPath?: string;
  wsUrl?: string;
  token?: string;
}

export class ConnectionManager {
  private activeTransport: A2GTransport | null = null;
  private status: ConnectionStatus = "disconnected";
  private statusListeners = new Set<(status: ConnectionStatus) => void>();
  private messageListeners = new Set<(line: string) => void>();
  private reconnectTimeout: ReturnType<typeof setTimeout> | null = null;
  private attempt = 0;
  private closed = false;

  constructor(private config: ConnectionConfig) {}

  get currentStatus(): ConnectionStatus {
    return this.status;
  }

  get transport(): A2GTransport | null {
    return this.activeTransport;
  }

  get isConnected(): boolean {
    return this.status === "ready" && (this.activeTransport?.isConnected ?? false);
  }

  onStatusChange(listener: (status: ConnectionStatus) => void): () => void {
    this.statusListeners.add(listener);
    listener(this.status);
    return () => void this.statusListeners.delete(listener);
  }

  onMessage(listener: (line: string) => void): () => void {
    this.messageListeners.add(listener);
    return () => void this.messageListeners.delete(listener);
  }

  updateConfig(config: ConnectionConfig): void {
    this.config = config;
    if (!this.closed) {
      void this.reconnectNow();
    }
  }

  async connect(): Promise<void> {
    this.closed = false;
    this.attempt = 0;
    await this.dial();
  }

  async reconnectNow(): Promise<void> {
    this.clearReconnectTimer();
    this.attempt = 0;
    if (this.activeTransport) {
      await this.activeTransport.close().catch(() => undefined);
      this.activeTransport = null;
    }
    await this.dial();
  }

  async close(): Promise<void> {
    this.closed = true;
    this.clearReconnectTimer();
    if (this.activeTransport) {
      await this.activeTransport.close().catch(() => undefined);
      this.activeTransport = null;
    }
    this.setStatus("disconnected");
  }

  send(text: string): Promise<void> {
    if (!this.activeTransport || !this.isConnected) {
      return Promise.reject(new Error("Cannot send: transport not ready"));
    }
    return this.activeTransport.send(text);
  }

  private setStatus(s: ConnectionStatus): void {
    if (this.status !== s) {
      this.status = s;
      for (const listener of this.statusListeners) {
        try {
          listener(s);
        } catch (e) {
          console.error("Status listener error:", e);
        }
      }
    }
  }

  private clearReconnectTimer(): void {
    if (this.reconnectTimeout) {
      clearTimeout(this.reconnectTimeout);
      this.reconnectTimeout = null;
    }
  }

  private async dial(): Promise<void> {
    if (this.closed) return;
    this.setStatus("connecting");

    const preferred = this.config.transport;

    if (preferred === "ipc" || preferred === "auto") {
      const endpoint = this.config.socketPath && this.config.socketPath.trim()
        ? this.config.socketPath.trim()
        : defaultIpcEndpoint();
      const ipc = new IpcTransport(endpoint);
      try {
        await ipc.connect();
        this.bindTransport(ipc);
        this.attempt = 0;
        this.setStatus("ready");
        return;
      } catch (err) {
        if (preferred === "ipc") {
          this.scheduleReconnect();
          return;
        }
        // If "auto", fall through to try WebSocket
      }
    }

    if (preferred === "ws" || preferred === "auto") {
      const wsUrl = this.config.wsUrl || "ws://127.0.0.1:4120/v1/a2g";
      const ws = new WsTransport(wsUrl, this.config.token);
      try {
        await ws.connect();
        this.bindTransport(ws);
        this.attempt = 0;
        this.setStatus("ready");
        return;
      } catch (err) {
        this.scheduleReconnect();
        return;
      }
    }

    this.scheduleReconnect();
  }

  private bindTransport(transport: A2GTransport): void {
    this.activeTransport = transport;

    transport.onMessage((line) => {
      for (const l of this.messageListeners) {
        try {
          l(line);
        } catch (e) {
          console.error("Message dispatch error:", e);
        }
      }
    });

    transport.onClose(() => {
      if (!this.closed) {
        this.activeTransport = null;
        this.scheduleReconnect();
      }
    });

    transport.onError(() => {
      if (!this.closed) {
        this.scheduleReconnect();
      }
    });
  }

  private scheduleReconnect(): void {
    if (this.closed) return;
    this.setStatus("reconnecting");
    this.clearReconnectTimer();

    this.attempt += 1;
    // Exponential backoff with jitter capped at 10s (§3.4)
    const delay = Math.min(10_000, 500 * Math.pow(1.5, Math.min(this.attempt, 8))) + Math.random() * 250;

    this.reconnectTimeout = setTimeout(() => {
      if (!this.closed) {
        void this.dial();
      }
    }, delay);
  }
}
