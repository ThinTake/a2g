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

export async function listFiles(args: {
  path?: string;
  recursive?: boolean;
  includePattern?: string;
  excludePattern?: string;
  maxResults?: number;
}): Promise<ToolHandlerResult> {
  const include = args.includePattern ?? "**/*";
  const exclude = args.excludePattern ?? "**/node_modules/**";
  const max = args.maxResults ?? 500;

  const uris = await vscode.workspace.findFiles(include, exclude, max);
  const files = await Promise.all(
    uris.map(async (u) => {
      try {
        const stat = await vscode.workspace.fs.stat(u);
        const isDir = (stat.type & vscode.FileType.Directory) !== 0;
        return {
          path: vscode.workspace.asRelativePath(u),
          name: u.path.split("/").pop() ?? "",
          type: isDir ? "directory" : "file",
          size: stat.size,
          mtime: stat.mtime,
        };
      } catch {
        return {
          path: vscode.workspace.asRelativePath(u),
          name: u.path.split("/").pop() ?? "",
          type: "file",
        };
      }
    }),
  );

  return { files, count: files.length };
}

export async function readFile(args: {
  path: string;
  startLine?: number;
  endLine?: number;
}): Promise<ToolHandlerResult> {
  if (!args.path) throw new Error("path is required");
  const uri = resolveUri(args.path);
  const raw = await vscode.workspace.fs.readFile(uri);
  const fullText = Buffer.from(raw).toString("utf8");
  const lines = fullText.split(/\r?\n/);
  const totalLines = lines.length;

  if (args.startLine !== undefined || args.endLine !== undefined) {
    const start = Math.max(1, args.startLine ?? 1);
    const end = Math.min(totalLines, args.endLine ?? totalLines);
    const slice = lines.slice(start - 1, end).join("\n");
    return {
      path: vscode.workspace.asRelativePath(uri),
      content: slice,
      startLine: start,
      endLine: end,
      totalLines,
    };
  }

  return {
    path: vscode.workspace.asRelativePath(uri),
    content: fullText,
    totalLines,
  };
}

export async function writeFile(args: {
  path: string;
  content: string;
  createDirectories?: boolean;
}): Promise<ToolHandlerResult> {
  if (!args.path) throw new Error("path is required");
  const uri = resolveUri(args.path);

  let previousContent: Uint8Array | null = null;
  let fileExisted = false;

  try {
    previousContent = await vscode.workspace.fs.readFile(uri);
    fileExisted = true;
  } catch {
    fileExisted = false;
  }

  const encoded = Buffer.from(args.content, "utf8");
  await vscode.workspace.fs.writeFile(uri, encoded);

  const undo = async (): Promise<void> => {
    if (fileExisted && previousContent !== null) {
      await vscode.workspace.fs.writeFile(uri, previousContent);
    } else {
      await vscode.workspace.fs.delete(uri, { recursive: false, useTrash: false });
    }
  };

  return {
    data: {
      path: vscode.workspace.asRelativePath(uri),
      bytesWritten: encoded.length,
      created: !fileExisted,
    },
    undo,
  };
}

export async function editFile(args: {
  path: string;
  edits?: Array<{
    range?: { startLine: number; startChar: number; endLine: number; endChar: number };
    newText: string;
  }>;
  search?: string;
  replace?: string;
  replaceAll?: boolean;
}): Promise<ToolHandlerResult> {
  if (!args.path) throw new Error("path is required");
  const uri = resolveUri(args.path);

  const originalRaw = await vscode.workspace.fs.readFile(uri);
  const originalText = Buffer.from(originalRaw).toString("utf8");

  const doc = await vscode.workspace.openTextDocument(uri);
  const edit = new vscode.WorkspaceEdit();

  if (args.edits && args.edits.length > 0) {
    for (const e of args.edits) {
      if (e.range) {
        const range = new vscode.Range(
          new vscode.Position(e.range.startLine - 1, e.range.startChar - 1),
          new vscode.Position(e.range.endLine - 1, e.range.endChar - 1),
        );
        edit.replace(uri, range, e.newText);
      }
    }
  } else if (args.search !== undefined && args.replace !== undefined) {
    const text = doc.getText();
    const searchStr = args.search;
    const replaceStr = args.replace;
    let idx = text.indexOf(searchStr);

    while (idx !== -1) {
      const startPos = doc.positionAt(idx);
      const endPos = doc.positionAt(idx + searchStr.length);
      edit.replace(uri, new vscode.Range(startPos, endPos), replaceStr);

      if (!args.replaceAll) break;
      idx = text.indexOf(searchStr, idx + searchStr.length);
    }
  }

  const success = await vscode.workspace.applyEdit(edit);
  if (!success) {
    throw new Error(`Failed to apply edit to ${args.path}`);
  }

  await doc.save();

  const undo = async (): Promise<void> => {
    await vscode.workspace.fs.writeFile(uri, Buffer.from(originalText, "utf8"));
    const revertedDoc = await vscode.workspace.openTextDocument(uri);
    await revertedDoc.save();
  };

  return {
    data: {
      path: vscode.workspace.asRelativePath(uri),
      applied: true,
    },
    undo,
  };
}

export async function deleteFile(args: {
  path: string;
  recursive?: boolean;
  useTrash?: boolean;
}): Promise<ToolHandlerResult> {
  if (!args.path) throw new Error("path is required");
  const uri = resolveUri(args.path);

  let cachedContent: Uint8Array | null = null;
  try {
    cachedContent = await vscode.workspace.fs.readFile(uri);
  } catch {
    cachedContent = null;
  }

  await vscode.workspace.fs.delete(uri, {
    recursive: args.recursive ?? false,
    useTrash: args.useTrash ?? true,
  });

  const undo = async (): Promise<void> => {
    if (cachedContent !== null) {
      await vscode.workspace.fs.writeFile(uri, cachedContent);
    }
  };

  return {
    data: {
      path: vscode.workspace.asRelativePath(uri),
      deleted: true,
    },
    undo,
  };
}

export async function createDirectory(args: { path: string }): Promise<ToolHandlerResult> {
  if (!args.path) throw new Error("path is required");
  const uri = resolveUri(args.path);
  await vscode.workspace.fs.createDirectory(uri);
  return {
    path: vscode.workspace.asRelativePath(uri),
    created: true,
  };
}
