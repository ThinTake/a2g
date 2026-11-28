import * as vscode from "vscode";
import type { A2GBridge } from "../client/a2g-bridge.js";
import type { StateManager } from "./state-manager.js";

export function setupEventListeners(
  bridge: A2GBridge,
  stateManager: StateManager,
): vscode.Disposable[] {
  const disposables: vscode.Disposable[] = [];

  // Register events on bridge
  bridge.registerEvent("editor.selection_changed", {
    description: "Emitted when cursor selection changes in active editor.",
    payloadSchema: { type: "object" },
  });

  bridge.registerEvent("editor.tab_changed", {
    description: "Emitted when active tab or open tab set changes.",
    payloadSchema: { type: "object" },
  });

  bridge.registerEvent("document.saved", {
    description: "Emitted when a workspace document is saved.",
    payloadSchema: { type: "object" },
  });

  bridge.registerEvent("window.focus_changed", {
    description: "Emitted when VS Code window gains or loses OS focus.",
    payloadSchema: { type: "object" },
  });

  // 1. Active editor changed
  disposables.push(
    vscode.window.onDidChangeActiveTextEditor(() => {
      stateManager.updateActiveEditor();
      stateManager.updateOpenTabs();
      bridge.emitEvent("editor.tab_changed", {
        timestamp: Date.now(),
        active: stateManager.computeActiveEditorState(),
      });
    }),
  );

  // 2. Cursor selection changed (debounced 100ms)
  let selectionTimer: ReturnType<typeof setTimeout> | undefined;
  disposables.push(
    vscode.window.onDidChangeTextEditorSelection((e) => {
      if (selectionTimer) clearTimeout(selectionTimer);
      selectionTimer = setTimeout(() => {
        stateManager.updateActiveEditor();
        const sel = e.selections[0];
        if (sel) {
          bridge.emitEvent("editor.selection_changed", {
            path: vscode.workspace.asRelativePath(e.textEditor.document.uri),
            startLine: sel.start.line + 1,
            startChar: sel.start.character + 1,
            endLine: sel.end.line + 1,
            endChar: sel.end.character + 1,
            timestamp: Date.now(),
          });
        }
      }, 100);
    }),
  );

  // 3. Tabs changed
  disposables.push(
    vscode.window.tabGroups.onDidChangeTabs(() => {
      stateManager.updateOpenTabs();
      bridge.emitEvent("editor.tab_changed", {
        timestamp: Date.now(),
        tabs: stateManager.computeOpenTabsState(),
      });
    }),
  );

  // 4. Document saved
  disposables.push(
    vscode.workspace.onDidSaveTextDocument((doc) => {
      stateManager.updateActiveEditor();
      stateManager.updateOpenTabs();
      bridge.emitEvent("document.saved", {
        path: vscode.workspace.asRelativePath(doc.uri),
        timestamp: Date.now(),
      });
    }),
  );

  // 5. Window focus changed (§10.5)
  disposables.push(
    vscode.window.onDidChangeWindowState((state) => {
      bridge.focused = state.focused;
      bridge.emitEvent("window.focus_changed", {
        focused: state.focused,
        timestamp: Date.now(),
      });
    }),
  );

  return disposables;
}
