export class MockUri {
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

export class MockPosition {
  constructor(readonly line: number, readonly character: number) {}
}

export class MockRange {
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

export class MockSelection extends MockRange {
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

export const FileType = {
  Unknown: 0,
  File: 1,
  Directory: 2,
  SymbolicLink: 64,
};

export const ViewColumn = {
  One: 1,
  Two: 2,
  Three: 3,
};

export const TextEditorRevealType = {
  Default: 0,
  InCenter: 1,
  InCenterIfOutsideViewport: 2,
  AtTop: 3,
};

export const OverviewRulerLane = {
  Left: 1,
  Center: 2,
  Right: 4,
  Full: 7,
};

export class MockWorkspaceEdit {
  readonly edits: Array<{ uri: MockUri; range?: MockRange; newText: string }> = [];

  replace(uri: MockUri, range: MockRange, newText: string): void {
    this.edits.push({ uri, range, newText });
  }
}

export function createMockVsCode() {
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

  const mockVsCode = {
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
          save: async () => true,
        };
      },
      applyEdit: async (edit: MockWorkspaceEdit): Promise<boolean> => {
        for (const e of edit.edits) {
          const docRaw = files.get(e.uri.path) ?? new Uint8Array();
          let text = Buffer.from(docRaw).toString("utf8");
          if (e.range) {
            text = e.newText; // mock simple replacement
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

  return mockVsCode;
}
