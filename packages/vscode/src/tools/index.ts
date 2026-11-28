import type { A2GBridge } from "../client/a2g-bridge.js";
import * as workspaceFiles from "./workspace-files.js";
import * as editorTabs from "./editor-tabs.js";
import * as tutorialNav from "./tutorial-nav.js";
import * as terminal from "./terminal.js";

export function registerAllTools(bridge: A2GBridge): void {
  // --- Workspace & Files ---
  bridge.registerTool("workspace.list_files", workspaceFiles.listFiles, {
    description: "List files and directories in the workspace matching optional glob patterns.",
    tier: "read",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      properties: {
        path: { type: "string", description: "Relative or absolute root path to search within." },
        recursive: { type: "boolean", default: true },
        includePattern: { type: "string", description: "Include glob pattern (default '**/*')." },
        excludePattern: { type: "string", description: "Exclude glob pattern (default '**/node_modules/**')." },
        maxResults: { type: "number", default: 500 },
      },
    },
  });

  bridge.registerTool("workspace.read_file", workspaceFiles.readFile, {
    description: "Read file contents or line slice from the workspace.",
    tier: "read",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      required: ["path"],
      properties: {
        path: { type: "string", description: "Relative or absolute file path." },
        startLine: { type: "number", description: "1-indexed starting line number." },
        endLine: { type: "number", description: "1-indexed ending line number." },
      },
    },
  });

  bridge.registerTool("workspace.write_file", workspaceFiles.writeFile, {
    description: "Write or create a file in the workspace with undo support.",
    tier: "mutate",
    defaultVisualMode: "telegraph",
    undoable: true,
    inputSchema: {
      type: "object",
      required: ["path", "content"],
      properties: {
        path: { type: "string", description: "Relative or absolute file path to write." },
        content: { type: "string", description: "Full string content to write." },
        createDirectories: { type: "boolean", default: true },
      },
    },
  });

  bridge.registerTool("workspace.edit_file", workspaceFiles.editFile, {
    description: "Apply targeted range edits or search-and-replace to a workspace file with undo support.",
    tier: "mutate",
    defaultVisualMode: "telegraph",
    undoable: true,
    inputSchema: {
      type: "object",
      required: ["path"],
      properties: {
        path: { type: "string", description: "File path to edit." },
        edits: {
          type: "array",
          items: {
            type: "object",
            required: ["newText"],
            properties: {
              range: {
                type: "object",
                required: ["startLine", "startChar", "endLine", "endChar"],
                properties: {
                  startLine: { type: "number" },
                  startChar: { type: "number" },
                  endLine: { type: "number" },
                  endChar: { type: "number" },
                },
              },
              newText: { type: "string" },
            },
          },
        },
        search: { type: "string" },
        replace: { type: "string" },
        replaceAll: { type: "boolean" },
      },
    },
  });

  bridge.registerTool("workspace.delete_file", workspaceFiles.deleteFile, {
    description: "Delete a file or directory from the workspace (tier: destructive).",
    tier: "destructive",
    defaultVisualMode: "confirm",
    undoable: true,
    inputSchema: {
      type: "object",
      required: ["path"],
      properties: {
        path: { type: "string", description: "Path to file or directory to delete." },
        recursive: { type: "boolean", default: false },
        useTrash: { type: "boolean", default: true },
      },
    },
  });

  bridge.registerTool("workspace.create_directory", workspaceFiles.createDirectory, {
    description: "Create a directory in the workspace.",
    tier: "mutate",
    defaultVisualMode: "telegraph",
    inputSchema: {
      type: "object",
      required: ["path"],
      properties: {
        path: { type: "string", description: "Directory path to create." },
      },
    },
  });

  // --- Editor & Tabs ---
  bridge.registerTool("editor.list_open_tabs", editorTabs.listOpenTabs, {
    description: "List all currently open tabs across all editor groups.",
    tier: "read",
    defaultVisualMode: "fast",
    inputSchema: { type: "object" },
  });

  bridge.registerTool("editor.open_file", editorTabs.openFile, {
    description: "Open a file in the editor with optional column and line targeting.",
    tier: "mutate",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      required: ["path"],
      properties: {
        path: { type: "string" },
        viewColumn: { type: "number" },
        preview: { type: "boolean" },
        startLine: { type: "number" },
        startChar: { type: "number" },
      },
    },
  });

  bridge.registerTool("editor.close_tab", editorTabs.closeTab, {
    description: "Close an open tab by path or close the active tab.",
    tier: "mutate",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      properties: {
        path: { type: "string" },
        viewColumn: { type: "number" },
      },
    },
  });

  bridge.registerTool("editor.set_active_tab", editorTabs.setActiveTab, {
    description: "Focus/activate a specific tab by file path.",
    tier: "mutate",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      required: ["path"],
      properties: {
        path: { type: "string" },
        viewColumn: { type: "number" },
      },
    },
  });

  bridge.registerTool("editor.save_file", editorTabs.saveFile, {
    description: "Save active or specified file.",
    tier: "mutate",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      properties: {
        path: { type: "string" },
      },
    },
  });

  // --- Tutorial Presentation & Navigation ---
  bridge.registerTool("editor.reveal_range", tutorialNav.revealRange, {
    description: "Scroll the editor to center and reveal a specific line range for a tutorial step.",
    tier: "read",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      required: ["startLine"],
      properties: {
        path: { type: "string" },
        startLine: { type: "number" },
        endLine: { type: "number" },
        at: { type: "string", enum: ["center", "top", "bottom"] },
      },
    },
  });

  bridge.registerTool("editor.highlight_range", tutorialNav.highlightRange, {
    description: "Apply prominent tutorial spotlight decorations or annotations to code lines.",
    tier: "mutate",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      required: ["startLine"],
      properties: {
        path: { type: "string" },
        startLine: { type: "number" },
        startChar: { type: "number" },
        endLine: { type: "number" },
        endChar: { type: "number" },
        message: { type: "string", description: "Callout note or hover text for the tutorial step." },
        style: { type: "string", enum: ["spotlight", "diff_add", "diff_remove", "note"] },
        durationMs: { type: "number", description: "Optional auto-clear timer in milliseconds." },
      },
    },
  });

  bridge.registerTool("editor.clear_highlights", tutorialNav.clearHighlights, {
    description: "Clear active tutorial highlight decorations.",
    tier: "mutate",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      properties: {
        highlightId: { type: "string" },
      },
    },
  });

  bridge.registerTool("editor.set_selection", tutorialNav.setSelection, {
    description: "Position cursor or select a range of text in the active editor.",
    tier: "mutate",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      required: ["startLine", "startChar"],
      properties: {
        startLine: { type: "number" },
        startChar: { type: "number" },
        endLine: { type: "number" },
        endChar: { type: "number" },
        reveal: { type: "boolean" },
      },
    },
  });

  bridge.registerTool("editor.get_active_editor", tutorialNav.getActiveEditor, {
    description: "Get current active editor metadata, visible range, and cursor/selection state.",
    tier: "read",
    defaultVisualMode: "fast",
    inputSchema: { type: "object" },
  });

  bridge.registerTool("editor.show_callout", tutorialNav.showCallout, {
    description: "Display a step-by-step tutorial banner/callout in VS Code with interactive buttons.",
    tier: "mutate",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      required: ["message"],
      properties: {
        title: { type: "string" },
        message: { type: "string" },
        type: { type: "string", enum: ["info", "warning"] },
        actions: { type: "array", items: { type: "string" } },
      },
    },
  });

  // --- Terminal ---
  bridge.registerTool("terminal.run_command", terminal.runCommand, {
    description: "Run a shell command in the integrated terminal (e.g. running scripts or demo builds).",
    tier: "mutate",
    defaultVisualMode: "telegraph",
    inputSchema: {
      type: "object",
      required: ["command"],
      properties: {
        command: { type: "string" },
        name: { type: "string" },
        show: { type: "boolean" },
        addNewLine: { type: "boolean" },
      },
    },
  });

  bridge.registerTool("terminal.show_terminal", terminal.showTerminal, {
    description: "Reveal the integrated terminal.",
    tier: "read",
    defaultVisualMode: "fast",
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string" },
      },
    },
  });

  bridge.registerTool("terminal.list_terminals", terminal.listTerminals, {
    description: "List active terminal instances.",
    tier: "read",
    defaultVisualMode: "fast",
    inputSchema: { type: "object" },
  });
}
