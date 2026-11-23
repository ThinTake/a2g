# Agent-to-GUI Protocol (A2G) & AgentBus (`abusd`) Technical Specification

- **Specification Version:** `0.3.0-draft`
- **Protocol Acronym:** A2G (Agent-to-GUI Protocol)
- **Reference Broker Runtime:** AgentBus (`abusd` daemon / `abus` CLI)
- **Wire Encoding:** JSON-RPC 2.0 (UTF-8 NDJSON over IPC / WebSocket Text Frames)
- **State Diff Format:** IETF RFC 6902 (JSON Patch)
- **Northbound Interop:** Model Context Protocol (MCP) & AG-UI Compatible
- **Status:** Draft Standard Specification

## Changelog

### `0.2.0` → `0.3.0`

- **Screen-Space Coordinate Reporting (`a2g.ui.locate`):** Added a generalized RPC allowing `abusd` and controllers to resolve global screen-space `LogicalRect` coordinates (in DIPs) for any mounted tool, state slice, or dynamic sub-element, with mandatory scroll-before-report, `null` fallback, and a strict `500ms` timeout.
- **2-Phase Tool Execution Handshake (Locate → Animate → Execute):** Updated `a2g.tool.invoke` to optionally surface the window, locate the target widget, animate a human-like synthetic cursor (Cubic Bézier path + Fitts's Law timing), and trigger the tool handler at the moment of click.
- **Standalone Synthetic Cursor Gestures (`a2g.cursor.gesture`):** Added decoupled cursor choreography (`hover`, `click`, `circle`, `underline`, `drag`) with optional fading ink/highlighter trails (`inkTrail`) for step-by-step walkthroughs and tutorials.
- **Hybrid Screen Recording & Timeline Sidecar (`a2g.recording.*`):** Added continuous raw screen capture paired with a synchronized `recording.timeline.json` sidecar for automatic LLM dead-air trimming, undo/error segment pruning, and 60fps post-composited cursor + auto-zoom rendering.
- **MCP Bridge, SDK & CLI Extensions:** Added `agentbus_cursor_gesture` and `agentbus_recording` to Tier 1 MCP meta-tools, added `locateTarget` / `defaultCursorHint` hooks to `@agentbus/react`, added `-32011 RecordingFailed`, and added `abus cursor` and `abus record` CLI commands.

### `0.1.0` → `0.2.0`

- **Concurrency & Optimistic Locking:** Added per-instance tool serialization, optional `expectedStateRevisions` guards (`-32009 StateRevisionConflict`), and human-takeover preemption (`-32010 HumanPreempted`) during visual telegraphing.
- **Long-Running Tools & Cancellation:** Added `a2g.tool.progress`, `a2g.tool.cancel`, and the async `accepted` job contract.
- **Strict Undo Semantics:** Clarified LIFO undo stack enforcement per instance and updated the React SDK example to eliminate stale closures.
- **State Resync Contract:** Formally specified the `a2g.state.snapshot` RPC for recovering from `baseRevision` mismatches.
- **WebSocket Security & Trust Tiers:** Added mandatory `Origin` header validation for loopback WebSockets and distinguished `attested_local` (IPC) vs. `unattested_ws` (WebSocket) trust tiers.
- **Platform Fixes:** Corrected the Windows Named Pipe path (`\\.\pipe\agentbus-<SID>-v1`), fixed NDJSON newline formatting, and replaced the Windows Task Manager hotkey collision (`Ctrl+Shift+Escape`) with `Ctrl+Alt+Shift+Escape`.

## Table of Contents

1.  [Executive Summary & Design Philosophy](#1-executive-summary--design-philosophy)
2.  [System Architecture & Canonical Addressing (`a2g://`)](#2-system-architecture--canonical-addressing-a2g)
3.  [Transport, Discovery & Framing Layer](#3-transport-discovery--framing-layer)
4.  [Core Data Schemas (TypeScript / JSON Schema)](#4-core-data-schemas-typescript--json-schema)
5.  [Wire Protocol Lifecycle & JSON-RPC 2.0 Methods](#5-wire-protocol-lifecycle--json-rpc-20-methods)
6.  [State Synchronization (RFC 6902 JSON Patch)](#6-state-synchronization-rfc-6902-json-patch)
7.  [Bidirectional Event Pub/Sub & Debouncing](#7-bidirectional-event-pubsub--debouncing)
8.  [Visual Feedback, Concurrency & Human-in-the-Loop (HITL) Contract](#8-visual-feedback-concurrency--human-in-the-loop-hitl-contract)
9.  [Northbound MCP Bridge & Progressive Discovery](#9-northbound-mcp-bridge--progressive-discovery)
10. [Window Management & Workspace Orchestration](#10-window-management--workspace-orchestration)
11. [Synthetic Cursor, Gestures & Hybrid Screen Recording](#11-synthetic-cursor-gestures--hybrid-screen-recording)
12. [Security, Process Attestation & Permission Model](#12-security-process-attestation--permission-model)
13. [Standard Error Codes & Recovery Contracts](#13-standard-error-codes--recovery-contracts)
14. [Reference Client SDK Specification (`@agentbus/react`)](#14-reference-client-sdk-specification-agentbusreact)
15. [AgentBus CLI (`abus`) Reference](#15-agentbus-cli-abus-reference)

## 1. Executive Summary & Design Philosophy

The **Agent-to-GUI Protocol (A2G)** and its reference local broker **AgentBus (`abusd`)** define an open, cross-platform inter-process communication (IPC) standard enabling AI agents and external programs to inspect, observe, control, and record live desktop GUI applications with synchronized visual feedback for human observers.

### 1.1 The Architectural Gap

Historically, desktop automation for AI agents has been forced into a false dichotomy:

1. **Brittle Screen Scraping / Computer Use:** Agents capture screenshots and synthesize raw `(x, y)` mouse clicks or keystrokes, or scrape OS Accessibility trees designed for screen readers. This is slow, token-expensive, fragile under layout changes, and blind to internal application state.
2. **Headless Backend APIs / Standard MCP Sidecars:** Agents mutate files or databases behind the scenes without updating the running GUI application, leaving the human user looking at stale state or out-of-sync windows.

### 1.2 Core Design Pillars of A2G & AgentBus

1. **Live View-Scoped Capabilities:** GUI applications dynamically mount and unmount structured tools, observable states, and event triggers as the user navigates across screens, tabs, and modals.
2. **Synchronized Visual Telegraphing & Human Priority:** Every agent tool invocation is paired with visual cues inside the host GUI (smooth scrolling into view, component highlight rings, floating reason pills, and one-click undo affordances), and human input always preempts in-flight visual telegraphing.
3. **Reactive Event Pub/Sub:** Agents do not poll screenshots; they subscribe to high-level semantic events across multiple desktop apps via the central `abusd` broker.
4. **First-Class Window & Workspace Orchestration:** `abusd` coordinates window surfacing, semantic screen snapping, and multi-app tiling layouts so visual feedback is never hidden behind minimized or occluded windows.
5. **Tutorial-Grade Cursor Choreography & Hybrid Recording:** `abusd` resolves screen-space widget geometry to drive human-like synthetic cursors, presentational gestures, and sidecar-backed screen recordings that automatically strip LLM thinking dead air and undone actions.
6. **Native MCP & AG-UI Interoperability:** Southbound state synchronization uses RFC 6902 JSON Patch (`STATE_DELTA`) aligned with AG-UI, while the Northbound broker exposes a compliant Model Context Protocol (MCP) server for immediate compatibility with existing AI agent runtimes.

## 2. System Architecture & Canonical Addressing (`a2g://`)

AgentBus decouples **Host GUI Applications** (Southbound) from **AI Agents and Controllers** (Northbound) through a single user-space broker daemon (`abusd`).

```
+-----------------------------------------------------------------------------------+
|                        NORTHBOUND CONTROLLERS & AI AGENTS                         |
|   [ Claude / Cursor / OpenCode (via MCP) ]   [ Custom Agent ]   [ `abus` CLI ]    |
+-------------------------------------+------------------+-----------------+--------+
                                      |                  |                 |
                             MCP (stdio / HTTP)     A2G JSON-RPC      Admin RPC
                                      |                  |                 |
+-------------------------------------v------------------v-----------------v--------+
|                          CENTRAL DEVICE BROKER (`abusd`)                          |
|  +--------------------+  +-----------------------+  +--------------------------+  |
|  | App & Instance     |  | Stateful Event Bus    |  | Window & Workspace       |  |
|  | Registry (@focused)|  | (Glob Match/Debounce) |  | Tiling Engine + Snapshots|  |
|  +--------------------+  +-----------------------+  +--------------------------+  |
|  +----------------------------------------+  +---------------------------------+  |
|  | Synthetic Cursor & Recording Engine    |  | Security Gatekeeper (Trust      |  |
|  | (Locate -> Animate, Timeline Sidecar)  |  | Tiers, Attestation, Concurrency)|  |
|  +----------------------------------------+  +---------------------------------+  |
+-------------------+------------------------------+------------------------------+-+
                    |                              |                              |
         Unix Socket / Named Pipe       Loopback WebSocket             OS Window / Capture
            (attested_local)              (unattested_ws)                         |
+-------------------v--------------+ +-------------v----------------+ +-----------v-+
| GUI App A (e.g., Video Editor)   | | GUI App B (e.g., Code IDE)   | | Native /    |
|  - Embedded A2G SDK              | |  - Embedded A2G SDK          | | Wayland /   |
|  - Visual Synchronizer Overlay   | |  - Visual Synchronizer       | | Win32 /     |
|  - Reactive UI Store + LIFO Undo | |  - Reactive UI Store         | | macOS AX    |
+----------------------------------+ +------------------------------+ +-------------+

```

### 2.1 Component Responsibilities

| Component                     | Role                                                                        | Direction        | Transport                          | Primary Interface          |
| ----------------------------- | --------------------------------------------------------------------------- | ---------------- | ---------------------------------- | -------------------------- |
| **Host App + A2G SDK**        | Exposes live UI tools, state slices, events, and screen-space geometry      | Southbound       | Unix Socket, Named Pipe, WebSocket | A2G JSON-RPC 2.0           |
| **Visual Synchronizer**       | Renders highlights, status pills, preemption, and HITL approvals            | In-Process (GUI) | Native UI / DOM hooks              | SDK Lifecycle Hooks        |
| **AgentBus Daemon (`abusd`)** | Multiplexes apps, serializes calls, drives cursor/recording, caches state   | Central Broker   | Local IPC + Loopback WS            | A2G Router + Policy Engine |
| **MCP Bridge Adapter**        | Translates A2G primitives for LLM agents                                    | Northbound       | `stdio`, Streamable HTTP           | Model Context Protocol     |
| **AgentBus CLI (`abus`)**     | Developer inspection, cursor/recording control, event tailing, manual calls | Northbound       | Unix Socket, Named Pipe            | A2G Admin RPC              |

### 2.2 Canonical URI Addressing (`a2g://`)

Because a user may run multiple instances or windows of the same application simultaneously, every addressable resource in AgentBus uses a canonical URI scheme:

```
a2g://<app_id>/<instance_id>/<namespace>/<identifier>

```

- **`app_id`**: Reverse-DNS identifier or canonical slug of the application (e.g., `studio.j2v.editor`, `com.microsoft.vscode`, `org.blender.gui`).
- **`instance_id`**: Unique runtime window or process handle assigned during session registration (e.g., `win-01`, `pid-48210`).

  - **Reserved Alias `@focused`**: Resolves dynamically to whichever window of `<app_id>` currently holds or most recently held OS input focus.
  - **Wildcard `*`**: Valid in event subscription patterns to match all instances of an application.

- **`namespace`**: Strictly one of `tools`, `states`, `events`, or `window`.
- **`identifier`**: Dot-separated hierarchical path identifying the specific primitive (e.g., `timeline.clip.split`, `selection.active`, `render.completed`).

## 3. Transport, Discovery & Framing Layer

`abusd` listens simultaneously on two local transport channels so both native binaries (Rust, C++, Swift, Python) and sandboxed browser/webview renderers (Electron, Tauri, CEF) can connect without elevated privileges.

### 3.1 Local IPC Socket Endpoints (Primary — `attested_local`)

- **Linux:** `$XDG_RUNTIME_DIR/agentbus/abusd.sock` (fallback: `/tmp/agentbus-<uid>/abusd.sock`, directory permissions `0700`, socket permissions `0600`).
- **macOS:** `~/Library/Application Support/agentbus/abusd.sock` (`0600` permissions).
- **Windows:** Named Pipe at `\\.\pipe\agentbus-<SID>-v1` restricted via Windows ACL to the current user SID.

### 3.2 Loopback WebSocket Endpoint (Webview / Renderer Fallback — `unattested_ws`)

- **Endpoint:** `ws://127.0.0.1:4120/v1/a2g` (configurable via `AGENTBUS_WS_PORT`).
- **Authentication:** Requires a 256-bit per-session random bearer token generated by `abusd` on startup and written to `~/.config/agentbus/session.token` (`0600`). Clients pass the token via the `Authorization: Bearer <token>` header or the `Sec-WebSocket-Protocol: a2g.v1, token.<token>` subprotocol header.
- **Mandatory `Origin` Validation:** To prevent Cross-Site WebSocket Hijacking (CSWSH) from arbitrary web pages open in a user's browser, `abusd` MUST inspect the HTTP `Origin` header during the WebSocket upgrade handshake. Connections carrying an `Origin` header not explicitly present in `abusd`'s allowlist (e.g., `tauri://localhost`, `app://-`, or configured `http://localhost:<port>` dev origins) MUST be rejected with HTTP `403 Forbidden`.

### 3.3 Wire Framing

1. **Unix Domain Sockets & Named Pipes:** Messages MUST be framed as **Newline-Delimited JSON (NDJSON)**. Each JSON-RPC 2.0 packet is serialized as compact UTF-8 JSON without embedded unescaped newlines and terminated by a single line-feed byte `\n` (`0x0A`).
2. **WebSockets:** Each JSON-RPC 2.0 object MUST be transmitted as a single discrete WebSocket UTF-8 Text Frame (`opcode 0x1`).

### 3.4 Heartbeat & Liveness Detection

- `abusd` emits a transport-level ping or `a2g.session.ping` every `10,000ms`.
- If an application instance fails to respond within `5,000ms` or its socket EOFs, `abusd` immediately marks the instance disconnected, purges its tools from active discovery, cancels any pending calls with `-32005 InstanceDisconnected`, and broadcasts `a2g://<app_id>/<instance_id>/events/session.disconnected` to subscribed controllers.

## 4. Core Data Schemas (TypeScript / JSON Schema)

All A2G payloads validate against JSON Schema Draft 2020-12. The canonical TypeScript definitions below govern all wire objects:

```
export type ProtocolVersion = "0.3.0";

export type TrustTier =
  | "attested_local" // Connected via local IPC with OS kernel peer attestation
  | "unattested_ws"; // Connected via loopback WebSocket with token + Origin validation

export type CapabilityTier =
  | "read"        // Non-mutating inspection; executes without visual interruption
  | "mutate"      // Modifies application state; defaults to visual telegraphing
  | "destructive";// Irreversible or external effect; broker enforces human confirmation

export type VisualMode =
  | "telegraph"     // Scroll into view + 250ms highlight ring + reason pill + Undo toast
  | "fast"          // Immediate execution + non-intrusive corner indicator
  | "confirm"       // Pause execution and render inline Approve/Reject overlay on target widget
  | "step_by_step"; // Pause before execution and require human "Next Step" trigger

export type SurfacePolicy =
  | "ensure_visible"  // Unminimize and raise window above occluding windows without stealing typing focus
  | "focus_and_raise" // Unminimize, raise to top of Z-order, and grant OS keyboard focus
  | "background";     // Do not alter window visibility or Z-order

export type ExecutionMode =
  | "sync"          // Completes within a single JSON-RPC request/response (default)
  | "async_job";    // Returns immediately with status: "accepted" + jobId; reports via events/progress

export type CursorHint =
  | "default"
  | "pointer"
  | "text"
  | "grab"
  | "crosshair";

export type CursorGestureType =
  | "none"
  | "hover"      // Smoothly travel to center of targetRect and rest
  | "click"      // Travel to targetRect + scale-down bounce + click ripple
  | "circle"     // Trace elliptical loop(s) around targetRect (+ optional fading ink trail)
  | "underline"  // Sweep horizontally beneath targetRect (+ optional fading ink trail)
  | "drag";      // Travel to fromRect, press, arc to toRect, release

export interface AppInstanceManifest {
  protocolVersion: ProtocolVersion;
  appId: string;               // e.g., "studio.j2v.editor"
  appName: string;             // e.g., "J2V Video Studio"
  appVersion?: string;         // e.g., "1.4.2"
  instanceId: string;          // e.g., "win-1"
  pid: number;                 // OS Process ID
  windowTitle: string;         // Current OS window title
  focused: boolean;            // True if window currently holds OS input focus
  windowGeometry?: WindowGeometryState;
  capabilities: {
    tools: GuiToolSchema[];
    states: StateMountSchema[];
    events: EventTopicSchema[];
  };
}

export interface GuiToolSchema {
  name: string;                          // e.g., "timeline.split_clip"
  description: string;                   // Clear semantic guidance for LLM tool selection
  tier: CapabilityTier;
  defaultVisualMode: VisualMode;
  defaultCursorHint?: CursorHint;        // Optional icon hint for synthetic cursor
  executionMode?: ExecutionMode;         // Defaults to "sync"
  undoable: boolean;                     // True if handler integrates with undo stack
  targetElementHint?: string;            // Human-readable UI region, e.g., "Timeline Track 1"
  inputSchema: Record<string, unknown>;  // JSON Schema Draft 2020-12 object
  outputSchema?: Record<string, unknown>;
}

export interface StateMountSchema {
  name: string;                          // e.g., "timeline.selection"
  uri: string;                           // e.g., "a2g://studio.j2v.editor/win-1/states/timeline.selection"
  description: string;
  schema: Record<string, unknown>;       // JSON Schema describing the state slice
  revision: number;                      // Monotonically increasing integer starting at 1
  initialSnapshot: unknown;              // Initial JSON value at mount time
}

export interface EventTopicSchema {
  topic: string;                         // e.g., "render.job.completed"
  description: string;
  payloadSchema: Record<string, unknown>;
  defaultDebounceMs?: number;            // Recommended broker debounce window in ms
}

export interface Rfc6902PatchOperation {
  op: "add" | "remove" | "replace" | "move" | "copy" | "test";
  path: string;                          // RFC 6901 JSON Pointer, e.g., "/selectedClipId"
  from?: string;
  value?: unknown;
}

```

## 5. Wire Protocol Lifecycle & JSON-RPC 2.0 Methods

All messages over the wire MUST adhere to the JSON-RPC 2.0 specification (`"jsonrpc": "2.0"`).

### 5.1 Application Registration (`a2g.session.register`)

Invoked by the Host App SDK immediately upon connecting to `abusd`.

**Request (App → Broker):**

```
{
  "jsonrpc": "2.0",
  "id": "reg-01",
  "method": "a2g.session.register",
  "params": {
    "manifest": {
      "protocolVersion": "0.3.0",
      "appId": "studio.j2v.editor",
      "appName": "J2V Video Editor",
      "appVersion": "0.9.0",
      "instanceId": "win-1",
      "pid": 34912,
      "windowTitle": "Launch_Promo.j2v — J2V Editor",
      "focused": true,
      "capabilities": {
        "tools": [],
        "states": [],
        "events": []
      }
    }
  }
}

```

**Response (Broker → App):**

```
{
  "jsonrpc": "2.0",
  "id": "reg-01",
  "result": {
    "registered": true,
    "canonicalInstanceUri": "a2g://studio.j2v.editor/win-1",
    "trustTier": "attested_local",
    "verifiedPid": 34912,
    "brokerVersion": "0.3.0"
  }
}

```

### 5.2 Dynamic View Capability Patching (`a2g.capabilities.patch`)

GUI applications are stateful and hierarchical. When a user opens a modal, switches tabs, or mounts a component tree, the SDK sends a capability diff notification so agents only see tools that are currently valid and mounted in the active UI view.

**Notification (App → Broker):**

```
{
  "jsonrpc": "2.0",
  "method": "a2g.capabilities.patch",
  "params": {
    "instanceUri": "a2g://studio.j2v.editor/win-1",
    "toolsAdded": [
      {
        "name": "timeline.add_keyframe",
        "description": "Inserts an animation keyframe at the specified timestamp on the active layer.",
        "tier": "mutate",
        "defaultVisualMode": "telegraph",
        "defaultCursorHint": "pointer",
        "executionMode": "sync",
        "undoable": true,
        "targetElementHint": "Keyframe Dope Sheet",
        "inputSchema": {
          "type": "object",
          "required": ["layerId", "timeMs", "easing"],
          "properties": {
            "layerId": { "type": "string" },
            "timeMs": { "type": "number", "minimum": 0 },
            "easing": { "type": "string", "enum": ["linear", "easeIn", "easeOut", "spring"] }
          }
        }
      }
    ],
    "toolsRemoved": ["project_lobby.open_recent"],
    "statesAdded": [],
    "statesRemoved": [],
    "eventsAdded": [],
    "eventsRemoved": []
  }
}

```

### 5.3 Tool Execution (`a2g.tool.invoke`)

Sent by an Agent/Controller to `abusd`, which validates policy, checks optional optimistic concurrency guards (`expectedStateRevisions`), enforces per-instance serialization for mutating tools, ensures the target window satisfies `surfacePolicy`, optionally executes the 2-phase synthetic cursor choreography (Section 11.1), and routes the call to the target application instance.

**Request (Controller → Broker → App):**

```
{
  "jsonrpc": "2.0",
  "id": "call-902",
  "method": "a2g.tool.invoke",
  "params": {
    "target": "a2g://studio.j2v.editor/@focused/tools/timeline.add_keyframe",
    "arguments": {
      "layerId": "layer-title-card",
      "timeMs": 2400,
      "easing": "spring"
    },
    "expectedStateRevisions": {
      "timeline.selection": 14
    },
    "executionContext": {
      "agentId": "opencode-agent",
      "visualMode": "telegraph",
      "cursorGesture": "click",
      "surfacePolicy": "ensure_visible",
      "reason": "Inserting spring bounce keyframe at 2.40s on title card"
    }
  }
}

```

If any state named in `expectedStateRevisions` has a newer cached revision in `abusd`, the broker immediately rejects the call with `-32009 StateRevisionConflict` without disturbing the GUI.

**Synchronous Response (`executionMode: "sync"`):**

```
{
  "jsonrpc": "2.0",
  "id": "call-902",
  "result": {
    "status": "completed",
    "resolvedInstance": "a2g://studio.j2v.editor/win-1",
    "actionId": "act-77c1",
    "undoAvailable": true,
    "durationMs": 315,
    "data": {
      "keyframeId": "kf-882",
      "appliedAtMs": 2400
    },
    "stateDelta": [
      {
        "op": "add",
        "path": "/layers/0/keyframes/-",
        "value": { "id": "kf-882", "timeMs": 2400, "easing": "spring" }
      }
    ]
  }
}

```

**Asynchronous Job Response (`executionMode: "async_job"`):**
For long-running operations (e.g., video rendering, project indexing, large exports), the tool handler returns immediately with `status: "accepted"` and a `jobId`. Progress is streamed via `a2g.tool.progress`, and terminal completion is delivered via `a2g.events.emit`.

```
{
  "jsonrpc": "2.0",
  "id": "call-903",
  "result": {
    "status": "accepted",
    "resolvedInstance": "a2g://studio.j2v.editor/win-1",
    "actionId": "act-77c2",
    "jobId": "job-render-99",
    "completionTopic": "a2g://studio.j2v.editor/win-1/events/render.completed"
  }
}

```

### 5.4 Action Undo & Rollback (`a2g.tool.undo`)

Triggered either by the human user clicking the inline **"Undo"** button in the GUI overlay or programmatically by the agent via `actionId`.

**LIFO Undo Stack Contract:**
To prevent out-of-order closures from silently clobbering subsequent edits, `abusd` enforces a **strict per-instance LIFO undo stack** by default:

- Only the most recent mutating `actionId` on a given app instance is eligible for `a2g.tool.undo`.
- If a newer mutating tool call executes—or if the host app emits a state delta caused by direct human editing—previous `actionId` entries are marked superseded. Calling `a2g.tool.undo` on a superseded `actionId` MUST return `-32004 UndoUnavailable`.
- Applications backed by a native transactional command history (e.g., CRDTs or multi-track undo stacks) may opt into app-managed undo resolution, in which case the host app is responsible for validating whether `actionId` can still be safely reverted.

**Request (Controller → Broker → App):**

```
{
  "jsonrpc": "2.0",
  "id": "undo-04",
  "method": "a2g.tool.undo",
  "params": {
    "targetInstance": "a2g://studio.j2v.editor/win-1",
    "actionId": "act-77c1"
  }
}

```

**Response:**

```
{
  "jsonrpc": "2.0",
  "id": "undo-04",
  "result": {
    "reverted": true,
    "actionId": "act-77c1",
    "stateDelta": [
      { "op": "remove", "path": "/layers/0/keyframes/3" }
    ]
  }
}

```

### 5.5 In-Flight Progress & Cancellation (`a2g.tool.progress` & `a2g.tool.cancel`)

#### Progress Notification (`a2g.tool.progress`)

Emitted by the Host App during long-running synchronous or `async_job` tool executions so agents and UI overlays can track progress without polling.

**Notification (App → Broker → Controller):**

```
{
  "jsonrpc": "2.0",
  "method": "a2g.tool.progress",
  "params": {
    "requestId": "call-903",
    "jobId": "job-render-99",
    "progress": 0.45,
    "message": "Encoding frame 450 of 1000"
  }
}

```

#### Cancellation (`a2g.tool.cancel`)

Sent by a Controller—or automatically by `abusd` when the human triggers the global Emergency Stop hotkey (`-32007`)—to abort an in-flight tool call or `async_job`. Host SDKs MUST wire this notification to an `AbortSignal` (or platform equivalent) passed into the tool handler so partial work can be cleaned up immediately.

**Notification (Controller / Broker → App):**

```
{
  "jsonrpc": "2.0",
  "method": "a2g.tool.cancel",
  "params": {
    "requestId": "call-903",
    "jobId": "job-render-99",
    "reason": "emergency_stop"
  }
}

```

## 6. State Synchronization (RFC 6902 JSON Patch)

To eliminate screenshot polling and align natively with the **AG-UI (`STATE_SNAPSHOT` / `STATE_DELTA`)** model, A2G maintains an in-memory cache of every registered state slice inside `abusd`.

### 6.1 Reading State (`a2g.state.read`)

Agents can read any mounted state URI instantaneously from the `abusd` cache without blocking the GUI thread:

**Request:**

```
{
  "jsonrpc": "2.0",
  "id": "st-10",
  "method": "a2g.state.read",
  "params": {
    "uri": "a2g://studio.j2v.editor/@focused/states/timeline.selection"
  }
}

```

**Response:**

```
{
  "jsonrpc": "2.0",
  "id": "st-10",
  "result": {
    "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
    "revision": 14,
    "snapshot": {
      "selectedClipId": "clip-intro",
      "playheadMs": 2400,
      "zoomLevel": 1.5
    }
  }
}

```

### 6.2 Incremental State Mutation (`a2g.state.delta`)

Whenever the reactive state inside the GUI app changes (whether due to human interaction or an agent tool call), the SDK computes an **IETF RFC 6902 JSON Patch** array (`add`, `remove`, `replace`, `move`, `copy`, `test`) and emits `a2g.state.delta` to `abusd`.

**Notification (App → Broker):**

```
{
  "jsonrpc": "2.0",
  "method": "a2g.state.delta",
  "params": {
    "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
    "baseRevision": 14,
    "revision": 15,
    "origin": "human",
    "patch": [
      { "op": "replace", "path": "/playheadMs", "value": 4150 },
      { "op": "replace", "path": "/selectedClipId", "value": "clip-outro" }
    ]
  }
}

```

The optional `origin` field (`"human" | "agent" | "system"`) allows `abusd` to invalidate superseded agent undo entries whenever the human manually modifies the same state slice.

### 6.3 Full State Resynchronization (`a2g.state.snapshot`)

If `abusd` receives an `a2g.state.delta` whose `baseRevision` does not match the broker's cached revision (indicating a dropped packet or patch application failure), `abusd` marks the state slice dirty and invokes `a2g.state.snapshot` on the Host App to recover a consistent baseline.

**Request (Broker → App):**

```
{
  "jsonrpc": "2.0",
  "id": "sync-42",
  "method": "a2g.state.snapshot",
  "params": {
    "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
    "reason": "revision_mismatch"
  }
}

```

**Response (App → Broker):**

```
{
  "jsonrpc": "2.0",
  "id": "sync-42",
  "result": {
    "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
    "revision": 15,
    "snapshot": {
      "selectedClipId": "clip-outro",
      "playheadMs": 4150,
      "zoomLevel": 1.5
    }
  }
}

```

## 7. Bidirectional Event Pub/Sub & Debouncing

GUI applications generate high-frequency events. `abusd` acts as a stateful event broker with glob pattern matching, debouncing, and digest batching.

### 7.1 Subscribing to Events (`a2g.events.subscribe`)

Controllers subscribe using URI glob patterns (`*` matches any segment):

```
{
  "jsonrpc": "2.0",
  "id": "sub-01",
  "method": "a2g.events.subscribe",
  "params": {
    "patterns": [
      "a2g://studio.j2v.editor/*/events/render.*",
      "a2g://com.microsoft.vscode/*/events/diagnostics.error",
      "a2g://*/*/events/window.focus_changed"
    ],
    "debounceMs": 300,
    "deliveryMode": "push"
  }
}

```

### 7.2 Emitting Events (`a2g.events.emit`)

Host applications emit domain events when meaningful user actions or background lifecycle transitions occur:

```
{
  "jsonrpc": "2.0",
  "method": "a2g.events.emit",
  "params": {
    "topic": "a2g://studio.j2v.editor/win-1/events/render.failed",
    "timestamp": 1793387880000,
    "payload": {
      "jobId": "job-99",
      "frame": 142,
      "errorCode": "FFMPEG_FILTER_ERR",
      "message": "Invalid overlay coordinates on track 2"
    }
  }
}

```

### 7.3 Broker Event Delivery (`a2g.events.dispatch`)

After applying the subscriber's `debounceMs` window, `abusd` pushes a single event or coalesced batch to the subscribed controller:

```
{
  "jsonrpc": "2.0",
  "method": "a2g.events.dispatch",
  "params": {
    "subscriptionId": "sub-01",
    "events": [
      {
        "topic": "a2g://studio.j2v.editor/win-1/events/render.failed",
        "timestamp": 1793387880000,
        "payload": {
          "jobId": "job-99",
          "frame": 142,
          "errorCode": "FFMPEG_FILTER_ERR",
          "message": "Invalid overlay coordinates on track 2"
        }
      }
    ]
  }
}

```

## 8. Visual Feedback, Concurrency & Human-in-the-Loop (HITL) Contract

To ensure human observers are never surprised by invisible background mutations—and never have to fight an agent for control of the UI—every A2G SDK and `abusd` instance MUST implement the **Visual Synchronizer & Concurrency Contract**.

### 8.1 Visual Execution Modes

| Visual Mode    | Pre-Execution Phase                               | Execution Phase                                              | Post-Execution Phase                   | Default For           |
| -------------- | ------------------------------------------------- | ------------------------------------------------------------ | -------------------------------------- | --------------------- |
| `fast`         | None                                              | Immediate handler execution                                  | Subtle corner activity badge           | `tier: "read"`        |
| `telegraph`    | Smooth scroll into view + 250ms highlight ring    | Reactive UI store mutation + floating `reason` pill          | 4s inline **Undo** button near widget  | `tier: "mutate"`      |
| `confirm`      | Scroll into view + lock target widget             | Render inline **Approve / Reject** popover; await user click | Commit action or abort with `-32002`   | `tier: "destructive"` |
| `step_by_step` | Pause before execution; display parameter preview | Advance only when human clicks **Next Step**                 | Persist step entry in visual audit log | Guided debugging      |

### 8.2 Visual Telegraphing Lifecycle (`visualMode: "telegraph"`)

When an A2G SDK receives `a2g.tool.invoke` with `visualMode: "telegraph"`:

1. **Target Resolution:** Resolve the bound DOM node (`HTMLElement` ref) or native widget handle registered with the tool.
2. **Viewport Alignment:** If the element intersects less than 80% of the visible scroll container, smoothly scroll it into center view (`scrollIntoView({ behavior: "smooth", block: "center" })`) and wait up to `150ms` for scroll settlement. _(If `a2g.ui.locate` already scrolled the element into view during Phase 1, this step completes immediately.)_
3. **Pre-Execution Cue (`250ms`):** Render a high-contrast animated outline border (`2px solid #0075ff` with `4px` offset pulse) around the bounding box of the target widget, accompanied by a floating pill displaying `executionContext.reason`.
4. **Human-Takeover Check:** If the human initiates direct input inside the window during Step 2 or Step 3 (see Section 8.3), abort immediately before mutating state.
5. **In-Thread Reactive Mutation:** Execute the tool `handler(arguments, { signal })` inside the main UI state store so inputs, sliders, canvas nodes, or timelines animate visibly.
6. **Post-Execution Rollback Affordance (`4000ms`):** If `undoable: true`, transition the status pill to a compact `"Agent updated [Target] • [Undo]"` badge. Clicking **Undo** invokes the registered undo closure locally and emits `a2g.tool.undone` to `abusd`.

### 8.3 Concurrency Serialization & Human-Takeover Preemption

1. **Per-Instance Mutating Queue:** `abusd` MUST serialize all `tier: "mutate"` and `tier: "destructive"` calls targeting the same `canonicalInstanceUri` in strict FIFO order. Concurrent `tier: "read"` calls may execute in parallel without blocking the mutating queue.
2. **Human-Takeover Preemption (`-32010 HumanPreempted`):** Human input always has strictly higher priority than agent automation. During the `telegraph` pre-execution phase (scroll settlement + `250ms` highlight window), the SDK listens for local user interaction events (`pointerdown`, `keydown`, `wheel`, or native drag gestures) within the target window. If user input is detected before `handler()` begins:

   - The SDK immediately dismisses the highlight ring and reason pill.
   - The SDK aborts execution without mutating application state.
   - The SDK returns JSON-RPC error `-32010 (HumanPreempted)` so the agent knows the human took control and should re-read state before retrying.

## 9. Northbound MCP Bridge & Progressive Discovery

Running `abusd mcp` starts a standard **Model Context Protocol (MCP)** server over `stdio` or Streamable HTTP (`http://127.0.0.1:4121/mcp`).

### 9.1 Solving Context Bloat: Two-Tier Progressive Discovery

If 10 desktop applications expose 30 tools each, injecting 300 tool schemas into an LLM context window degrades accuracy and wastes tokens. `abusd` solves this via a two-tier discovery surface:

#### Tier 1: Core Meta-Tools (Always Mounted — 8 Tools Total)

1. **`agentbus_list_apps`**: Lists all connected GUI applications, their `instanceUri`, `trustTier`, window titles, focus state, display placement, and counts of mounted tools/states/events.
2. **`agentbus_inspect_app`**: Accepts an `instanceUri` (or `appId`) and returns the full JSON Schemas for all currently mounted tools, readable states, and subscribable events in that view.
3. **`agentbus_call_tool`**: Invokes any A2G tool (`target`, `arguments`, `expectedStateRevisions`, `visualMode`, `cursorGesture`, `surfacePolicy`, `reason`).
4. **`agentbus_undo_action`**: Reverts the latest undoable `actionId` on an app instance.
5. **`agentbus_read_state`**: Reads the live JSON snapshot and `revision` of any `a2g://.../states/*` URI.
6. **`agentbus_arrange_workspace`**: Controls window snapping, resizing, minimizing, PiP, multi-window tiling presets, and workspace snapshot restoration.
7. **`agentbus_cursor_gesture`**: Performs standalone synthetic cursor movements (`hover`, `circle`, `underline`, `click`, `drag`) on any mounted tool, state, or explicit screen-space rectangle.
8. **`agentbus_recording`**: Starts, stops, queries, or inserts chapter markers in a hybrid screen recording session (`start`, `stop`, `status`, `mark_chapter`).

#### Tier 2: Dynamic Focused-App Tool Injection (Optional Flag `--expose-focused-tools`)

When enabled, `abusd` automatically mirrors the tools of the `@focused` application window as native top-level MCP tools (prefixed as `app_<slug>__<tool_name>`) and emits MCP `notifications/tools/list_changed` whenever the user switches windows or navigates views.

## 10. Window Management & Workspace Orchestration

Visual feedback fails if the target application window is minimized, off-screen, or occluded behind other windows. Furthermore, multi-app agent workflows require arranging collaborating applications side-by-side so the human user can observe both simultaneously.

### 10.1 Hybrid Dual-Path Execution Model

Operating systems enforce different security rules for window manipulation (for example, Wayland prohibits external processes from positioning arbitrary windows, whereas an app can resize/minimize itself; conversely, raising a window to the foreground often requires OS broker coordination). `abusd` uses a cooperative dual-path architecture:

| Window Operation                          | Primary Execution Path                                                                | Fallback Execution Path                                                            | Rationale                                                             |
| ----------------------------------------- | ------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| **Resize, Move, Minimize, Maximize, PiP** | **Southbound App SDK** (Electron `BrowserWindow`, Tauri `WebviewWindow`, Qt/GTK)      | **Broker OS Adapter** (Win32 `SetWindowPos`, macOS `AXUIElement`, X11/Wayland IPC) | Works reliably even on strict Wayland compositors via self-request    |
| **Z-Order Raising & Focus Activation**    | **Broker OS Adapter** (`SetForegroundWindow`, `NSRunningApplication`, Compositor IPC) | **Southbound App SDK** (`window.focus()` + user attention request)                 | Prevents OS focus-stealing blocks when transitioning between apps     |
| **Multi-Monitor Work-Area & Tiling Math** | **Central Broker (`abusd`)**                                                          | N/A                                                                                | Only `abusd` knows all open app geometries and OS dock/menubar insets |

### 10.2 Display & Window Geometry Schemas

```
export type WindowLifecycleState =
  | "normal"
  | "minimized"
  | "maximized"
  | "fullscreen"
  | "pip"        // Compact always-on-top picture-in-picture companion mode
  | "hidden";

export type SnapZone =
  | "left-half"
  | "right-half"
  | "top-half"
  | "bottom-half"
  | "top-left"
  | "top-right"
  | "bottom-left"
  | "bottom-right"
  | "center-80"  // Centered 80% workArea modal placement
  | "center-60";

export type WorkspaceLayoutPreset =
  | "split-horizontal" // 2-3 windows side-by-side (left to right)
  | "split-vertical"   // 2-3 windows stacked (top to bottom)
  | "main-and-stack"   // Primary app on left (e.g., 65%), secondary apps stacked on right (35%)
  | "grid-2x2"         // Up to 4 windows in equal quadrants
  | "pip-companion";   // Primary app maximized; secondary app pinned in top/bottom corner PiP

export interface LogicalRect {
  x: number;           // Device-Independent Pixels (DIP); (0,0) = primary display top-left
  y: number;
  width: number;
  height: number;
}

export interface DisplayInfo {
  displayId: string;        // e.g., "display-primary"
  name: string;
  isPrimary: boolean;
  scaleFactor: number;      // e.g., 2.0 on Retina, 1.25 on Windows HiDPI
  bounds: LogicalRect;      // Full physical monitor logical dimensions
  workArea: LogicalRect;    // Usable desktop area excluding OS taskbar, dock, and top menu bar
}

export interface WindowGeometryState {
  instanceUri: string;
  osWindowHandle?: string;  // HWND, CGWindowID, or X11/Wayland surface identifier
  displayId: string;
  state: WindowLifecycleState;
  focused: boolean;
  visible: boolean;         // False if minimized, hidden, or completely off-screen
  alwaysOnTop: boolean;
  bounds: LogicalRect;
  minSize?: { width: number; height: number };
  maxSize?: { width: number; height: number };
  snapZone?: SnapZone | null;
}

```

### 10.3 Single-Window Control RPCs (`a2g.window.*`)

#### 1. Semantic Window Snapping (`a2g.window.snap`)

Preferred for LLM agents. The agent specifies a semantic `SnapZone`, and `abusd` computes the exact pixel coordinates from the target monitor's `workArea` and `gapPx`:

```
{
  "jsonrpc": "2.0",
  "id": "win-101",
  "method": "a2g.window.snap",
  "params": {
    "targetInstance": "a2g://studio.j2v.editor/win-1",
    "zone": "left-half",
    "displayId": "display-primary",
    "gapPx": 8,
    "focus": true,
    "animate": true
  }
}

```

#### 2. Explicit Geometry & Lifecycle Configuration (`a2g.window.configure`)

Used to set exact logical coordinates, minimize/maximize/restore a window, or toggle `alwaysOnTop` / `pip` mode:

```
{
  "jsonrpc": "2.0",
  "id": "win-102",
  "method": "a2g.window.configure",
  "params": {
    "targetInstance": "a2g://studio.j2v.editor/win-1",
    "state": "normal",
    "focused": true,
    "alwaysOnTop": false,
    "bounds": {
      "x": 12,
      "y": 36,
      "width": 1260,
      "height": 1368
    },
    "animate": true
  }
}

```

#### 3. Query Displays & Window Layout (`a2g.window.list_displays`)

Returns all connected monitors, their `scaleFactor`, and `workArea` insets so controllers can inspect multi-monitor topologies.

### 10.4 Multi-App Workspace Tiling Engine (`a2g.workspace.*`)

#### 1. Tile Multiple Application Windows (`a2g.workspace.tile`)

Arranges multiple open applications simultaneously into a synchronized layout and automatically saves the user's prior window positions into a named snapshot:

```
{
  "jsonrpc": "2.0",
  "id": "ws-201",
  "method": "a2g.workspace.tile",
  "params": {
    "layout": "main-and-stack",
    "displayId": "display-primary",
    "ratios": [0.65, 0.35],
    "gapPx": 10,
    "minimizeOthers": false,
    "saveSnapshotAs": "pre-agent-session",
    "slots": [
      {
        "role": "main",
        "targetInstance": "a2g://studio.j2v.editor/win-1",
        "focus": true
      },
      {
        "role": "stack-1",
        "targetInstance": "a2g://com.microsoft.vscode/win-main"
      },
      {
        "role": "stack-2",
        "targetInstance": "a2g://org.wezfurlong.wezterm/win-1"
      }
    ]
  }
}

```

**Tiling Calculation Rules in `abusd`:**
Given monitor `workArea` with origin $(W_x, W_y)$, dimensions $(W_w, W_h)$, and gap $G = \text{gapPx}$:

- **`split-horizontal` (2 windows, ratios** $[r_1, r_2]$**):**

  - Available width $A_w = W_w - 3G$, available height $A_h = W_h - 2G$.
  - Window 1: $x = W_x + G$, $y = W_y + G$, $\text{width} = \text{round}(A_w \cdot r_1)$, $\text{height} = A_h$.
  - Window 2: $x = W_x + 2G + \text{round}(A_w \cdot r_1)$, $y = W_y + G$, $\text{width} = \text{round}(A_w \cdot r_2)$, $\text{height} = A_h$.

- **`main-and-stack` (1 main window +** $N$ **stacked windows on the right, ratios** $[r_{\text{main}}, r_{\text{stack}}]$**):**

  - Main window occupies the left column of width $\text{round}(A_w \cdot r_{\text{main}})$ and full height $A_h$.
  - Each of the $N$ right-hand stack windows receives width $\text{round}(A_w \cdot r_{\text{stack}})$ and height $\lfloor (A_h - (N - 1)G) / N \rfloor$.

- **Minimum Size Clamping:** If a target window reports `minSize` larger than its computed slot, `abusd` clamps the rectangle to `minSize` and shifts adjacent slots or overlaps gracefully rather than failing the RPC.

#### 2. Restore User Workspace Snapshot (`a2g.workspace.restore`)

Restores all windows to their exact coordinates, display placement, and minimized/maximized states captured prior to agent tiling:

```
{
  "jsonrpc": "2.0",
  "id": "ws-202",
  "method": "a2g.workspace.restore",
  "params": {
    "snapshotId": "pre-agent-session"
  }
}

```

### 10.5 Built-In Window Lifecycle Events

Every A2G-compliant SDK automatically emits three standard window events under `a2g://<app_id>/<instance_id>/events/*`:

1. `window.focus_changed`: `{ focused: boolean, timestamp: number }` (Immediate, `0ms` debounce).
2. `window.state_changed`: `{ previousState: WindowLifecycleState, state: WindowLifecycleState }` (Immediate).
3. `window.bounds_changed`: `{ bounds: LogicalRect, displayId: string, snapZone: SnapZone | null }` (Debounced at `250ms`).

## 11. Synthetic Cursor, Gestures & Hybrid Screen Recording

Because A2G invokes semantic tools rather than synthesizing raw OS mouse events, `abusd` provides an optional **Synthetic Cursor & Hybrid Recording Engine** so agents can produce polished, human-legible walkthroughs and step-by-step tutorials.

### 11.1 Screen-Space Coordinate Reporting (`a2g.ui.locate`)

`a2g.ui.locate` resolves the global screen-space `LogicalRect` (in Device-Independent Pixels, where `(0, 0)` is the top-left of the primary display) of any mounted tool, state slice, or dynamic sub-element.

**Request (Broker / Controller → App):**

```
{
  "jsonrpc": "2.0",
  "id": "loc-01",
  "method": "a2g.ui.locate",
  "params": {
    "target": "a2g://studio.j2v.editor/win-1/tools/timeline.add_keyframe",
    "arguments": {
      "layerId": "layer-title-card",
      "timeMs": 2400
    },
    "scrollIntoView": true
  }
}

```

**Response (App → Broker):**

```
{
  "jsonrpc": "2.0",
  "id": "loc-01",
  "result": {
    "targetRect": { "x": 420, "y": 680, "width": 140, "height": 36 },
    "cursorHint": "pointer"
  }
}

```

**Locate Contract Rules:**

1. **Scroll-Before-Report:** If `scrollIntoView: true` and the element is outside the visible viewport, the Host SDK MUST smoothly scroll it into view and wait for scroll settlement before measuring and returning `targetRect`.
2. **Global Screen Coordinates:** The Host SDK MUST convert viewport-relative bounds (e.g., DOM `getBoundingClientRect()`) into global logical coordinates by adding the OS window origin and any titlebar/chrome inset.
3. **Graceful `null` Fallback:** If a target has no visual representation (e.g., a headless command or background state), the SDK returns `{ "targetRect": null, "reason": "no_visual_target" }`.
4. **Strict Timeout (`500ms`):** `abusd` enforces a `500ms` timeout on `a2g.ui.locate`. If the app does not implement `locate` or times out, `abusd` logs a warning, skips cursor animation, and proceeds directly with tool execution.

### 11.2 Two-Phase Tool Execution Handshake (Locate → Animate → Execute)

When `cursorMode` is enabled in `abusd`, `surfacePolicy != "background"`, and `cursorGesture != "none"`, `abusd` orchestrates `a2g.tool.invoke` in three sequential phases:

1. **Surface Window:** `abusd` enforces `surfacePolicy` (`ensure_visible` or `focus_and_raise`) so the target window is visible and has valid screen coordinates.
2. **Phase 1 — Locate:** `abusd` calls `a2g.ui.locate` on the Host App (`500ms` timeout). If `targetRect` is `null` or times out, `abusd` skips Phase 2.
3. **Phase 2 — Animate:** `abusd` computes the human-like Bézier trajectory from the last synthetic cursor position to `targetRect`, runs the requested `cursorGesture` (default `"click"` for `tier: "mutate"`, `"none"` for `tier: "read"`), and records the motion keyframes to the active recording timeline if recording is enabled.
4. **Phase 3 — Execute:** `abusd` forwards `a2g.tool.invoke` to the Host App right as the synthetic click/gesture lands so the UI state mutates in sync with the cursor.

### 11.3 Standalone Cursor Gestures (`a2g.cursor.gesture`)

Agents can drive the synthetic cursor independently of tool execution to point at metrics, circle callouts, underline text, or demonstrate drag paths during tutorials.

**Request (Controller → Broker):**

```
{
  "jsonrpc": "2.0",
  "id": "cur-05",
  "method": "a2g.cursor.gesture",
  "params": {
    "target": "a2g://studio.j2v.editor/@focused/states/timeline.selection",
    "gesture": "circle",
    "loops": 2,
    "durationMs": 900,
    "paddingPx": 12,
    "inkTrail": true,
    "reason": "Highlighting the active playhead timestamp"
  }
}

```

- **Target Resolution:** If `target` is a canonical `a2g://` URI, `abusd` automatically invokes `a2g.ui.locate` before animating. Controllers may alternatively pass explicit `targetRect` (or `fromRect` and `toRect` for `drag` gestures).
- **Human-Like Motion Contract:** `abusd` MUST NOT use linear interpolation (`lerp`). Cursor trajectories MUST use **Cubic Bézier curves** with slight perpendicular control-point offsets, **Fitts's Law duration scaling**:

  $$
  T = \text{clamp}\left(180 + 120 \ln\left(\frac{d}{50} + 1\right),\ 200,\ 650\right)\text{ ms}
  $$

  (where $d$ is Euclidean distance in DIPs), and steep ease-out deceleration into the target.

- **Click & Ink Feedback:**

  - `click`: Scales cursor down to `0.85x` for `80ms` with an expanding click ripple ring.
  - `circle` / `underline`: When `inkTrail: true`, renders a temporary fading highlighter stroke behind the cursor path.

### 11.4 Hybrid Screen Recording & Timeline Sidecar (`a2g.recording.*`)

Rather than pausing/resuming a live encoder (which produces jarring cuts and bakes in LLM mistakes) or requiring deterministic full-system replay (which fails on live APIs and databases), `abusd` uses a **Hybrid Real-Time Capture + Timeline Sidecar** architecture:

1. **Continuous Raw Capture:** `abusd` captures the target display or window region at native frame rate with the real OS cursor hidden, while simultaneously writing a synchronized `recording.timeline.json` sidecar logging exact video timestamps for every `a2g.tool.invoke`, `a2g.ui.locate`, `a2g.cursor.gesture`, `a2g.tool.undo`, and `a2g.recording.mark_chapter`.
2. **Automated Post-Assembly:** Upon `a2g.recording.stop`, `abusd`'s post-processor automatically:

   - **Strips LLM Dead Air:** Retains active windows around each action (`[action_start - 400ms, action_end + 600ms]`), removing multi-second LLM thinking gaps.
   - **Prunes Undone / Failed Segments:** Automatically excises segments whose `actionId` was reverted via `a2g.tool.undo` or terminated in a non-recoverable error.
   - **Composites 60fps Overlays:** Renders the Bézier synthetic cursor, click ripples, fading ink trails, reason pills, and optional Screen Studio–style smooth auto-zoom into `targetRect` directly onto the output video.

#### Recording RPCs

**Start Recording (`a2g.recording.start`):**

```
{
  "jsonrpc": "2.0",
  "id": "rec-01",
  "method": "a2g.recording.start",
  "params": {
    "displayId": "display-primary",
    "outputPath": "./tutorials/keyframe_guide.mp4",
    "cursorRenderMode": "post_composite",
    "autoZoom": true,
    "trimDeadAir": true,
    "pruneUndoneActions": true
  }
}

```

- `cursorRenderMode`: `"post_composite"` (default; sharpest 60fps cursor + smooth auto-zoom) or `"live_overlay"` (renders a transparent, always-on-top click-through OS overlay in real time for live demos).

**Mark Chapter (`a2g.recording.mark_chapter`):**
Inserts a named chapter marker into `recording.timeline.json` (and optional title card / MP4 chapter metadata).

**Stop & Assemble (`a2g.recording.stop`):**
Finalizes raw capture, writes `recording.timeline.json`, runs the post-assembly pipeline, and returns `{ outputPath, timelinePath, durationMs, trimmedDeadAirMs, prunedActionCount }`.

#### Sidecar Timeline Schema (`recording.timeline.json`)

```
export interface RecordingTimelineSidecar {
  recordingId: string;
  startedAtUnixMs: number;
  display: DisplayInfo;
  fps: number;
  events: TimelineEvent[];
}

export type TimelineEvent =
  | {
      kind: "tool_action";
      actionId: string;
      targetUri: string;
      startOffsetMs: number;
      endOffsetMs: number;
      targetRect: LogicalRect | null;
      cursorHint?: CursorHint;
      cursorGesture: CursorGestureType;
      reason?: string;
      outcome: "completed" | "failed" | "undone";
    }
  | {
      kind: "cursor_gesture";
      startOffsetMs: number;
      endOffsetMs: number;
      gesture: CursorGestureType;
      targetRect: LogicalRect;
      toRect?: LogicalRect;
      inkTrail: boolean;
      reason?: string;
    }
  | {
      kind: "chapter";
      offsetMs: number;
      title: string;
    };

```

## 12. Security, Process Attestation & Permission Model

Because AgentBus controls live user sessions, `abusd` enforces defense-in-depth at the broker layer:

1. **Transport Trust Tiers & Kernel Peer Attestation:**

   - **`attested_local` (Unix Socket / Named Pipe):** `abusd` queries OS kernel credentials (`SO_PEERCRED` on Linux, `LOCAL_PEERCRED` on macOS, `GetNamedPipeClientProcessId` on Windows) to verify the true OS `PID`, `UID`, and executable path of the client. An application cannot spoof another application's `pid` or `appId`.
   - **`unattested_ws` (Loopback WebSocket):** Because TCP loopback does not provide kernel peer credentials, WebSocket connections MUST pass both the 256-bit `session.token` and strict `Origin` allowlist validation (Section 3.2). By default, `unattested_ws` clients cannot register under an `appId` already claimed by an `attested_local` executable, and `abusd` policies restrict `unattested_ws` clients from invoking Northbound admin RPCs (`a2g.workspace.*`, `a2g.recording.*`).

2. **Mandatory Tier Escalation:**

   - Tools declared with `tier: "destructive"` ALWAYS execute with `visualMode: "confirm"` and `surfacePolicy: "focus_and_raise"`. Even if an agent passes `visualMode: "fast"`, `abusd` overrides it to `"confirm"` before forwarding to the host application.

3. **Human Emergency Stop (`Hotkey / Panic Kill`):**

   - Pressing the configurable global OS shortcut (**`Ctrl+Alt+Shift+Escape`** on Windows/Linux, **`Cmd+Opt+Backspace`** on macOS—avoiding the Windows Task Manager `Ctrl+Shift+Escape` reservation) immediately broadcasts `a2g.tool.cancel` to all host apps with `reason: "emergency_stop"`, aborts all in-flight `a2g.tool.invoke` requests with `-32007 (EmergencyStop)`, freezes agent event triggers, and offers a one-click workspace + undo rollback.

4. **Audit Trail Logging:**

   - Every tool invocation, argument payload, resulting `stateDelta`, recording session, and window geometry change is logged locally to `~/.local/state/agentbus/audit.jsonl` with timestamps, `trustTier`, and `agentId` attribution.

## 13. Standard Error Codes & Recovery Contracts

| JSON-RPC Code | Error Name              | Description                                                                 | Recommended Agent Recovery Action                                  |
| ------------- | ----------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `-32001`      | `ElementNotMounted`     | Target tool or UI widget is not mounted in the current view                 | Inspect app state or navigate to the view containing the tool      |
| `-32002`      | `UserRejectedAction`    | Human clicked **Reject** on an inline `confirm` prompt                      | Respect user refusal; ask user for updated instructions            |
| `-32003`      | `ConfirmationTimeout`   | Human did not respond to confirmation prompt within timeout (`60s`)         | Pause workflow and notify user                                     |
| `-32004`      | `UndoUnavailable`       | Target `actionId` is not undoable or was superseded on the LIFO stack       | Inspect current state via `a2g.state.read`                         |
| `-32005`      | `InstanceDisconnected`  | Target GUI window closed or crashed during execution                        | Call `agentbus_list_apps` to verify running instances              |
| `-32006`      | `PermissionDenied`      | Broker security policy blocked agent or `Origin` / `trustTier` check failed | Request user permission elevation in `abus` policy config          |
| `-32007`      | `EmergencyStop`         | Human triggered the global AgentBus pause/abort shortcut                    | Halt all pending tool calls immediately                            |
| `-32008`      | `WindowOperationFailed` | OS window manager rejected move/resize (e.g., locked fullscreen)            | Fall back to in-app scroll/focus without resizing window           |
| `-32009`      | `StateRevisionConflict` | `expectedStateRevisions` did not match current cached state revision        | Call `a2g.state.read`, reconcile changes, and retry if still valid |
| `-32010`      | `HumanPreempted`        | Human interacted with the target window during visual telegraphing          | Yield to human; re-read state after activity settles               |
| `-32011`      | `RecordingFailed`       | Screen capture permission denied, session already active, or encoder error  | Check OS screen recording permissions or active recording status   |

## 14. Reference Client SDK Specification (`@agentbus/react`)

For Electron, Tauri, and Webview-based desktop applications, `@agentbus/react` provides declarative hooks that automate capability registration, unmount cleanup, RFC 6902 state diffing, `a2g.ui.locate` screen-space reporting, DOM visual highlighting, human-takeover preemption, and window control.

Note that `useA2GTool` stores the latest handler via an internal ref (avoiding React stale-closure bugs), passes an `AbortSignal` so handlers can respond cleanly to `a2g.tool.cancel`, and supports an optional `locateTarget(args)` callback for resolving dynamic sub-elements (such as a specific clip or table row):

```
import React, { useRef, useState } from "react";
import {
  AgentBusProvider,
  useA2GTool,
  useA2GState,
  useA2GEvent,
} from "@agentbus/react";

export function VideoEditorApp() {
  return (
    <AgentBusProvider
      appId="studio.j2v.editor"
      appName="J2V Video Studio"
      instanceId="win-1"
      windowAdapter="tauri" // Built-in adapters: "electron" | "tauri" | "browser"
    >
      <TimelineWorkspace />
    </AgentBusProvider>
  );
}

function TimelineWorkspace() {
  const timelineRef = useRef<HTMLDivElement>(null);
  const [playheadMs, setPlayheadMs] = useState(0);
  const playheadRef = useRef(playheadMs);
  playheadRef.current = playheadMs;

  const [clips] = useState([{ id: "clip-1", durationMs: 5000 }]);

  // 1. Expose live state (emits RFC 6902 STATE_DELTA patches & responds to a2g.ui.locate)
  useA2GState({
    name: "timeline.state",
    description: "Current playhead position and clip list on the active timeline",
    targetRef: timelineRef,
    value: { playheadMs, clips },
  });

  // 2. Expose view-scoped tool with automatic screen-space locate, visual telegraphing & preemption
  useA2GTool({
    name: "timeline.seek",
    description: "Moves the timeline playhead to the specified timestamp in milliseconds",
    tier: "mutate",
    defaultVisualMode: "telegraph",
    defaultCursorHint: "pointer",
    targetRef: timelineRef,
    // Optional dynamic resolver for argument-specific sub-elements
    locateTarget: ({ timestampMs }) =>
      timelineRef.current?.querySelector(`[data-time-ms="${timestampMs}"]`) ??
      timelineRef.current,
    inputSchema: {
      type: "object",
      required: ["timestampMs"],
      properties: {
        timestampMs: { type: "number", minimum: 0 },
      },
    },
    handler: async ({ timestampMs }, { signal }) => {
      if (signal.aborted) return;
      const previousMs = playheadRef.current;
      setPlayheadMs(timestampMs);
      return {
        data: { currentPlayheadMs: timestampMs },
        undo: async () => setPlayheadMs(previousMs),
      };
    },
  });

  // 3. Create typed semantic event emitter
  const emitRenderFinished = useA2GEvent<{ outputFile: string; durationMs: number }>(
    "render.completed"
  );

  return (
    <div ref={timelineRef} className="timeline-container">
      Playhead: {playheadMs}ms
    </div>
  );
}

```

## 15. AgentBus CLI (`abus`) Reference

The `abus` CLI allows developers and power users to inspect connected GUI applications, test tools with visual feedback, drive synthetic cursor gestures, record tutorials, tile workspaces, and tail live events from the terminal:

```
# Start the central broker daemon with Northbound MCP server enabled
$ abusd --mcp-stdio --ws-port 4120

# List all registered desktop GUI instances, trust tiers, and window states
$ abus apps ls
INSTANCE URI                        TRUST           PID    STATE    FOCUSED  TOOLS  STATES  WINDOW BOUNDS
a2g://studio.j2v.editor/win-1       attested_local  34912  normal   true     14     4       0,32 1640x1380
a2g://com.microsoft.vscode/win-main attested_local  28104  normal   false    22     6       1650,32 910x1380

# Inspect mounted tools and states for a specific app instance
$ abus inspect a2g://studio.j2v.editor/@focused

# Invoke a GUI tool manually with visual telegraphing and synthetic cursor click
$ abus call a2g://studio.j2v.editor/@focused/tools/timeline.seek \
    --args '{"timestampMs": 2400}' \
    --visual telegraph \
    --cursor click \
    --reason "Testing playhead seek from CLI"

# Trigger a standalone synthetic cursor gesture on a mounted state or tool
$ abus cursor gesture a2g://studio.j2v.editor/@focused/states/timeline.state \
    --type circle \
    --ink-trail \
    --loops 2

# Start, mark chapters in, and stop a hybrid screen recording
$ abus record start --output ./demo.mp4 --auto-zoom --trim-dead-air
$ abus record chapter "Adding Spring Keyframes"
$ abus record stop

# Snap or tile application windows from the CLI
$ abus window snap a2g://studio.j2v.editor/win-1 left-half
$ abus workspace tile main-and-stack \
    a2g://studio.j2v.editor/win-1 \
    a2g://com.microsoft.vscode/win-main

# Restore window layout snapshot
$ abus workspace restore pre-agent-session

# Tail real-time state deltas and semantic events across all apps
$ abus events tail "a2g://*/*/events/**"

```
