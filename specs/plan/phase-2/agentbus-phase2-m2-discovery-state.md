# Milestone 2.2 — Discovery & State Inspection

**Goal:** `apps ls`, `inspect`, `state read` — the read-only half of the CLI.
**Spec refs:** §14 (table/commands), §§5–6 (inspect/state shapes). Needs M2.1 done.

## Tasks

1. **`cli.rs` subcommands + `commands/apps.rs`, `commands/state.rs`**
   - `abus apps ls` → `a2g.apps.list`. Columns exactly per §14 example: `INSTANCE URI | TRUST | PID | STATE | FOCUSED | TOOLS | STATES | WINDOW BOUNDS`.
   - `abus inspect <instance_uri>` → `a2g.apps.inspect`. Accept full URI or `@focused` alias (`a2g://studio.j2v.editor/@focused`). Sections: **Tools** (name, tier, visual mode, undoable, description), **States** (name, revision), **Events** (topic, debounce). `--schema` prints full JSON Schemas (`inputSchema`/`schema`/`payloadSchema`).
   - `abus state read <state_uri>` → `a2g.state.read` (resolve `@focused` broker-side). Pretty-print revision header + indented JSON snapshot.
2. **`output.rs` rendering contract**
   - Human mode: `comfy-table` tables for `apps ls`/`inspect`; color via `owo-colors` (auto-respect `NO_COLOR`/non-TTY; never emit ANSI under `--json` or piped output).
   - `--json` mode: print the raw RPC `result` object verbatim (one compact JSON per command, suitable for `jq`/assertions). All diagnostics → stderr.
3. **Global flags** (`cli.rs`): `--socket <path>` (override; threaded through `BusClient::connect`), `--json` (raw output). Both inherited by every subcommand.

## Acceptance criteria

- [ ] `abus apps ls` output contains the §14 columns; matches `tools/list`-equivalent data from MCP (same registry).
- [ ] `abus inspect a2g://<app>/@focused` resolves; `--schema` shows full `inputSchema` for at least one tool.
- [ ] `abus state read <uri>` prints `revision` + snapshot; unknown state exits `1` with `-32001`.
- [ ] `... --json` outputs parse with `jq` (single JSON document, no log contamination).

## Tests to write

- Unit: table rendering snapshots (with/without `--json`), `@focused` arg passthrough (no client-side resolution — broker resolves).
- E2E (first half of `cli_e2e.rs`, extended in M2.5): spawn `abusd` on isolated endpoint + mock app, run `apps ls --json` / `inspect --json` / `state read --json` via `assert_cmd`, assert stdout JSON + exit `0`.
