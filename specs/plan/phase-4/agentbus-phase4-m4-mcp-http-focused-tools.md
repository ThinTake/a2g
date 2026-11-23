# M4.4 — Northbound MCP Streamable HTTP & Tier-2 Dynamic Focused-App Tools

## Goal
Complete the §9 Northbound MCP surface: keep stdio working, add a Streamable
HTTP endpoint on `127.0.0.1:4121/mcp` sharing the exact same dispatcher, and
implement opt-in Tier-2 projection of the `@focused` app's tools as native
top-level MCP tools (`app_<slug>__<tool_name>`) with
`notifications/tools/list_changed` on focus/capability changes.

## Current state
- `mcp/mod.rs::run_stdio` + `handle_mcp_line(broker, line)` handles
  `initialize`, `notifications/initialized`, `tools/list` (static 6 meta-tools),
  `tools/call` → `tools.rs::call_tool` (in-process validation + escalation
  mirror, deferred execution with no GUI round-trip).
- No `mcp/http.rs`, no `mcp/focused_tools.rs`, no dispatcher shared between
  transports, no `--mcp-http-port`, no `--expose-focused-tools`, no SSE.
- WS auth helpers exist (`transport/ws.rs`: `ensure_token`, `is_origin_allowed`,
  Bearer-or-subprotocol check) — reuse for HTTP.

## Design
### Step 1 — Shared dispatcher refactor (`mcp/mod.rs` EDIT, no behavior change)
- Extract `pub async fn dispatch_mcp(broker: Arc<Broker>, method: &str, params: Value, id: Option<Value>) -> Option<Value>`
  (returns the full JSON-RPC reply object or `None` for notifications).
  `handle_mcp_line` becomes: parse line → `dispatch_mcp` → serialize.
- Move the `match method` (`initialize`, `tools/list`, `tools/call`, unknown
  `-32601`, parse `-32700`) verbatim into `dispatch_mcp`. Add unit tests locking
  current stdio behavior BEFORE adding HTTP (guard against refactor drift).

### Step 2 — Streamable HTTP (`mcp/http.rs` NEW)
- `pub async fn serve_mcp_http(broker: Arc<Broker>, port: u16, token: String, expose_focused: bool) -> anyhow::Result<u16>`
  (returns bound port; `0` = ephemeral for tests; same pattern as
  `transport/ws.rs::serve_ws`).
- Routes (axum, separate `Router` from the WS one, bound to `127.0.0.1:port`):
  - `POST /mcp`: JSON-RPC request/response. Auth: `Authorization: Bearer <token>`
    OR `Sec-WebSocket-Protocol`-style token header is N/A — accept Bearer only
    plus same Origin allowlist as WS (`is_origin_allowed`; missing Origin allowed).
    `401` missing/invalid token, `403` forbidden origin. Body = one JSON-RPC object
    (also accept batch arrays? — spec Streamable HTTP allows batches; Phase 4:
    accept single object, return `-32600` for batches with a clear message, document it).
    `tools/call` over HTTP executes the SAME deferred/in-process path as stdio
    (no GUI round-trip change in Phase 4 — document; live execution stays on IPC/WS).
  - `GET /mcp`: SSE stream (`text/event-stream`) for server→client notifications
    (`notifications/tools/list_changed`, plus `notifications/message` for freeze
    state changes as a stretch). Same auth. Keep-alive comment every 15 s.
    Client disconnect ⇒ drop sender. Bound the subscriber set (e.g. 64 SSE clients).
- MCP session semantics: Streamable HTTP `Mcp-Session-Id` header — Phase 4 keeps
  it SIMPLE: stateless per-request (no session map), document that sessions are
  not required for the 6 meta-tools + Tier-2 list. If a client sends the header,
  echo it back; do not reject.
- `main.rs`: add `--mcp-http-port <default 4121>` (`AGENTBUS_MCP_PORT` env wins,
  same pattern as `AGENTBUS_WS_PORT`), `--expose-focused-tools` (bool, default off).
  Serve HTTP concurrently with WS + IPC (three `tokio::spawn` servers, same `Broker`).

