// Human-takeover yielding: during the telegraph pre-execution window,
// capture-phase pointerdown/keydown on the target aborts before mutation.

export interface TakeoverArmed {
  disarm: () => void;
  readonly aborted: () => boolean;
}

export function armTakeover(
  target: HTMLElement | Document | null,
  onPreempt: () => void,
  opts?: { events?: string[] },
): TakeoverArmed {
  let hit = false;
  const events = opts?.events ?? ["pointerdown", "keydown"];
  const fire = (e: Event): void => {
    // Overlay buttons stopPropagation in shadow root, so they never reach here.
    e.stopPropagation?.();
    if (hit) return;
    hit = true;
    onPreempt();
  };
  const scope: HTMLElement | Document | null =
    target ?? (typeof globalThis.document !== "undefined" ? globalThis.document : null);
  for (const name of events) {
    scope?.addEventListener?.(name, fire as EventListener, { capture: true });
  }
  return {
    disarm(): void {
      for (const name of events) {
        scope?.removeEventListener?.(name, fire as EventListener, { capture: true });
      }
    },
    aborted: () => hit,
  };
}
