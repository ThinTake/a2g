import React, { useEffect, useRef, useState } from "react";
import { TauriBridge } from "@agentbus/core";

export function App(): React.JSX.Element {
  const [headline, setHeadline] = useState("AgentBus on Tauri v2");
  const sessionUri = "a2g://tauri.demo/main";
  const [notes, setNotes] = useState<string[]>([
    "Native Rust backend connected over named pipe (attested_local)",
    "Webview DOM tools mounted via bidirectional IPC bridge",
    "Window snapping routed directly through Tauri WebviewWindow APIs",
  ]);

  const headlineRef = useRef<HTMLHeadingElement>(null);
  const headlineValRef = useRef(headline);
  headlineValRef.current = headline;

  useEffect(() => {
    const bridge = new TauriBridge();
    void bridge.init().then(() => {
      // Register DOM Tool: editor.set_headline
      bridge.registerTool(
        "editor.set_headline",
        async (args: unknown) => {
          const newText = (args as { text?: string } | null)?.text ?? "Headline Updated by Agent";
          const prev = headlineValRef.current;
          setHeadline(newText);
          return {
            data: { previous: prev, current: newText },
            undo: () => {
              setHeadline(prev);
            },
          };
        },
        {
          description: "Updates the main workspace headline with visual highlight",
          tier: "mutate",
          visualMode: "telegraph",
          defaultCursorHint: "pointer",
          target: headlineRef.current,
        },
      );

      // Register Destructive DOM Tool: editor.reset_workspace
      bridge.registerTool(
        "editor.reset_workspace",
        async () => {
          setHeadline("Reset Workspace");
          setNotes([]);
          return { data: { reset: true } };
        },
        {
          description: "Resets headline and clears all workspace notes",
          tier: "destructive",
          visualMode: "confirm",
        },
      );
    });

    return () => {
      bridge.destroy();
    };
  }, []);

  return (
    <div style={{ padding: 32, maxWidth: 720, margin: "0 auto", lineHeight: 1.6 }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
        <span
          style={{
            fontSize: 12,
            background: "#1e293b",
            color: "#38bdf8",
            padding: "4px 8px",
            borderRadius: 6,
            fontFamily: "monospace",
          }}
        >
          {sessionUri}
        </span>
        <span
          style={{
            fontSize: 12,
            background: "#14532d",
            color: "#4ade80",
            padding: "4px 8px",
            borderRadius: 6,
            fontWeight: "bold",
          }}
        >
          ● attested_local
        </span>
      </div>

      <h1
        ref={headlineRef}
        style={{
          marginTop: 24,
          fontSize: 28,
          fontWeight: 700,
          color: "#f1f5f9",
          padding: 8,
          borderRadius: 8,
          transition: "all 0.3s ease",
        }}
      >
        {headline}
      </h1>

      <p style={{ color: "#94a3b8", fontSize: 14 }}>
        This desktop reference app showcases mixed native Rust commands (system info, file hash) and
        web frontend visual highlights (DOM ring, reason pills, and one-click undo) under a unified
        AgentBus session.
      </p>

      <div style={{ marginTop: 24, background: "#1e293b", borderRadius: 8, padding: 16 }}>
        <h3 style={{ margin: "0 0 12px 0", fontSize: 16, color: "#38bdf8" }}>Workspace Notes</h3>
        <ul style={{ margin: 0, paddingLeft: 20, color: "#cbd5e1" }}>
          {notes.map((note, i) => (
            <li key={i} style={{ marginBottom: 6 }}>
              {note}
            </li>
          ))}
        </ul>
      </div>

      <div style={{ marginTop: 24, display: "flex", gap: 12 }}>
        <button
          onClick={() => setHeadline("Manual Edit: Human Took Over")}
          style={{
            background: "#2563eb",
            color: "white",
            border: "none",
            padding: "8px 16px",
            borderRadius: 6,
            cursor: "pointer",
            fontWeight: 500,
          }}
        >
          Human Edit (Triggers Preemption)
        </button>
        <button
          onClick={() => setNotes((n) => [...n, `New note added at ${new Date().toLocaleTimeString()}`])}
          style={{
            background: "#334155",
            color: "white",
            border: "none",
            padding: "8px 16px",
            borderRadius: 6,
            cursor: "pointer",
            fontWeight: 500,
          }}
        >
          Add Note
        </button>
      </div>
    </div>
  );
}
