import * as vscode from "vscode";
import type { ToolHandlerResult } from "../client/types.js";

export async function runCommand(args: {
  command: string;
  name?: string;
  show?: boolean;
  addNewLine?: boolean;
}): Promise<ToolHandlerResult> {
  if (!args.command) throw new Error("command is required");
  const termName = args.name ?? "A2G Tutorial";

  let terminal = vscode.window.terminals.find((t) => t.name === termName);
  if (!terminal) {
    terminal = vscode.window.createTerminal(termName);
  }

  if (args.show ?? true) {
    terminal.show();
  }

  terminal.sendText(args.command, args.addNewLine ?? true);

  return {
    terminal: termName,
    sent: true,
    command: args.command,
  };
}

export async function showTerminal(args: { name?: string }): Promise<ToolHandlerResult> {
  const termName = args.name ?? "A2G Tutorial";
  let terminal = vscode.window.terminals.find((t) => t.name === termName);
  if (!terminal) {
    terminal = vscode.window.createTerminal(termName);
  }
  terminal.show();
  return { visible: true, name: termName };
}

export async function listTerminals(): Promise<ToolHandlerResult> {
  const list = vscode.window.terminals.map((t) => ({
    name: t.name,
  }));
  return { terminals: list, count: list.length };
}