### Step 3 — Tier-2 focused tools (`mcp/focused_tools.rs` NEW)
- Gated by `expose_focused: bool` (from flag). When OFF: `tools/list` returns exactly
  the 6 Tier-1 meta-tools (today's behavior, pinned by test).
- When ON:
  - `pub fn focused_tool_names(broker: &Broker) -> Vec<Value>`: resolve
    `@focused` per app (`broker.focus` map → canonical → `registry` entry),
    for each mounted tool emit:
    `{name: "app_<slug>__<tool_name>", description: "[appId/instanceId] <orig description>", inputSchema: <tool.input_schema>}`
    where `slug = app_id lowercased, non-[a-z0-9] → _`, truncated to 32 chars +
    `__<n>` collision suffix when two apps slug identically.
  - `tools/list` = 6 meta-tools + focused projections, sorted deterministically
    (meta first, then by name) so snapshot tests are stable.
  - `tools/call` name routing: if `name` starts with `app_` and contains `__`,
    split into `(slug, tool_name)`, reverse-lookup the live focused instance for
    that slug (re-resolve at CALL time — focus may have moved since list), then
    run the same validation + policy + escalation path as `agentbus_call_tool`
    (share a helper `call_tool_by_target(broker, canonical, tool_name, args)`).
    Stale slug (app disconnected/refocused away) ⇒ `-32005 InstanceDisconnected`
    with `data: {slug}`.
  - `list_changed` emission: subscribe internally to `window.focus_changed`
    (existing `focus` map writes — hook where `focus.insert` happens in router)
    and `a2g.capabilities.patch` (tools added/removed). On either, if the
    projected set changed (hash the sorted name list, compare with last sent),
    push `notifications/tools/list_changed` to all SSE clients AND — for stdio
    clients that declared `listChanged: true` — there is no server→client channel
    on stdio; document that stdio clients must re-`tools/list` (standard MCP limitation).
- Never leak unfocused apps' tools: only the CURRENT focused instance per app id
  is projected. No `@focused` alias confusion: resolve to canonical at list time
  AND re-resolve at call time.

## Tests
- Refactor guard: existing `mcp_smoke` tests pass unchanged after Step 1.
- HTTP auth matrix (mirror `ws_auth.rs` style, new `mcp_http_auth.rs` or fold
  into M4.5 file): no token ⇒ 401, wrong token ⇒ 401, forbidden Origin ⇒ 403,
  missing Origin ⇒ OK, valid ⇒ 200 `tools/list` with 6 tools.
- Tier-2: with flag ON, register app A (focused, tools `timeline.seek`,
  `timeline.delete_clip`) + app B (unfocused) ⇒ `tools/list` contains
  `app_studio_j2v_editor__timeline_seek` (+ delete) and nothing from B; refocus
  B ⇒ list changes, SSE client receives `list_changed`; disconnect A ⇒ its
  projections vanish. With flag OFF ⇒ exactly 6 tools regardless of focus.
- Tier-2 call: `tools/call app_<slug>__timeline_seek` with valid args returns
  the same deferred shape as `agentbus_call_tool`; denied-by-policy tool returns
  `-32006`; unknown slug returns `-32005`.
- SSE: one client connected, trigger focus change, assert `list_changed` event
  arrives within 5 s; client disconnect doesn't break `POST /mcp`.

## Acceptance checklist
- [ ] `POST http://127.0.0.1:4121/mcp` `tools/list` ⇒ 6 tools (flag off) with
      stdio-identical payloads (diff a stdio `tools/list` vs HTTP `tools/list`).
- [ ] `--expose-focused-tools` + timeline-demo focused ⇒ demo's `timeline.seek`
      appears as `app_*__timeline_seek`; `tools/call` on it validates + enforces
      policy identically to `agentbus_call_tool`.
- [ ] Focus switch / capability patch ⇒ SSE `GET /mcp` emits
      `notifications/tools/list_changed`; re-`tools/list` reflects the new set.
- [ ] Wrong/missing token and bad Origin behave like the WS endpoint (401/403).
- [ ] `cargo test`, `fmt`, `clippy -D warnings` clean.

## Risks
- Axum SSE + WS on adjacent ports in one binary → keep routers separate, share
  only `Broker` + auth helpers; test ephemeral ports (`0`) to avoid CI collisions.
- MCP SDK clients expecting session ids → stateless + echo documented; revisit
  sessions only if a real client breaks (out of scope).
- Slug instability across restarts → document that Tier-2 names are
  best-effort/dynamic (clients must handle `list_changed`, never hardcode).

## Dependencies
- Needs M4.1 (MCP calls emit audit) + M4.2 (policy enforced in shared call path).
- Needs `tokio-stream = "0.1"` in `crates/abusd/Cargo.toml`.
- Unblocks M4.5 cases 3–4 and the final live smoke item.
