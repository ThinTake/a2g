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
  // §8.3: pointerdown, keydown, wheel (or native drag gestures, which begin
  // as pointerdown) anywhere in the target window preempts telegraphing.
  const events = opts?.events ?? ["pointerdown", "keydown", "wheel"];
  const fire = (e: Event): void => {
    // Overlay buttons stopPropagation in shadow root, so they never reach here.
    e.stopPropagation?.();
    if (hit) return;
    hit = true;
    onPreempt();
  };
  // Scope is the whole document (target window), not just the bound element:
  // clicks/typing elsewhere in the window still mean the human took over.
  const scope: HTMLElement | Document | null =
    typeof globalThis.document !== "undefined" ? globalThis.document : target;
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
