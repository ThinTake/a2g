import { createContext, createElement, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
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
  const mounted = useRef(false);

  useEffect(() => {
    if (mounted.current) return;
    mounted.current = true;
    let cancelled = false;
    const off = client.onStatus((s) => {
      if (!cancelled) setStatus(s);
    });
    void client
      .connect()
      .then(() => client.register())
      .catch(() => undefined);
    return () => {
      cancelled = false;
      // StrictMode double-mount: second effect reuses the same client; only
      // close on real unmount (tracked via outer ref in tests with single mount).
      off();
    };
  }, [client]);

  useEffect(() => {
    return () => {
      void client.close();
    };
  }, [client]);

  return createElement(
    Ctx.Provider,
    { value: client },
    createElement(StatusCtx.Provider, { value: status }, props.children),
  );
}
