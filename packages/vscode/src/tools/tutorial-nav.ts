import * as vscode from "vscode";
import type { ToolHandlerResult } from "../client/types.js";
import { getTutorialDecorationManager } from "../visual/decorations.js";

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

export async function revealRange(args: {
  path?: string;
  startLine: number;
  endLine?: number;
  at?: "center" | "top" | "bottom";
}): Promise<ToolHandlerResult> {
  let editor = vscode.window.activeTextEditor;
  if (args.path) {
    const uri = resolveUri(args.path);
    const doc = await vscode.workspace.openTextDocument(uri);
    editor = await vscode.window.showTextDocument(doc, { preserveFocus: false });
  }

  if (!editor) throw new Error("No active editor to reveal range in");

  const startLine = Math.max(0, args.startLine - 1);
  const endLine = Math.max(startLine, (args.endLine ?? args.startLine) - 1);
  const range = new vscode.Range(startLine, 0, endLine, 0);

  let revealType = vscode.TextEditorRevealType.InCenter;
  if (args.at === "top") revealType = vscode.TextEditorRevealType.AtTop;
  else if (args.at === "bottom") revealType = vscode.TextEditorRevealType.InCenterIfOutsideViewport;

  editor.revealRange(range, revealType);

  return {
    revealed: true,
    path: vscode.workspace.asRelativePath(editor.document.uri),
    lineRange: [startLine + 1, endLine + 1],
  };
}

export async function highlightRange(args: {
  path?: string;
  startLine: number;
  startChar?: number;
  endLine?: number;
  endChar?: number;
  message?: string;
  style?: "spotlight" | "diff_add" | "diff_remove" | "note";
  durationMs?: number;
}): Promise<ToolHandlerResult> {
  let editor = vscode.window.activeTextEditor;
  if (args.path) {
    const uri = resolveUri(args.path);
    const doc = await vscode.workspace.openTextDocument(uri);
    editor = await vscode.window.showTextDocument(doc, { preserveFocus: false });
  }

  if (!editor) throw new Error("No active editor to highlight range in");

  const startL = Math.max(0, args.startLine - 1);
  const startC = Math.max(0, (args.startChar ?? 1) - 1);
  const endL = Math.max(startL, (args.endLine ?? args.startLine) - 1);
  const endC = Math.max(0, (args.endChar ?? 100) - 1);

  const range = new vscode.Range(startL, startC, endL, endC);
  const decMgr = getTutorialDecorationManager();
  const highlightId = decMgr.applyHighlight(editor, range, {
    ...(args.message !== undefined ? { message: args.message } : {}),
    style: args.style ?? "spotlight",
    ...(args.durationMs !== undefined ? { durationMs: args.durationMs } : {}),
  });

  return {
    highlightId,
    active: true,
    path: vscode.workspace.asRelativePath(editor.document.uri),
    range: { startLine: startL + 1, startChar: startC + 1, endLine: endL + 1, endChar: endC + 1 },
  };
}

export async function clearHighlights(args: { highlightId?: string }): Promise<ToolHandlerResult> {
  const decMgr = getTutorialDecorationManager();
  const cleared = decMgr.clear(args.highlightId);
  return { cleared };
}

export async function setSelection(args: {
  startLine: number;
  startChar: number;
  endLine?: number;
  endChar?: number;
  reveal?: boolean;
}): Promise<ToolHandlerResult> {
  const editor = vscode.window.activeTextEditor;
  if (!editor) throw new Error("No active editor to set selection");

  const startL = Math.max(0, args.startLine - 1);
  const startC = Math.max(0, args.startChar - 1);
  const endL = Math.max(startL, (args.endLine ?? args.startLine) - 1);
  const endC = Math.max(0, (args.endChar ?? args.startChar) - 1);

  const sel = new vscode.Selection(startL, startC, endL, endC);
  editor.selection = sel;

  if (args.reveal ?? true) {
    editor.revealRange(sel, vscode.TextEditorRevealType.InCenterIfOutsideViewport);
  }

  return {
    selection: {
      startLine: startL + 1,
      startChar: startC + 1,
      endLine: endL + 1,
      endChar: endC + 1,
    },
  };
}

export async function getActiveEditor(): Promise<ToolHandlerResult> {
  const editor = vscode.window.activeTextEditor;
  if (!editor) {
    return { active: false };
  }

  const doc = editor.document;
  const sel = editor.selection;
  const visibleRanges = editor.visibleRanges.map((r) => ({
    startLine: r.start.line + 1,
    endLine: r.end.line + 1,
  }));

  return {
    active: true,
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
    visibleRanges,
  };
}

export async function showCallout(args: {
  title: string;
  message: string;
  type?: "info" | "warning";
  actions?: string[];
}): Promise<ToolHandlerResult> {
  const fullMsg = args.title ? `[Tutorial] ${args.title}: ${args.message}` : `[Tutorial] ${args.message}`;
  const actions = args.actions ?? [];

  if (args.type === "warning") {
    const selected = await vscode.window.showWarningMessage(fullMsg, ...actions);
    return { displayed: true, selectedAction: selected };
  }

  const selected = await vscode.window.showInformationMessage(fullMsg, ...actions);
  return { displayed: true, selectedAction: selected };
}
