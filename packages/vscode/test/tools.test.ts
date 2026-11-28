import { describe, it, expect, beforeEach, vi } from "vitest";

const mockVsCode = vi.hoisted(() => {
  class MockUri {
    constructor(readonly scheme: string, readonly authority: string, readonly path: string) {}

    static file(p: string): MockUri {
      const normalized = p.replace(/\\/g, "/");
      return new MockUri("file", "", normalized.startsWith("/") ? normalized : "/" + normalized);
    }

    static parse(val: string): MockUri {
      const parts = val.split("://");
      const scheme = parts[0] ?? "file";
      const rest = parts[1] ?? "";
      return new MockUri(scheme, "", rest.startsWith("/") ? rest : "/" + rest);
    }

    static joinPath(base: MockUri, ...parts: string[]): MockUri {
      const joined = [base.path, ...parts].join("/").replace(/\/+/g, "/");
      return new MockUri(base.scheme, base.authority, joined);
    }

    get fsPath(): string {
      return this.path.startsWith("/") && process.platform === "win32" && this.path.length > 2 && this.path[2] === ":"
        ? this.path.slice(1)
        : this.path;
    }
  }

  class MockPosition {
    constructor(readonly line: number, readonly character: number) {}
  }

  class MockRange {
    readonly start: MockPosition;
    readonly end: MockPosition;

    constructor(p1: MockPosition | number, p2: MockPosition | number, p3?: number, p4?: number) {
      if (typeof p1 === "number" && typeof p2 === "number" && typeof p3 === "number" && typeof p4 === "number") {
        this.start = new MockPosition(p1, p2);
        this.end = new MockPosition(p3, p4);
      } else {
        this.start = p1 as MockPosition;
        this.end = p2 as MockPosition;
      }
    }
  }

  class MockSelection extends MockRange {
    readonly anchor: MockPosition;
    readonly active: MockPosition;

    constructor(anchorOrL1: MockPosition | number, activeOrC1: MockPosition | number, l2?: number, c2?: number) {
      if (typeof anchorOrL1 === "number" && typeof activeOrC1 === "number" && typeof l2 === "number" && typeof c2 === "number") {
        super(anchorOrL1, activeOrC1, l2, c2);
        this.anchor = new MockPosition(anchorOrL1, activeOrC1);
        this.active = new MockPosition(l2, c2);
      } else {
        super(anchorOrL1 as MockPosition, activeOrC1 as MockPosition);
        this.anchor = anchorOrL1 as MockPosition;
        this.active = activeOrC1 as MockPosition;
      }
    }
  }

  const FileType = {
    Unknown: 0,
    File: 1,
    Directory: 2,
    SymbolicLink: 64,
  };

  const ViewColumn = {
    One: 1,
    Two: 2,
    Three: 3,
  };

  const TextEditorRevealType = {
    Default: 0,
    InCenter: 1,
    InCenterIfOutsideViewport: 2,
    AtTop: 3,
  };

  const OverviewRulerLane = {
    Left: 1,
    Center: 2,
    Right: 4,
    Full: 7,
  };

  class MockWorkspaceEdit {
    readonly edits: Array<{ uri: MockUri; range?: MockRange; newText: string }> = [];

    replace(uri: MockUri, range: MockRange, newText: string): void {
      this.edits.push({ uri, range, newText });
    }
  }

  const files = new Map<string, Uint8Array>();
  const directories = new Set<string>();

  const workspaceFolders = [
    {
      uri: MockUri.file("C:/workspace/project"),
      name: "project",
      index: 0,
    },
  ];

  directories.add("/workspace/project");

  let activeEditor: any = null;
  const tabList: any[] = [];
  const terminals: any[] = [];
  let nextDecorationId = 1;

  return {
    Uri: MockUri,
    Position: MockPosition,
    Range: MockRange,
    Selection: MockSelection,
    FileType,
    ViewColumn,
    TextEditorRevealType,
    OverviewRulerLane,
    WorkspaceEdit: MockWorkspaceEdit,

    workspace: {
      workspaceFolders,
      name: "project",
      asRelativePath: (u: MockUri | string): string => {
        const p = typeof u === "string" ? u : u.fsPath;
        return p.replace(/^[a-zA-Z]:[\\/]workspace[\\/]project[\\/]?/, "").replace(/^\/workspace\/project\/?/, "");
      },
      fs: {
        readFile: async (uri: MockUri): Promise<Uint8Array> => {
          const key = uri.path;
          const data = files.get(key);
          if (!data) throw new Error(`File not found: ${key}`);
          return data;
        },
        writeFile: async (uri: MockUri, content: Uint8Array): Promise<void> => {
          files.set(uri.path, content);
        },
        delete: async (uri: MockUri): Promise<void> => {
          files.delete(uri.path);
          directories.delete(uri.path);
        },
        createDirectory: async (uri: MockUri): Promise<void> => {
          directories.add(uri.path);
        },
        stat: async (uri: MockUri) => {
          if (directories.has(uri.path)) {
            return { type: FileType.Directory, size: 0, mtime: Date.now() };
          }
          const f = files.get(uri.path);
          if (f) {
            return { type: FileType.File, size: f.length, mtime: Date.now() };
          }
          throw new Error(`Path not found: ${uri.path}`);
        },
      },
      findFiles: async (include: string, exclude?: string, maxResults?: number): Promise<MockUri[]> => {
        const res: MockUri[] = [];
        for (const k of files.keys()) {
          res.push(new MockUri("file", "", k));
          if (maxResults && res.length >= maxResults) break;
        }
        return res;
      },
      openTextDocument: async (uri: MockUri) => {
        const raw = files.get(uri.path) ?? new Uint8Array();
        const text = Buffer.from(raw).toString("utf8");
        return {
          uri,
          languageId: "typescript",
          isDirty: false,
          lineCount: text.split("\n").length,
          getText: (range?: MockRange) => {
            if (!range) return text;
            const lines = text.split("\n");
            return lines.slice(range.start.line, range.end.line + 1).join("\n");
          },
          positionAt: (offset: number) => {
            let line = 0;
            let char = 0;
            for (let i = 0; i < offset && i < text.length; i++) {
              if (text[i] === "\n") {
                line++;
                char = 0;
              } else {
                char++;
              }
            }
            return new MockPosition(line, char);
          },
          save: async () => true,
        };
      },
      applyEdit: async (edit: MockWorkspaceEdit): Promise<boolean> => {
        for (const e of edit.edits) {
          const docRaw = files.get(e.uri.path) ?? new Uint8Array();
          let text = Buffer.from(docRaw).toString("utf8");
          if (e.range) {
            text = e.newText;
          }
          files.set(e.uri.path, Buffer.from(text, "utf8"));
        }
        return true;
      },
      onDidSaveTextDocument: (fn: any) => ({ dispose: () => {} }),
      getConfiguration: () => ({
        get: (key: string, def: any) => def,
      }),
    },

    window: {
      get activeTextEditor() {
        return activeEditor;
      },
      set activeTextEditor(ed: any) {
        activeEditor = ed;
      },
      tabGroups: {
        all: [
          {
            viewColumn: 1,
            tabs: tabList,
          },
        ],
        close: async (tab: any) => {
          const idx = tabList.indexOf(tab);
          if (idx !== -1) tabList.splice(idx, 1);
        },
      },
      terminals,
      createTerminal: (name: string) => {
        const term = {
          name,
          sent: [] as string[],
          show: () => {},
          sendText: (cmd: string) => {
            term.sent.push(cmd);
          },
        };
        terminals.push(term);
        return term;
      },
      showTextDocument: async (doc: any, options?: any) => {
        const editor = {
          document: doc,
          viewColumn: options?.viewColumn ?? 1,
          selection: options?.selection ?? new MockSelection(0, 0, 0, 0),
          visibleRanges: [new MockRange(0, 0, doc.lineCount, 0)],
          revealRange: (range: MockRange, revealType: number) => {},
          setDecorations: (type: any, opts: any[]) => {},
        };
        activeEditor = editor;
        tabList.push({
          label: doc.uri.path.split("/").pop() ?? "tab",
          input: { uri: doc.uri },
          isActive: true,
          isDirty: false,
          isPinned: false,
        });
        return editor;
      },
      createTextEditorDecorationType: (options: any) => ({
        key: `dec-${nextDecorationId++}`,
        dispose: () => {},
      }),
      showInformationMessage: async (msg: string, ...actions: string[]) => actions[0],
      showWarningMessage: async (msg: string, ...actions: string[]) => actions[0],
      showQuickPick: async () => undefined,
      createStatusBarItem: () => ({
        text: "",
        tooltip: "",
        command: "",
        show: () => {},
        dispose: () => {},
      }),
      onDidChangeActiveTextEditor: () => ({ dispose: () => {} }),
      onDidChangeTextEditorSelection: () => ({ dispose: () => {} }),
      onDidChangeWindowState: () => ({ dispose: () => {} }),
      state: { focused: true },
    },

    commands: {
      registerCommand: () => ({ dispose: () => {} }),
    },

    env: {
      clipboard: {
        writeText: async (t: string) => {},
      },
    },

    _store: {
      files,
      directories,
      tabList,
      terminals,
    },
  };
});

