# Agent-to-GUI Protocol (A2G) & AgentBus (`abusd`) Technical Specification

- **Specification Version:** `0.1.0-draft`
- **Protocol Acronym:** A2G (Agent-to-GUI Protocol)
- **Reference Broker Runtime:** AgentBus (`abusd` daemon / `abus` CLI)
- **Wire Encoding:** JSON-RPC 2.0 (UTF-8 NDJSON over IPC / WebSocket Text Frames)
- **State Diff Format:** IETF RFC 6902 (JSON Patch)
- **Northbound Interop:** Model Context Protocol (MCP) & AG-UI Compatible
- **Status:** Draft Standard Specification

---

## Table of Contents

1. [Executive Summary & Design Philosophy](#1-executive-summary--design-philosophy)
2. [System Architecture & Canonical Addressing (`a2g://`)](#2-system-architecture--canonical-addressing-a2g)
3. [Transport, Discovery & Framing Layer](#3-transport-discovery--framing-layer)
4. [Core Data Schemas (TypeScript / JSON Schema)](#4-core-data-schemas-typescript--json-schema)
5. [Wire Protocol Lifecycle & JSON-RPC 2.0 Methods](#5-wire-protocol-lifecycle--json-rpc-20-methods)
6. [State Synchronization (RFC 6902 JSON Patch)](#6-state-synchronization-rfc-6902-json-patch)
7. [Bidirectional Event Pub/Sub & Debouncing](#7-bidirectional-event-pubsub--debouncing)
8. [Visual Feedback & Human-in-the-Loop (HITL) Contract](#8-visual-feedback--human-in-the-loop-hitl-contract)
9. [Northbound MCP Bridge & Progressive Discovery](#9-northbound-mcp-bridge--progressive-discovery)
10. [Window Management & Workspace Orchestration](#10-window-management--workspace-orchestration)
11. [Security, Process Attestation & Permission Model](#11-security-process-attestation--permission-model)
12. [Standard Error Codes & Recovery Contracts](#12-standard-error-codes--recovery-contracts)
13. [Reference Client SDK Specification (`@agentbus/react`)](#13-reference-client-sdk-specification-agentbusreact)
14. [AgentBus CLI (`abus`) Reference](#14-agentbus-cli-abus-reference)

---

## 1. Executive Summary & Design Philosophy

The **Agent-to-GUI Protocol (A2G)** and its reference local broker **AgentBus (`abusd`)** define an open, cross-platform inter-process communication (IPC) standard enabling AI agents and external programs to inspect, observe, and control live desktop GUI applications with synchronized visual feedback for human observers.

### 1.1 The Architectural Gap
Historically, desktop automation for AI agents has been forced into a false dichotomy:
1. **Brittle Screen Scraping / Computer Use:** Agents capture screenshots and synthesize raw `(x, y)` mouse clicks or keystrokes, or scrape OS Accessibility trees designed for screen readers. This is slow, token-expensive, fragile under layout changes, and blind to internal application state.
2. **Headless Backend APIs / Standard MCP Sidecars:** Agents mutate files or databases behind the scenes without updating the running GUI application, leaving the human user looking at stale state or out-of-sync windows.

### 1.2 Core Design Pillars of A2G & AgentBus
1. **Live View-Scoped Capabilities:** GUI applications dynamically mount and unmount structured tools, observable states, and event triggers as the user navigates across screens, tabs, and modals.
2. **Synchronized Visual Telegraphing:** Every agent tool invocation is paired with visual cues inside the host GUI (smooth scrolling into view, component highlight rings, floating reason pills, and one-click undo affordances) so a human watching the screen can follow and steer the agent.
3. **Reactive Event Pub/Sub:** Agents do not poll screenshots; they subscribe to high-level semantic events across multiple desktop apps via the central `abusd` broker.
4. **First-Class Window & Workspace Orchestration:** `abusd` coordinates window surfacing, semantic screen snapping, and multi-app tiling layouts so visual feedback is never hidden behind minimized or occluded windows.
5. **Native MCP & AG-UI Interoperability:** Southbound state synchronization uses RFC 6902 JSON Patch (`STATE_DELTA`) aligned with AG-UI, while the Northbound broker exposes a compliant Model Context Protocol (MCP) server for immediate compatibility with existing AI agent runtimes.

---

## 2. System Architecture & Canonical Addressing (`a2g://`)

AgentBus decouples **Host GUI Applications** (Southbound) from **AI Agents and Controllers** (Northbound) through a single user-space broker daemon (`abusd`).

```text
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
|  +-----------------------------------------------------------------------------+  |
|  | Security Gatekeeper (OS Peer Attestation, Capability Tiers, Confirm Policy) |  |
|  +-----------------------------------------------------------------------------+  |
+-------------------+------------------------------+------------------------------+-+
                    |                              |                              |
         Unix Socket / Named Pipe       Loopback WebSocket             OS Window Adapter
                    |                              |                              |
+-------------------v--------------+ +-------------v----------------+ +-----------v-+
| GUI App A (e.g., Video Editor)   | | GUI App B (e.g., Code IDE)   | | Native /    |
|  - Embedded A2G SDK              | |  - Embedded A2G SDK          | | Wayland /   |
|  - Visual Synchronizer Overlay   | |  - Visual Synchronizer       | | Win32 /     |
|  - Reactive UI Store + Undo      | |  - Reactive UI Store         | | macOS AX    |
+----------------------------------+ +------------------------------+ +-------------+
```

### 2.1 Component Responsibilities

| Component | Role | Direction | Transport | Primary Interface |
|---|---|---|---|---|
| **Host App + A2G SDK** | Exposes live UI tools, state slices, and events | Southbound | Unix Socket, Named Pipe, WebSocket | A2G JSON-RPC 2.0 |
| **Visual Synchronizer** | Renders highlights, status pills, and HITL approvals | In-Process (GUI) | Native UI / DOM hooks | SDK Lifecycle Hooks |
| **AgentBus Daemon (`abusd`)** | Multiplexes apps, routes calls, debounces events | Central Broker | Local IPC + Loopback WS | A2G Router + Policy Engine |
| **MCP Bridge Adapter** | Translates A2G primitives for LLM agents | Northbound | `stdio`, Streamable HTTP | Model Context Protocol |
| **AgentBus CLI (`abus`)** | Developer inspection, event tailing, manual calls | Northbound | Unix Socket, Named Pipe | A2G Admin RPC |

### 2.2 Canonical URI Addressing (`a2g://`)
Because a user may run multiple instances or windows of the same application simultaneously, every addressable resource in AgentBus uses a canonical URI scheme:

```text
a2g://<app_id>/<instance_id>/<namespace>/<identifier>
```

- **`app_id`**: Reverse-DNS identifier or canonical slug of the application (e.g., `studio.j2v.editor`, `com.microsoft.vscode`, `org.blender.gui`).
- **`instance_id`**: Unique runtime window or process handle assigned during session registration (e.g., `win-01`, `pid-48210`).
  - **Reserved Alias `@focused`**: Resolves dynamically to whichever window of `<app_id>` currently holds or most recently held OS input focus.
  - **Wildcard `*`**: Valid in event subscription patterns to match all instances of an application.
- **`namespace`**: Strictly one of `tools`, `states`, `events`, or `window`.
- **`identifier`**: Dot-separated hierarchical path identifying the specific primitive (e.g., `timeline.clip.split`, `selection.active`, `render.completed`).

---

## 3. Transport, Discovery & Framing Layer

`abusd` listens simultaneously on two local transport channels so both native binaries (Rust, C++, Swift, Python) and sandboxed browser/webview renderers (Electron, Tauri, CEF) can connect without elevated privileges.

### 3.1 Local IPC Socket Endpoints (Primary)
- **Linux:** `$XDG_RUNTIME_DIR/agentbus/abusd.sock` (fallback: `/tmp/agentbus-<uid>/abusd.sock`, directory permissions `0700`, socket permissions `0600`).
- **macOS:** `~/Library/Application Support/agentbus/abusd.sock` (`0600` permissions).
- **Windows:** Named Pipe at `\.\pipegentbus-<SID>-v1` restricted via Windows ACL to the current user SID.

### 3.2 Loopback WebSocket Endpoint (Webview / Renderer Fallback)
- **Endpoint:** `ws://127.0.0.1:4120/v1/a2g` (configurable via `AGENTBUS_WS_PORT`).
- **Authentication:** Requires a 256-bit per-session random bearer token generated by `abusd` on startup and written to `~/.config/agentbus/session.token` (`0600`). Clients pass the token via the `Authorization: Bearer <token>` header or the `Sec-WebSocket-Protocol: a2g.v1, token.<token>` subprotocol header.

### 3.3 Wire Framing
1. **Unix Domain Sockets & Named Pipes:** Messages MUST be framed as **Newline-Delimited JSON (NDJSON)**. Each JSON-RPC 2.0 packet is serialized as compact UTF-8 JSON without embedded unescaped newlines and terminated by a single line-feed byte `
` (`0x0A`).
2. **WebSockets:** Each JSON-RPC 2.0 object MUST be transmitted as a single discrete WebSocket UTF-8 Text Frame (`opcode 0x1`).

### 3.4 Heartbeat & Liveness Detection
- `abusd` emits a transport-level ping or `a2g.session.ping` every `10,000ms`.
- If an application instance fails to respond within `5,000ms` or its socket EOFs, `abusd` immediately marks the instance disconnected, purges its tools from active discovery, and broadcasts `a2g://<app_id>/<instance_id>/events/session.disconnected` to subscribed controllers.

---

## 4. Core Data Schemas (TypeScript / JSON Schema)

All A2G payloads validate against JSON Schema Draft 2020-12. The canonical TypeScript definitions below govern all wire objects:

```typescript
export type ProtocolVersion = "0.1.0";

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
  undoable: boolean;                     // True if handler returns an undo closure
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

---

## 5. Wire Protocol Lifecycle & JSON-RPC 2.0 Methods

All messages over the wire MUST adhere to the JSON-RPC 2.0 specification (`"jsonrpc": "2.0"`).

### 5.1 Application Registration (`a2g.session.register`)
Invoked by the Host App SDK immediately upon connecting to `abusd`.

**Request (App → Broker):**
```json
{
  "jsonrpc": "2.0",
  "id": "reg-01",
  "method": "a2g.session.register",
  "params": {
    "manifest": {
      "protocolVersion": "0.1.0",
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
```json
{
  "jsonrpc": "2.0",
  "id": "reg-01",
  "result": {
    "registered": true,
    "canonicalInstanceUri": "a2g://studio.j2v.editor/win-1",
    "verifiedPid": 34912,
    "brokerVersion": "0.1.0"
  }
}
```

### 5.2 Dynamic View Capability Patching (`a2g.capabilities.patch`)
GUI applications are stateful and hierarchical. When a user opens a modal, switches tabs, or mounts a component tree, the SDK sends a capability diff notification so agents only see tools that are currently valid and mounted in the active UI view.

**Notification (App → Broker):**
```json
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
Sent by an Agent/Controller to `abusd`, which validates policy, ensures the target window satisfies `surfacePolicy`, and routes the call to the target application instance.

**Request (Controller → Broker → App):**
```json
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
    "executionContext": {
      "agentId": "opencode-agent",
      "visualMode": "telegraph",
      "surfacePolicy": "ensure_visible",
      "reason": "Inserting spring bounce keyframe at 2.40s on title card"
    }
  }
}
```

**Response (App → Broker → Controller):**
```json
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

### 5.4 Action Undo & Rollback (`a2g.tool.undo`)
Triggered either by the human user clicking the inline **"Undo"** button in the GUI overlay or programmatically by the agent via `actionId`.

**Request (Controller → Broker → App):**
```json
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
```json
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

---

## 6. State Synchronization (RFC 6902 JSON Patch)

To eliminate screenshot polling and align natively with the **AG-UI (`STATE_SNAPSHOT` / `STATE_DELTA`)** model, A2G maintains an in-memory cache of every registered state slice inside `abusd`.

### 6.1 Reading State (`a2g.state.read`)
Agents can read any mounted state URI instantaneously from the `abusd` cache without blocking the GUI thread:

**Request:**
```json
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
```json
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
```json
{
  "jsonrpc": "2.0",
  "method": "a2g.state.delta",
  "params": {
    "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
    "baseRevision": 14,
    "revision": 15,
    "patch": [
      { "op": "replace", "path": "/playheadMs", "value": 4150 },
      { "op": "replace", "path": "/selectedClipId", "value": "clip-outro" }
    ]
  }
}
```

If `baseRevision` does not match the broker's current revision for that URI (indicating a dropped packet), `abusd` requests a full `a2g.state.snapshot` resync from the host app.

---

## 7. Bidirectional Event Pub/Sub & Debouncing

GUI applications generate high-frequency events. `abusd` acts as a stateful event broker with glob pattern matching, debouncing, and digest batching.

### 7.1 Subscribing to Events (`a2g.events.subscribe`)
Controllers subscribe using URI glob patterns (`*` matches any segment):

```json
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

```json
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

```json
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

---

## 8. Visual Feedback & Human-in-the-Loop (HITL) Contract

To ensure human observers are never surprised by invisible background mutations, every A2G SDK MUST implement the **Visual Synchronizer State Machine**.

### 8.1 Visual Execution Modes

| Visual Mode | Pre-Execution Phase | Execution Phase | Post-Execution Phase | Default For |
|---|---|---|---|---|
| `fast` | None | Immediate handler execution | Subtle corner activity badge | `tier: "read"` |
| `telegraph` | Smooth scroll into view + 250ms highlight ring | Reactive UI store mutation + floating `reason` pill | 4s inline **Undo** button near widget | `tier: "mutate"` |
| `confirm` | Scroll into view + lock target widget | Render inline **Approve / Reject** popover; await user click | Commit action or abort with `-32002` | `tier: "destructive"` |
| `step_by_step` | Pause before execution; display parameter preview | Advance only when human clicks **Next Step** | Persist step entry in visual audit log | Guided debugging |

### 8.2 Visual Telegraphing Lifecycle (`visualMode: "telegraph"`)
When an A2G SDK receives `a2g.tool.invoke` with `visualMode: "telegraph"`:
1. **Target Resolution:** Resolve the bound DOM node (`HTMLElement` ref) or native widget handle registered with the tool.
2. **Viewport Alignment:** If the element intersects less than 80% of the visible scroll container, smoothly scroll it into center view (`scrollIntoView({ behavior: "smooth", block: "center" })`) and wait up to `150ms` for scroll settlement.
3. **Pre-Execution Cue (`250ms`):** Render a high-contrast animated outline border (`2px solid #0075ff` with `4px` offset pulse) around the bounding box of the target widget, accompanied by a floating pill displaying `executionContext.reason`.
4. **In-Thread Reactive Mutation:** Execute the tool `handler(arguments)` inside the main UI state store so inputs, sliders, canvas nodes, or timelines animate visibly.
5. **Post-Execution Rollback Affordance (`4000ms`):** If `undoable: true`, transition the status pill to a compact `"Agent updated [Target] • [Undo]"` badge. Clicking **Undo** invokes the registered undo closure locally and emits `a2g.tool.undone` to `abusd`.

---

## 9. Northbound MCP Bridge & Progressive Discovery

Running `abusd mcp` starts a standard **Model Context Protocol (MCP)** server over `stdio` or Streamable HTTP (`http://127.0.0.1:4121/mcp`).

### 9.1 Solving Context Bloat: Two-Tier Progressive Discovery
If 10 desktop applications expose 30 tools each, injecting 300 tool schemas into an LLM context window degrades accuracy and wastes tokens. `abusd` solves this via a two-tier discovery surface:

#### Tier 1: Core Meta-Tools (Always Mounted — 6 Tools Total)
1. **`agentbus_list_apps`**: Lists all connected GUI applications, their `instanceUri`, window titles, focus state, display placement, and counts of mounted tools/states/events.
2. **`agentbus_inspect_app`**: Accepts an `instanceUri` (or `appId`) and returns the full JSON Schemas for all currently mounted tools, readable states, and subscribable events in that view.
3. **`agentbus_call_tool`**: Invokes any A2G tool (`target`, `arguments`, `visualMode`, `surfacePolicy`, `reason`).
4. **`agentbus_undo_action`**: Reverts a previously executed `actionId`.
5. **`agentbus_read_state`**: Reads the live JSON snapshot of any `a2g://.../states/*` URI.
6. **`agentbus_arrange_workspace`**: Controls window snapping, resizing, minimizing, PiP, multi-window tiling presets, and workspace snapshot restoration.

#### Tier 2: Dynamic Focused-App Tool Injection (Optional Flag `--expose-focused-tools`)
When enabled, `abusd` automatically mirrors the tools of the `@focused` application window as native top-level MCP tools (prefixed as `app_<slug>__<tool_name>`) and emits MCP `notifications/tools/list_changed` whenever the user switches windows or navigates views.

---

## 10. Window Management & Workspace Orchestration

Visual feedback fails if the target application window is minimized, off-screen, or occluded behind other windows. Furthermore, multi-app agent workflows require arranging collaborating applications side-by-side so the human user can observe both simultaneously.

### 10.1 Hybrid Dual-Path Execution Model
Operating systems enforce different security rules for window manipulation (for example, Wayland prohibits external processes from positioning arbitrary windows, whereas an app can resize/minimize itself; conversely, raising a window to the foreground often requires OS broker coordination). `abusd` uses a cooperative dual-path architecture:

| Window Operation | Primary Execution Path | Fallback Execution Path | Rationale |
|---|---|---|---|
| **Resize, Move, Minimize, Maximize, PiP** | **Southbound App SDK** (Electron `BrowserWindow`, Tauri `WebviewWindow`, Qt/GTK) | **Broker OS Adapter** (Win32 `SetWindowPos`, macOS `AXUIElement`, X11/Wayland IPC) | Works reliably even on strict Wayland compositors via self-request |
| **Z-Order Raising & Focus Activation** | **Broker OS Adapter** (`SetForegroundWindow`, `NSRunningApplication`, Compositor IPC) | **Southbound App SDK** (`window.focus()` + user attention request) | Prevents OS focus-stealing blocks when transitioning between apps |
| **Multi-Monitor Work-Area & Tiling Math** | **Central Broker (`abusd`)** | N/A | Only `abusd` knows all open app geometries and OS dock/menubar insets |

### 10.2 Display & Window Geometry Schemas

```typescript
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
  x: number;           // Device-Independent Pixels (DIP)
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

```json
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

```json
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

```json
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
Given monitor `workArea = { x: Wx, y: Wy, width: Ww, height: Wh }` and `gapPx = G`:
- **`split-horizontal` (2 windows, ratios `[r1, r2]`):**
  - Available width `Aw = Ww - (3 * G)`, Available height `Ah = Wh - (2 * G)`.
  - Window 1: `{ x: Wx + G, y: Wy + G, width: round(Aw * r1), height: Ah }`.
  - Window 2: `{ x: Wx + (2 * G) + round(Aw * r1), y: Wy + G, width: round(Aw * r2), height: Ah }`.
- **`main-and-stack` (1 main window + `N` stacked windows on the right, ratios `[rMain, rStack]`):**
  - Main window occupies the left column of width `round(Aw * rMain)` and full height `Ah`.
  - Each of the `N` right-hand stack windows receives width `round(Aw * rStack)` and height `floor((Ah - ((N - 1) * G)) / N)`.
- **Minimum Size Clamping:** If a target window reports `minSize` larger than its computed slot, `abusd` clamps the rectangle to `minSize` and shifts adjacent slots or overlaps gracefully rather than failing the RPC.

#### 2. Restore User Workspace Snapshot (`a2g.workspace.restore`)
Restores all windows to their exact coordinates, display placement, and minimized/maximized states captured prior to agent tiling:

```json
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

---

## 11. Security, Process Attestation & Permission Model

Because AgentBus controls live user sessions, `abusd` enforces defense-in-depth at the broker layer:

1. **Kernel Socket Peer Attestation:**
   When a process connects over a Unix Domain Socket or Named Pipe, `abusd` queries OS kernel credentials (`SO_PEERCRED` on Linux, `LOCAL_PEERCRED` on macOS, `GetNamedPipeClientProcessId` on Windows) to verify the true OS `PID`, `UID`, and executable path of the client. An application cannot spoof another application's `pid` or `appId`.
2. **Mandatory Tier Escalation:**
   - Tools declared with `tier: "destructive"` ALWAYS execute with `visualMode: "confirm"` and `surfacePolicy: "focus_and_raise"`. Even if an agent passes `visualMode: "fast"`, `abusd` overrides it to `"confirm"` before forwarding to the host application.
3. **Human Emergency Stop (`Hotkey / Panic Kill`):**
   - Pressing the global OS shortcut (`Ctrl+Shift+Escape` or `Cmd+Opt+Backspace` registered by `abusd`) immediately aborts all in-flight `a2g.tool.invoke` requests with `-32007 (EmergencyStop)`, freezes agent event triggers, and offers a one-click workspace + undo rollback.
4. **Audit Trail Logging:**
   - Every tool invocation, argument payload, resulting `stateDelta`, and window geometry change is logged locally to `~/.local/state/agentbus/audit.jsonl` with timestamps and `agentId` attribution.

---

## 12. Standard Error Codes & Recovery Contracts

| JSON-RPC Code | Error Name | Description | Recommended Agent Recovery Action |
|---|---|---|---|
| `-32001` | `ElementNotMounted` | Target tool or UI widget is not mounted in the current view | Inspect app state or navigate to the view containing the tool |
| `-32002` | `UserRejectedAction` | Human clicked **Reject** on an inline `confirm` prompt | Respect user refusal; ask user for updated instructions |
| `-32003` | `ConfirmationTimeout` | Human did not respond to confirmation prompt within timeout (`60s`) | Pause workflow and notify user |
| `-32004` | `UndoUnavailable` | Target `actionId` is not undoable or was superseded by newer state | Inspect current state via `a2g.state.read` |
| `-32005` | `InstanceDisconnected` | Target GUI window closed or crashed during execution | Call `agentbus_list_apps` to verify running instances |
| `-32006` | `PermissionDenied` | Broker security policy blocked agent from calling target capability | Request user permission elevation in `abus` policy config |
| `-32007` | `EmergencyStop` | Human triggered the global AgentBus pause/abort shortcut | Halt all pending tool calls immediately |
| `-32008` | `WindowOperationFailed`| OS window manager rejected move/resize (e.g., locked fullscreen) | Fall back to in-app scroll/focus without resizing window |

---

## 13. Reference Client SDK Specification (`@agentbus/react`)

For Electron, Tauri, and Webview-based desktop applications, `@agentbus/react` provides declarative hooks that automate capability registration, unmount cleanup, RFC 6902 state diffing, DOM visual highlighting, and window control:

```tsx
import React, { useRef } from "react";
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
  const [playheadMs, setPlayheadMs] = React.useState(0);
  const [clips, setClips] = React.useState([{ id: "clip-1", durationMs: 5000 }]);

  // 1. Expose live state (automatically emits RFC 6902 STATE_DELTA patches)
  useA2GState({
    name: "timeline.state",
    description: "Current playhead position and clip list on the active timeline",
    value: { playheadMs, clips },
  });

  // 2. Expose view-scoped tool with automatic visual telegraphing on timelineRef
  useA2GTool({
    name: "timeline.seek",
    description: "Moves the timeline playhead to the specified timestamp in milliseconds",
    tier: "mutate",
    defaultVisualMode: "telegraph",
    targetRef: timelineRef,
    inputSchema: {
      type: "object",
      required: ["timestampMs"],
      properties: {
        timestampMs: { type: "number", minimum: 0 },
      },
    },
    handler: async ({ timestampMs }) => {
      const previousMs = playheadMs;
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

---

## 14. AgentBus CLI (`abus`) Reference

The `abus` CLI allows developers and power users to inspect connected GUI applications, test tools with visual feedback, tile workspaces, and tail live events from the terminal:

```bash
# Start the central broker daemon with Northbound MCP server enabled
$ abusd --mcp-stdio --ws-port 4120

# List all registered desktop GUI instances and their window states
$ abus apps ls
INSTANCE URI                        PID    STATE    FOCUSED  TOOLS  STATES  WINDOW BOUNDS
a2g://studio.j2v.editor/win-1       34912  normal   true     14     4       0,32 1640x1380
a2g://com.microsoft.vscode/win-main 28104  normal   false    22     6       1650,32 910x1380

# Inspect mounted tools and states for a specific app instance
$ abus inspect a2g://studio.j2v.editor/@focused

# Invoke a GUI tool manually with visual telegraphing
$ abus call a2g://studio.j2v.editor/@focused/tools/timeline.seek \
    --args '{"timestampMs": 2400}' \
    --visual telegraph \
    --reason "Testing playhead seek from CLI"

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
