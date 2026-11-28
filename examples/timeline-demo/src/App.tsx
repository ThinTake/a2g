import React, { useRef, useState } from "react";
import { AgentBusProvider, useA2GTool, useA2GState, useA2GEvent, useAgentBusStatus } from "@agentbus/react";

interface Clip {
  id: string;
  startMs: number;
  endMs: number;
}

interface TimelineState {
  timestampMs: number;
  clips: Clip[];
}

function resolveToken(): string {
  const env = (import.meta as unknown as { env: Record<string, string | undefined> }).env;
  if (env["VITE_A2G_TOKEN"]) return (env["VITE_A2G_TOKEN"] as string).trim();
  try {
    return (localStorage.getItem("a2g.token") ?? "").trim();
  } catch {
    return "";
  }
}

function resolveUrl(): string {
  const env = (import.meta as unknown as { env: Record<string, string | undefined> }).env;
  return env["VITE_A2G_URL"] ?? "ws://127.0.0.1:4120/v1/a2g";
}

export function App(): React.JSX.Element {
  const [token, setToken] = useState(resolveToken);
  const [ready, setReady] = useState(token.length > 0);
  if (!ready) {
    return (
      <div style={{ fontFamily: "system-ui", padding: 24, maxWidth: 560 }}>
        <h1>AgentBus Timeline Demo</h1>
        <p style={{ background: "#fff3cd", padding: 12, borderRadius: 8 }}>
          Dev-only token required. Start <code>abusd</code>, copy <code>session.token</code>, paste below. Never commit
          a real token.
        </p>
        <input
          value={token}
          onChange={(e) => setToken(e.target.value)}
          placeholder="paste session.token hex"
          style={{ width: "100%", padding: 8 }}
        />
        <button
          onClick={() => {
            const clean = token.trim();
            try {
              localStorage.setItem("a2g.token", clean);
            } catch {
              /* ignore */
            }
            setToken(clean);
            setReady(clean.length > 0);
          }}
          style={{ marginTop: 12, padding: "8px 16px" }}
        >
          Connect
        </button>
      </div>
    );
  }
  return (
    <AgentBusProvider
      url={resolveUrl()}
      token={token}
      appId="studio.j2v.editor"
      appName="J2V Video Studio"
      instanceId="win-1"
    >
      <TimelineWorkspace />
    </AgentBusProvider>
  );
}

function TimelineWorkspace(): React.JSX.Element {
  const timelineRef = useRef<HTMLDivElement>(null);
  const status = useAgentBusStatus();
  const [state, setState] = useA2GState<TimelineState>(
    "timeline.state",
    {
      timestampMs: 0,
      clips: [{ id: "c1", startMs: 0, endMs: 4000 }],
    },
    { debounceMs: 100, description: "Playhead position and clip list", targetRef: timelineRef },
  );

  // timeline.seek: mutate + telegraph + undoable.
  // Handler returns { data, undo } per §14 (no stale closures: previous read from ref).
  const prevRef = useRef(state.timestampMs);
  prevRef.current = state.timestampMs;
  useA2GTool<{ timestampMs: number }, unknown>(
    "timeline.seek",
    (async (args) => {
      const previous = prevRef.current;
      setState((s) => ({ ...s, timestampMs: args.timestampMs }));
      return {
        data: { currentPlayheadMs: args.timestampMs },
        undo: async () => {
          setState((s) => ({ ...s, timestampMs: previous }));
        },
      };
    }) as (args: { timestampMs: number }, ctx: { signal: AbortSignal }) => Promise<unknown>,
    {
      tier: "mutate",
      visualMode: "telegraph",
      defaultCursorHint: "pointer",
      targetRef: timelineRef,
      locateTarget: (args) =>
        timelineRef.current?.querySelector<HTMLElement>(`[data-time-ms="${args.timestampMs}"]`) ??
        timelineRef.current,
      undoable: true,
      inputSchema: { type: "object", required: ["timestampMs"], properties: { timestampMs: { type: "number", minimum: 0 } } },
    },
  );

  // timeline.delete_clip: destructive -> broker/SDK forces confirm.
  useA2GTool<{ clipId: string }, { removed: string }>(
    "timeline.delete_clip",
    async (args) => {
      setState((s) => ({ ...s, clips: s.clips.filter((c) => c.id !== args.clipId) }));
      return { removed: args.clipId };
    },
    {
      tier: "destructive",
      visualMode: "telegraph",
      targetRef: timelineRef,
      inputSchema: { type: "object", required: ["clipId"], properties: { clipId: { type: "string" } } },
    },
  );

  const emitRenderFinished = useA2GEvent<{ outputFile: string; durationMs: number }>("render.completed");

  return (
    <div style={{ fontFamily: "system-ui", padding: 24, maxWidth: 720 }}>
      <h1>J2V Timeline (AgentBus demo)</h1>
      <div data-testid="conn-badge">status: {status}</div>
      <div ref={timelineRef} data-testid="timeline" style={{ border: "1px solid #ccc", borderRadius: 8, padding: 16, marginTop: 12 }}>
        <label>
          Playhead: {state.timestampMs}ms
          <input
            data-testid="playhead"
            type="range"
            min={0}
            max={10000}
            value={state.timestampMs}
            onChange={(e) => setState((s) => ({ ...s, timestampMs: Number(e.target.value) }))}
            style={{ width: "100%" }}
          />
        </label>
        <ul>
          {state.clips.map((c) => (
            <li key={c.id} data-testid={`clip-${c.id}`}>
              {c.id} [{c.startMs}-{c.endMs}ms]
            </li>
          ))}
        </ul>
      </div>
      <button
        data-testid="render-btn"
        style={{ marginTop: 12, padding: "8px 16px" }}
        onClick={() => emitRenderFinished({ outputFile: "promo.mp4", durationMs: 1200 })}
      >
        Simulate render done
      </button>
      <p style={{ color: "#666", marginTop: 12 }}>
        Drive me: <code>abus apps ls</code> → <code>abus call a2g://studio.j2v.editor/@focused/tools/timeline.seek</code>
      </p>
    </div>
  );
}