vi.mock("vscode", () => mockVsCode);

// Import after mocking
import * as workspaceFiles from "../src/tools/workspace-files.js";
import * as editorTabs from "../src/tools/editor-tabs.js";
import * as tutorialNav from "../src/tools/tutorial-nav.js";
import * as terminal from "../src/tools/terminal.js";

describe("A2G Tools", () => {
  beforeEach(() => {
    mockVsCode._store.files.clear();
    mockVsCode._store.directories.clear();
    mockVsCode._store.tabList.length = 0;
    mockVsCode._store.terminals.length = 0;
  });

  describe("Workspace File Tools", () => {
    it("writes and reads files in workspace", async () => {
      const writeRes = (await workspaceFiles.writeFile({
        path: "src/main.ts",
        content: "console.log('hello world');\nconst x = 1;\nconst y = 2;",
      })) as any;

      expect(writeRes.data.created).toBe(true);
      expect(typeof writeRes.undo).toBe("function");

      const readRes = (await workspaceFiles.readFile({
        path: "src/main.ts",
      })) as any;

      expect(readRes.content).toContain("console.log('hello world');");
      expect(readRes.totalLines).toBe(3);
    });

    it("reads partial file slices with startLine and endLine", async () => {
      await workspaceFiles.writeFile({
        path: "src/slice.ts",
        content: "line 1\nline 2\nline 3\nline 4\nline 5",
      });

      const sliceRes = (await workspaceFiles.readFile({
        path: "src/slice.ts",
        startLine: 2,
        endLine: 4,
      })) as any;

      expect(sliceRes.content).toBe("line 2\nline 3\nline 4");
      expect(sliceRes.startLine).toBe(2);
      expect(sliceRes.endLine).toBe(4);
      expect(sliceRes.totalLines).toBe(5);
    });

    it("supports write_file undo to delete newly created file", async () => {
      const res = (await workspaceFiles.writeFile({
        path: "src/temp.txt",
        content: "temporary",
      })) as any;

      expect(res.data.created).toBe(true);
      // Undo
      await res.undo();

      await expect(workspaceFiles.readFile({ path: "src/temp.txt" })).rejects.toThrow();
    });

    it("edits file and supports undo", async () => {
      await workspaceFiles.writeFile({
        path: "src/edit_test.ts",
        content: "function test() {\n  return false;\n}",
      });

      const editRes = (await workspaceFiles.editFile({
        path: "src/edit_test.ts",
        search: "return false;",
        replace: "return true;",
      })) as any;

      expect(editRes.data.applied).toBe(true);
      expect(typeof editRes.undo).toBe("function");

      const read1 = (await workspaceFiles.readFile({ path: "src/edit_test.ts" })) as any;
      expect(read1.content).toContain("return true;");

      // Rollback via undo
      await editRes.undo();
      const readReverted = (await workspaceFiles.readFile({ path: "src/edit_test.ts" })) as any;
      expect(readReverted.content).toContain("return false;");
    });

    it("deletes file and supports undo to restore", async () => {
      await workspaceFiles.writeFile({
        path: "src/to_delete.txt",
        content: "critical data",
      });

      const delRes = (await workspaceFiles.deleteFile({
        path: "src/to_delete.txt",
      })) as any;

      expect(delRes.data.deleted).toBe(true);
      expect(typeof delRes.undo).toBe("function");

      await expect(workspaceFiles.readFile({ path: "src/to_delete.txt" })).rejects.toThrow();

      // Undo deletion
      await delRes.undo();
      const restored = (await workspaceFiles.readFile({ path: "src/to_delete.txt" })) as any;
      expect(restored.content).toBe("critical data");
    });

    it("creates directories and lists files", async () => {
      await workspaceFiles.createDirectory({ path: "src/components" });
      await workspaceFiles.writeFile({ path: "src/components/Button.tsx", content: "<button />" });

      const listRes = (await workspaceFiles.listFiles({})) as any;
      expect(listRes.files.length).toBeGreaterThan(0);
    });
  });

  describe("Editor Tabs Tools", () => {
    it("opens a file and lists open tabs", async () => {
      await workspaceFiles.writeFile({ path: "src/App.tsx", content: "export default App;" });

      const openRes = (await editorTabs.openFile({ path: "src/App.tsx", viewColumn: 1 })) as any;
      expect(openRes.opened).toBe(true);

      const tabsRes = (await editorTabs.listOpenTabs()) as any;
      expect(tabsRes.tabs.length).toBeGreaterThan(0);
      expect(tabsRes.tabs[0].path).toBe("src/App.tsx");
    });

    it("closes an open tab", async () => {
      await workspaceFiles.writeFile({ path: "src/Modal.tsx", content: "modal" });
      await editorTabs.openFile({ path: "src/Modal.tsx" });

      const closeRes = (await editorTabs.closeTab({ path: "src/Modal.tsx" })) as any;
      expect(closeRes.closed).toBe(true);
    });

    it("saves active file", async () => {
      await workspaceFiles.writeFile({ path: "src/Doc.txt", content: "doc text" });
      await editorTabs.openFile({ path: "src/Doc.txt" });

      const saveRes = (await editorTabs.saveFile({})) as any;
      expect(saveRes.saved).toBe(true);
    });
  });

  describe("Tutorial Navigation & Highlights", () => {
    it("reveals line range in active editor", async () => {
      await workspaceFiles.writeFile({
        path: "src/tutorial.ts",
        content: "// Step 1\nfunction step1() {\n  return 1;\n}\n// Step 2\nfunction step2() {\n  return 2;\n}",
      });
      await editorTabs.openFile({ path: "src/tutorial.ts" });

      const revRes = (await tutorialNav.revealRange({
        startLine: 2,
        endLine: 4,
        at: "center",
      })) as any;

      expect(revRes.revealed).toBe(true);
      expect(revRes.lineRange).toEqual([2, 4]);
    });

    it("applies tutorial highlight decoration and clears it", async () => {
      await workspaceFiles.writeFile({ path: "src/sample.ts", content: "const a = 10;" });
      await editorTabs.openFile({ path: "src/sample.ts" });

      const hlRes = (await tutorialNav.highlightRange({
        startLine: 1,
        endLine: 1,
        message: "Notice the constant definition here",
        style: "spotlight",
      })) as any;

      expect(hlRes.active).toBe(true);
      expect(typeof hlRes.highlightId).toBe("string");

      const clearRes = (await tutorialNav.clearHighlights({ highlightId: hlRes.highlightId })) as any;
      expect(clearRes.cleared).toBe(1);
    });

    it("sets editor selection and inspects active editor", async () => {
      await workspaceFiles.writeFile({ path: "src/active.ts", content: "const message = 'Antigravity';" });
      await editorTabs.openFile({ path: "src/active.ts" });

      const selRes = (await tutorialNav.setSelection({
        startLine: 1,
        startChar: 7,
        endLine: 1,
        endChar: 14,
      })) as any;

      expect(selRes.selection.startLine).toBe(1);
      expect(selRes.selection.startChar).toBe(7);

      const activeRes = (await tutorialNav.getActiveEditor()) as any;
      expect(activeRes.active).toBe(true);
      expect(activeRes.path).toBe("src/active.ts");
    });

    it("shows tutorial callout message", async () => {
      const calloutRes = (await tutorialNav.showCallout({
        title: "Step 1",
        message: "Welcome to the tutorial!",
        type: "info",
        actions: ["Next Step"],
      })) as any;

      expect(calloutRes.displayed).toBe(true);
    });
  });

  describe("Terminal Execution Tools", () => {
    it("runs command in terminal and lists terminals", async () => {
      const termRes = (await terminal.runCommand({
        command: "npm test",
        name: "A2G Tutorial",
      })) as any;

      expect(termRes.sent).toBe(true);
      expect(termRes.command).toBe("npm test");

      const listRes = (await terminal.listTerminals()) as any;
      expect(listRes.terminals.length).toBeGreaterThan(0);
      expect(listRes.terminals[0].name).toBe("A2G Tutorial");
    });
  });
});
