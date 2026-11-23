# Timeline demo (AgentBus Phase 3 E2E)

Minimal Vite + React app proving `abus call` → `abusd` → WebSocket → React highlight + state mutation → `abus undo`.

See `specs/plan/docs/10-demo.md` for the full operator runbook. Quick start:

```powershell
# Shell A
cargo run -p abusd -- --ws-port 4120
$tok = (Get-Content "$env:USERPROFILE\.config\agentbus\session.token").Trim()

# Shell B
pnpm install
$env:VITE_A2G_TOKEN = $tok
pnpm --filter timeline-demo dev
# open http://localhost:5173
```

Tools: `timeline.seek` (mutate/telegraph/undoable), `timeline.delete_clip` (destructive → confirm).
State: `timeline.state` (`timestampMs`, `clips`). Event: `render.completed` button.
