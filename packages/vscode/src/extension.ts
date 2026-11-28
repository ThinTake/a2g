import * as vscode from "vscode";
import { ConnectionManager, type ConnectionConfig } from "./transport/connection.js";
import { A2GBridge } from "./client/a2g-bridge.js";
import { registerAllTools } from "./tools/index.js";
import { StateManager } from "./state/state-manager.js";
import { setupEventListeners } from "./state/listeners.js";
import { getTutorialDecorationManager } from "./visual/decorations.js";

let bridge: A2GBridge | null = null;
let connection: ConnectionManager | null = null;
let statusBarItem: vscode.StatusBarItem | null = null;

function loadConfig(): ConnectionConfig {
  const cfg = vscode.workspace.getConfiguration("agentbus");
  return {
    transport: cfg.get<"ipc" | "ws" | "auto">("transport", "auto"),
    socketPath: cfg.get<string>("socketPath", ""),
    wsUrl: cfg.get<string>("wsUrl", "ws://127.0.0.1:4120/v1/a2g"),
    token: cfg.get<string>("token", ""),
  };
}

function computeInstanceId(): string {
  const folders = vscode.workspace.workspaceFolders;
  if (folders && folders.length > 0) {
    const rootPath = folders[0]!.uri.fsPath;
    let hash = 0;
    for (let i = 0; i < rootPath.length; i++) {
      hash = (hash << 5) - hash + rootPath.charCodeAt(i);
      hash |= 0;
    }
    const safeHash = Math.abs(hash).toString(36);
    const folderName = folders[0]!.name.replace(/[^a-zA-Z0-9_-]/g, "_");
    return `${folderName}-${safeHash}`;
  }
  return `win-${process.pid}`;
}

export function activate(context: vscode.ExtensionContext): void {
  const config = loadConfig();
  connection = new ConnectionManager(config);

  const instanceId = computeInstanceId();
  const windowTitle = vscode.workspace.name ?? "VS Code";

  bridge = new A2GBridge(connection, {
    appId: "com.microsoft.vscode",
    appName: "Visual Studio Code",
    appVersion: vscode.version,
    instanceId,
    pid: process.pid,
    windowTitle,
    focused: vscode.window.state.focused,
  });

  // Register tools, state and events
  registerAllTools(bridge);
  const stateManager = new StateManager(bridge);
  const eventDisposables = setupEventListeners(bridge, stateManager);
  for (const d of eventDisposables) {
    context.subscriptions.push(d);
  }

  // Status Bar
  statusBarItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  statusBarItem.command = "agentbus.status";
  context.subscriptions.push(statusBarItem);

  const updateStatusUi = (status: string): void => {
    if (!statusBarItem) return;
    if (status === "ready") {
      statusBarItem.text = "$(plug) A2G: Connected";
      statusBarItem.tooltip = `Connected to AgentBus daemon\nInstance: ${bridge?.canonicalInstanceUri}\nClick for options.`;
      statusBarItem.backgroundColor = undefined;
      statusBarItem.show();
    } else if (status === "connecting" || status === "reconnecting") {
      statusBarItem.text = "$(sync~spin) A2G: Connecting";
      statusBarItem.tooltip = "Connecting to AgentBus daemon...";
      statusBarItem.backgroundColor = undefined;
      statusBarItem.show();
    } else {
      statusBarItem.text = "$(plug) A2G: Offline";
      statusBarItem.tooltip = "AgentBus daemon disconnected. Start abusd or click to reconnect.";
      statusBarItem.backgroundColor = new vscode.ThemeColor("statusBarItem.warningBackground");
      statusBarItem.show();
    }
  };

  context.subscriptions.push({
    dispose: connection.onStatusChange((s) => updateStatusUi(s)),
  });

  // Commands
  context.subscriptions.push(
    vscode.commands.registerCommand("agentbus.reconnect", async () => {
      vscode.window.showInformationMessage("AgentBus: Reconnecting...");
      await connection?.reconnectNow();
    }),
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("agentbus.copyUri", async () => {
      if (bridge) {
        await vscode.env.clipboard.writeText(bridge.canonicalInstanceUri);
        vscode.window.showInformationMessage(`Copied: ${bridge.canonicalInstanceUri}`);
      }
    }),
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("agentbus.status", async () => {
      const status = connection?.currentStatus ?? "disconnected";
      const items: vscode.QuickPickItem[] = [
        { label: `Status: ${status}`, description: bridge?.canonicalInstanceUri ?? "" },
        { label: "Reconnect", description: "Force reconnection to abusd" },
        { label: "Copy Canonical Instance URI", description: "Copy a2g:// URI to clipboard" },
        { label: "Clear Tutorial Highlights", description: "Remove all active tutorial decorations" },
      ];
      const choice = await vscode.window.showQuickPick(items, {
        placeHolder: "AgentBus A2G Protocol Controls",
      });

      if (choice?.label === "Reconnect") {
        await connection?.reconnectNow();
      } else if (choice?.label === "Copy Canonical Instance URI") {
        if (bridge) {
          await vscode.env.clipboard.writeText(bridge.canonicalInstanceUri);
          vscode.window.showInformationMessage(`Copied: ${bridge.canonicalInstanceUri}`);
        }
      } else if (choice?.label === "Clear Tutorial Highlights") {
        getTutorialDecorationManager().clear();
        vscode.window.showInformationMessage("Cleared tutorial highlights.");
      }
    }),
  );

  // Configuration change listener
  context.subscriptions.push(
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("agentbus")) {
        const nextCfg = loadConfig();
        connection?.updateConfig(nextCfg);
      }
    }),
  );

  // Initiate connection
  void connection.connect();
}

export function deactivate(): void {
  getTutorialDecorationManager().dispose();
  if (connection) {
    void connection.close();
    connection = null;
  }
  bridge = null;
  if (statusBarItem) {
    statusBarItem.dispose();
    statusBarItem = null;
  }
}
