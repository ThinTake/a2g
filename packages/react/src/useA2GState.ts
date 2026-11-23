import { useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useAgentBus } from "./provider.js";

export function useA2GState<T>(
  name: string,
  initial: T,
  opts?: { debounceMs?: number | undefined; description?: string | undefined; schema?: Record<string, unknown> | undefined },
): [T, Dispatch<SetStateAction<T>>] {
  const client = useAgentBus();
  const [value, setValue] = useState<T>(initial);
  const valueRef = useRef(value);
  valueRef.current = value;
  const uriRef = useRef<string | null>(null);

  useEffect(() => {
    const uri = client.registerState(name, valueRef.current, {
      ...(opts?.description !== undefined ? { description: opts.description } : {}),
      ...(opts?.schema !== undefined ? { schema: opts.schema } : {}),
    });
    uriRef.current = uri;
    // Resync path: broker asks for snapshot; answer from current ref.
    const off = client.onNotification("a2g.state.snapshot", (p) => {
      const params = p as { uri?: string };
      if (params?.uri === uri) {
        const snap = client.states.snapshotOf(uri);
        if (snap) void client.invoke("a2g.state.snapshot", snap).catch(() => undefined);
      }
    });
    return () => {
      off();
      if (uriRef.current) {
        client.states.flush(uriRef.current, (d) => client.notify("a2g.state.delta", d));
        client.capabilities.unregisterState(name);
        client.states.unregisterState(uriRef.current);
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client, name]);

  useEffect(() => {
    const uri = uriRef.current;
    if (!uri) return;
    client.states.setState(uri, value, {
      origin: "human",
      ...(opts?.debounceMs !== undefined ? { debounceMs: opts.debounceMs } : {}),
      emit: (d) => client.notify("a2g.state.delta", d),
    });
  }, [client, value, opts?.debounceMs]);

  return [value, setValue];
}
