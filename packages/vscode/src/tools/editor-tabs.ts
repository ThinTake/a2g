import * as vscode from "vscode";
import type { ToolHandlerResult } from "../client/types.js";

function resolveUri(filePath: string): vscode.Uri {
  if (filePath.startsWith("file://")) {
    return vscode.Uri.parse(filePath);
  }
  if (vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders.length > 0) {
    const root = vscode.workspace.workspaceFolders[0]!.uri;
    if (filePath.startsWith("/") || filePath.match(/^[a-zA-Z]:[\\/]/)) {
      return vscode.Uri.file(filePath);
    }
    return vscode.Uri.joinPath(root, filePath);
  }
  return vscode.Uri.file(filePath);
}

export async function listOpenTabs(): Promise<ToolHandlerResult> {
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

  const activeTab = tabsList.find((t) => t.isActive);
  return { tabs: tabsList, count: tabsList.length, activeTab };
}

export async function openFile(args: {
  path: string;
  viewColumn?: number;
  preview?: boolean;
  startLine?: number;
  startChar?: number;
}): Promise<ToolHandlerResult> {
  if (!args.path) throw new Error("path is required");
  const uri = resolveUri(args.path);
  const doc = await vscode.workspace.openTextDocument(uri);

  let selection: vscode.Range | undefined;
  if (args.startLine !== undefined) {
    const line = Math.max(0, args.startLine - 1);
    const char = Math.max(0, (args.startChar ?? 1) - 1);
    const pos = new vscode.Position(line, char);
    selection = new vscode.Range(pos, pos);
  }

  const showOptions: vscode.TextDocumentShowOptions = {
    viewColumn: args.viewColumn !== undefined ? args.viewColumn : vscode.ViewColumn.One,
    preview: args.preview ?? false,
    preserveFocus: false,
    ...(selection ? { selection } : {}),
  };

  const editor = await vscode.window.showTextDocument(doc, showOptions);

  return {
    opened: true,
    path: vscode.workspace.asRelativePath(uri),
    viewColumn: editor.viewColumn,
  };
}

export async function closeTab(args: {
  path?: string;
  viewColumn?: number;
}): Promise<ToolHandlerResult> {
  let targetTab: vscode.Tab | undefined;

  for (const group of vscode.window.tabGroups.all) {
    if (args.viewColumn !== undefined && group.viewColumn !== args.viewColumn) {
      continue;
    }
    for (const tab of group.tabs) {
      if (args.path) {
        if (tab.input && typeof tab.input === "object" && "uri" in tab.input) {
          const tabUri = (tab.input as { uri: vscode.Uri }).uri;
          const rel = vscode.workspace.asRelativePath(tabUri);
          if (rel === args.path || tabUri.fsPath === args.path) {
            targetTab = tab;
            break;
          }
        }
      } else if (tab.isActive) {
        targetTab = tab;
        break;
      }
    }
    if (targetTab) break;
  }

  if (targetTab) {
    await vscode.window.tabGroups.close(targetTab);
    return { closed: true, label: targetTab.label };
  }

  return { closed: false, message: "Tab not found" };
}

export async function setActiveTab(args: {
  path: string;
  viewColumn?: number;
}): Promise<ToolHandlerResult> {
  if (!args.path) throw new Error("path is required");
  return openFile({
    path: args.path,
    ...(args.viewColumn !== undefined ? { viewColumn: args.viewColumn } : {}),
    preview: false,
  });
}

export async function saveFile(args: { path?: string }): Promise<ToolHandlerResult> {
  if (args.path) {
    const uri = resolveUri(args.path);
    const doc = await vscode.workspace.openTextDocument(uri);
    const saved = await doc.save();
    return { saved, path: vscode.workspace.asRelativePath(uri) };
  }

  const active = vscode.window.activeTextEditor;
  if (!active) {
    return { saved: false, message: "No active editor" };
  }

  const saved = await active.document.save();
  return { saved, path: vscode.workspace.asRelativePath(active.document.uri) };
}
