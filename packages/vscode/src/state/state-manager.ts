import * as vscode from "vscode";
import type { A2GBridge } from "../client/a2g-bridge.js";

export class StateManager {
  constructor(private bridge: A2GBridge) {
    this.initStates();
  }

  private initStates(): void {
    // 1. Workspace state
    this.bridge.registerState("workspace", this.computeWorkspaceState(), {
      description: "Root workspace folder metadata and opened workspace info.",
      schema: {
        type: "object",
        properties: {
          name: { type: "string" },
          folders: { type: "array", items: { type: "string" } },
          activeFolder: { type: ["string", "null"] },
        },
      },
    });

    // 2. Active editor state
    this.bridge.registerState("active_editor", this.computeActiveEditorState(), {
      description: "Currently focused active text editor, language, cursor, and selection.",
      schema: {
        type: "object",
        properties: {
          path: { type: ["string", "null"] },
          languageId: { type: ["string", "null"] },
          isDirty: { type: "boolean" },
          totalLines: { type: "number" },
          cursor: {
            type: "object",
            properties: { line: { type: "number" }, character: { type: "number" } },
          },
          selection: {
            type: "object",
            properties: {
              startLine: { type: "number" },
              startChar: { type: "number" },
              endLine: { type: "number" },
              endChar: { type: "number" },
              text: { type: "string" },
            },
          },
        },
      },
    });

    // 3. Open tabs state
    this.bridge.registerState("open_tabs", this.computeOpenTabsState(), {
      description: "List of all currently open tabs across editor groups.",
      schema: {
        type: "object",
        properties: {
          tabs: {
            type: "array",
            items: {
              type: "object",
              properties: {
                label: { type: "string" },
                path: { type: "string" },
                isActive: { type: "boolean" },
                isDirty: { type: "boolean" },
                isPinned: { type: "boolean" },
                viewColumn: { type: "number" },
              },
            },
          },
        },
      },
    });
  }

  updateWorkspace(): void {
    this.bridge.setState("workspace", this.computeWorkspaceState());
  }

  updateActiveEditor(): void {
    this.bridge.setState("active_editor", this.computeActiveEditorState());
  }

  updateOpenTabs(): void {
    this.bridge.setState("open_tabs", this.computeOpenTabsState());
  }

  computeWorkspaceState(): Record<string, unknown> {
    const folders = (vscode.workspace.workspaceFolders ?? []).map((f) => f.uri.fsPath);
    return {
      name: vscode.workspace.name ?? "VS Code",
      folders,
      activeFolder: folders[0] ?? null,
    };
  }

  computeActiveEditorState(): Record<string, unknown> {
    const editor = vscode.window.activeTextEditor;
    if (!editor) {
      return {
        path: null,
        languageId: null,
        isDirty: false,
        totalLines: 0,
        cursor: { line: 0, character: 0 },
        selection: { startLine: 0, startChar: 0, endLine: 0, endChar: 0, text: "" },
      };
    }

    const doc = editor.document;
    const sel = editor.selection;

    return {
      path: vscode.workspace.asRelativePath(doc.uri),
      languageId: doc.languageId,
      isDirty: doc.isDirty,
      totalLines: doc.lineCount,
      cursor: {
        line: sel.active.line + 1,
        character: sel.active.character + 1,
      },
      selection: {
        startLine: sel.start.line + 1,
        startChar: sel.start.character + 1,
        endLine: sel.end.line + 1,
        endChar: sel.end.character + 1,
        text: doc.getText(sel),
      },
    };
  }

  computeOpenTabsState(): Record<string, unknown> {
    const tabsList: Array<{
      label: string;
      path?: string;
      isActive: boolean;
      isDirty: boolean;
      isPinned: boolean;
      viewColumn: number;
    }> = [];

    for (const group of vscode.window.tabGroups.all) {
      for (const tab of group.tabs) {
        let filePath: string | undefined;
        if (tab.input && typeof tab.input === "object" && "uri" in tab.input) {
          filePath = vscode.workspace.asRelativePath((tab.input as { uri: vscode.Uri }).uri);
        }
        tabsList.push({
          label: tab.label,
          ...(filePath ? { path: filePath } : {}),
          isActive: tab.isActive,
          isDirty: tab.isDirty,
          isPinned: tab.isPinned,
          viewColumn: group.viewColumn,
        });
      }
    }

    return { tabs: tabsList, count: tabsList.length };
  }
}
