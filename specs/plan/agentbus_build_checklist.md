# AgentBus & A2G Build Order Checklist

A high-level build order to track implementation progress from MVP to full v0.2.0 spec coverage.

---

## Phase 1: Protocol & Core Broker (`abusd`)
- [x] Shared protocol definitions and core data schemas
- [x] Local IPC server and session registration lifecycle
- [x] App and instance registry (including focused-window resolution)
- [x] Dynamic view-scoped capability patching (tools, states, events)
- [x] Tool invocation routing with per-instance serialization
- [x] Broker state cache, incremental state updates, and full resync
- [x] Strict LIFO undo tracking and rollback routing
- [x] Northbound MCP bridge with the 6 core meta-tools

## Phase 2: Developer CLI (`abus`)
- [x] List connected application instances and status
- [x] Inspect mounted tools, states, and events for an app
- [x] Manually invoke tools and trigger undo from the terminal
- [x] Tail live events and state updates across apps

## Phase 3: Client SDK & Visual Synchronizer
- [x] Core client SDK for connecting apps to the broker
- [x] Automatic capability mount/unmount patching and state syncing
- [x] Visual Synchronizer (smooth scroll, highlight ring, reason pill, inline undo)
- [x] Inline human confirmation and step-by-step approval overlays
- [x] Human-takeover preemption during visual telegraphing
- [x] React SDK hooks wrapper
- [x] Minimal reference test app to validate end-to-end control

## Phase 4: Security Hardening (M4.1–M4.5)
- [x] Structured audit trail (`audit.jsonl`, async writer, 20 MB rotation, `abus audit tail`)
- [x] Declarative policy engine (`policy.toml`, allow/deny/require_confirm, `-32006`, live reload)
- [x] Global Emergency Stop hotkey + broker freeze (`-32007`, `abus stop`/`resume`, event pause/flush)
- [x] Northbound MCP Streamable HTTP (`:4121/mcp`, SSE) + Tier-2 dynamic focused-app tools
- [x] Integration suite (`security_and_mcp.rs`: deny/audit, e-stop, HTTP auth/parity, Tier-2/SSE) + operator docs 11–14

## Phase 5: OS Windowing & Workspace Orchestration
- [ ] Window surfacing policies (ensure visible, focus and raise, background)
- [ ] Global Emergency Stop hotkey wired to in-flight cancellation
- [ ] Display topology discovery and window lifecycle events
- [ ] Single-window semantic snapping and geometry control
- [ ] Multi-app workspace tiling layouts and snapshot restoration
- [ ] Optional focused-app dynamic tool injection for MCP