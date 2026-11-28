export interface A2GTransport {
  readonly isConnected: boolean;
  send(text: string): Promise<void>;
  onMessage(handler: (line: string) => void): () => void;
  onError(handler: (err: Error) => void): () => void;
  onClose(handler: () => void): () => void;
  connect(): Promise<void>;
  close(): Promise<void>;
}

export type ConnectionStatus = "connecting" | "ready" | "reconnecting" | "disconnected" | "error";
