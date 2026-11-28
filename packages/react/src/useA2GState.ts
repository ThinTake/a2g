import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useAgentBus } from "./provider.js";

export interface A2GStateSpec<T> {
  name: string;
  description?: string | undefined;
  /** Live value from existing component/store state (§14): synced on change. */
  value: T;
  targetRef?: { current: HTMLElement | null } | undefined;
  schema?: Record<string, unknown> | undefined;
  debounceMs?: number | undefined;
}

/**
 * Legacy owned-state form: `useA2GState(name, initial, opts)` owns the value
 * and returns `[value, setValue]` like `useState`.
 */
export function useA2GState<T>(
  name: string,
  initial: T,
  opts?: {
    debounceMs?: number | undefined;
    description?: string | undefined;
    schema?: Record<string, unknown> | undefined;
    targetRef?: { current: HTMLElement | null } | undefined;
  },
): [T, Dispatch<SetStateAction<T>>];
/**
 * Spec form (§14): `useA2GState({ name, description, targetRef, value })` synchronizes
 * existing component/store state without owning it. Returns void.
 */
export function useA2GState<T>(spec: A2GStateSpec<T>): void;
export function useA2GState<T>(
  nameOrSpec: string | A2GStateSpec<T>,
  initial?: T,
  opts?: {
    debounceMs?: number | undefined;
    description?: string | undefined;
    schema?: Record<string, unknown> | undefined;
    targetRef?: { current: HTMLElement | null } | undefined;
  },
): [T, Dispatch<SetStateAction<T>>] | void {
  const client = useAgentBus();
  const isSpec = typeof nameOrSpec === "object" && nameOrSpec !== null;
  const name = isSpec ? (nameOrSpec as A2GStateSpec<T>).name : (nameOrSpec as string);
  const description = isSpec
    ? (nameOrSpec as A2GStateSpec<T>).description
    : opts?.description;
  const schema = isSpec ? (nameOrSpec as A2GStateSpec<T>).schema : opts?.schema;
  const debounceMs = isSpec ? (nameOrSpec as A2GStateSpec<T>).debounceMs : opts?.debounceMs;
  const targetRef = isSpec ? (nameOrSpec as A2GStateSpec<T>).targetRef : opts?.targetRef;
  const targetRefRef = useRef(targetRef);
  targetRefRef.current = targetRef;
  const externalValue = isSpec ? (nameOrSpec as A2GStateSpec<T>).value : undefined;

  const [value, setValue] = useState<T>(() =>
    isSpec ? (nameOrSpec as A2GStateSpec<T>).value : (initial as T),
  );
  const valueRef = useRef(value);
  valueRef.current = value;
  const uriRef = useRef<string | null>(null);
  // Origin of the next change, captured at setState call time. Tool handlers
  // run with client.insideToolHandler=true, so their mutations echo back as
  // agent deltas (no LIFO supersede); direct UI edits stay human (supersede).
  const originRef = useRef<"human" | "agent" | "system">("human");
  const setWrapped: Dispatch<SetStateAction<T>> = useCallback(
    (action) => {
      originRef.current = client.insideToolHandler ? "agent" : "human";
      setValue(action);
    },
    [client],
  );

  useEffect(() => {
    const uri = client.registerState(name, valueRef.current, {
      ...(description !== undefined ? { description } : {}),
      ...(schema !== undefined ? { schema } : {}),
      ...(targetRef !== undefined ? { getTarget: () => targetRefRef.current?.current ?? null } : {}),
    });
    uriRef.current = uri;
    // No `a2g.state.snapshot` notification listener: broker→app resync is a
    // JSON-RPC REQUEST handled in `A2GClient.routeRequest`, not a broadcast.
    // The old notification+invoke round-trip is removed (it double-answered
    // and invoked a non-existent broker method).
    return () => {
      if (uriRef.current) {
        client.states.flush(uriRef.current, (d) => client.notify("a2g.state.delta", d));
        client.capabilities.unregisterState(name);
        client.states.unregisterState(uriRef.current);
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client, name]);

  // Keep the registered snapshot in sync. Spec form tracks the parent's live
  // value; legacy form tracks owned useState.
  const synced = isSpec ? externalValue : value;
  const syncedRef = useRef(synced);
  syncedRef.current = synced;
  useEffect(() => {
    const uri = uriRef.current;
    if (!uri) return;
    const origin = originRef.current;
    originRef.current = "human";
    client.states.setState(uri, syncedRef.current as T, {
      origin,
      ...(debounceMs !== undefined ? { debounceMs } : {}),
      emit: (d) => client.notify("a2g.state.delta", d),
    });
  }, [client, synced, debounceMs]);

  if (isSpec) return undefined;
  return [value, setWrapped];
}
