import { useCallback, useEffect } from "react";
import { useAgentBus } from "./provider.js";

/** Register an event topic on mount; returns a memoized emit(payload). */
export function useA2GEvent<T = unknown>(topic: string, opts?: { description?: string | undefined }): (payload: T) => void {
  const client = useAgentBus();
  useEffect(() => {
    const emit = client.registerEvent(topic, {
      ...(opts?.description !== undefined ? { description: opts.description } : {}),
    });
    void emit;
    return () => {
      client.capabilities.unregisterEvent(`${client.canonicalInstanceUri()}/events/${topic}`);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client, topic]);

  return useCallback(
    (payload: T) => {
      client.notify("a2g.events.emit", {
        topic: `${client.canonicalInstanceUri()}/events/${topic}`,
        timestamp: Date.now(),
        payload,
      });
    },
    [client, topic],
  );
}
