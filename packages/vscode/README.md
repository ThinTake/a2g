# AgentBus A2G for VS Code (`agentbus-vscode`)

Visual Studio Code extension implementing the **Agent-to-GUI (A2G) protocol** (`0.3.0-draft`).

## Capabilities
- **Workspace file operations**: `workspace.list_files`, `workspace.read_file`, `workspace.write_file`, `workspace.edit_file`, `workspace.delete_file` (`tier: "destructive"`), `workspace.create_directory`.
- **Editor tab management**: `editor.list_open_tabs`, `editor.open_file`, `editor.close_tab`, `editor.set_active_tab`, `editor.save_file`.
- **Tutorial & presentation tools**: `editor.reveal_range`, `editor.highlight_range` (spotlight/tutorial decorations), `editor.clear_highlights`, `editor.set_selection`, `editor.get_active_editor`, `editor.show_callout`.
- **Terminal execution**: `terminal.run_command`, `terminal.show_terminal`, `terminal.list_terminals`.
- **State synchronization**: RFC 6902 JSON Patch sync of `workspace`, `active_editor`, and `open_tabs`.
- **Undo rollback**: Support for `a2g.tool.undo` reversing file modifications and deletions.
- **Transports**: Local IPC Named Pipe (Windows) / Unix Socket (macOS/Linux) and loopback WebSocket (`ws://127.0.0.1:4120/v1/a2g`).
