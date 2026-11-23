import { createContext, createElement, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { A2GClient } from "@agentbus/core";

export interface ProviderProps {
  url?: string | undefined;
  token: string;
  appId: string;
  appName?: string | undefined;
  instanceId: string;
  children: ReactNode;
  telegraphMs?: number | undefined;
}

type Status = "connecting" | "ready" | "reconnecting" | "error";

const Ctx = createContext<A2GClient | null>(null);
export const StatusCtx = createContext<Status>("connecting");

export function useAgentBus(): A2GClient {
  const c = useContext(Ctx);
  if (!c) throw new Error("useAgentBus must be used inside <AgentBusProvider>");
  return c;
}

export function useAgentBusStatus(): Status {
  return useContext(StatusCtx);
}

export function AgentBusProvider(props: ProviderProps): JSX.Element {
  const client = useMemo(
    () =>
      new A2GClient({
        url: props.url,
        token: props.token,
        appId: props.appId,
        appName: props.appName,
        instanceId: props.instanceId,
        ...(props.telegraphMs !== undefined ? { telegraphMs: props.telegraphMs } : {}),
      }),
    // Intentionally stable across re-renders: connection identity must not flap.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [props.url, props.token, props.appId, props.instanceId],
  );
  const [status, setStatus] = useState<Status>("connecting");

  useEffect(() => {
    let cancelled = false;
    const off = client.onStatus((s) => {
      if (!cancelled) setStatus(s);
    });
    // Single effect (no mounted guard): StrictMode dev mounts, simulates
    // unmount (cleanup closes), then remounts and connects again. `connect()`
    // resets the client's closed flag so re-dial works.
    void client
      .connect()
      .then(() => {
        if (cancelled) return client.register().catch(() => undefined);
        return client.register().catch(() => setStatus("error"));
      })
      .catch(() => {
        if (!cancelled) setStatus("error");
      });
    return () => {
      cancelled = true;
      off();
      void client.close();
    };
  }, [client]);

  return createElement(
    Ctx.Provider,
    { value: client },
    createElement(StatusCtx.Provider, { value: status }, props.children),
  );
}
