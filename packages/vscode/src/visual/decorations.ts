import * as vscode from "vscode";

export interface HighlightOptions {
  message?: string;
  style?: "spotlight" | "diff_add" | "diff_remove" | "note";
  durationMs?: number;
}

interface ActiveHighlight {
  id: string;
  editor: vscode.TextEditor;
  decorationType: vscode.TextEditorDecorationType;
  timer?: ReturnType<typeof setTimeout>;
}

let instance: TutorialDecorationManager | null = null;

export function getTutorialDecorationManager(): TutorialDecorationManager {
  if (!instance) {
    instance = new TutorialDecorationManager();
  }
  return instance;
}

export class TutorialDecorationManager {
  private active = new Map<string, ActiveHighlight>();
  private idCounter = 1;

  applyHighlight(editor: vscode.TextEditor, range: vscode.Range, options?: HighlightOptions): string {
    const id = `hl-${this.idCounter++}`;
    const style = options?.style ?? "spotlight";

    let backgroundColor = "rgba(255, 215, 0, 0.15)";
    let border = "1px solid rgba(255, 215, 0, 0.8)";

    if (style === "diff_add") {
      backgroundColor = "rgba(46, 160, 67, 0.2)";
      border = "1px solid rgba(46, 160, 67, 0.8)";
    } else if (style === "diff_remove") {
      backgroundColor = "rgba(248, 81, 73, 0.2)";
      border = "1px solid rgba(248, 81, 73, 0.8)";
    } else if (style === "note") {
      backgroundColor = "rgba(88, 166, 255, 0.15)";
      border = "1px solid rgba(88, 166, 255, 0.8)";
    }

    const decorationType = vscode.window.createTextEditorDecorationType({
      backgroundColor,
      border,
      borderRadius: "3px",
      isWholeLine: false,
      overviewRulerColor: style === "spotlight" ? "gold" : "blue",
      overviewRulerLane: vscode.OverviewRulerLane.Right,
    });

    const decorationOptions: vscode.DecorationOptions = {
      range,
      ...(options?.message ? { hoverMessage: `**[Tutorial]** ${options.message}` } : {}),
    };

    editor.setDecorations(decorationType, [decorationOptions]);

    let timer: ReturnType<typeof setTimeout> | undefined;
    if (options?.durationMs && options.durationMs > 0) {
      timer = setTimeout(() => {
        this.clear(id);
      }, options.durationMs);
    }

    this.active.set(id, {
      id,
      editor,
      decorationType,
      ...(timer ? { timer } : {}),
    });

    return id;
  }

  clear(id?: string): number {
    if (id) {
      const h = this.active.get(id);
      if (h) {
        if (h.timer) clearTimeout(h.timer);
        h.decorationType.dispose();
        this.active.delete(id);
        return 1;
      }
      return 0;
    }

    const count = this.active.size;
    for (const h of this.active.values()) {
      if (h.timer) clearTimeout(h.timer);
      h.decorationType.dispose();
    }
    this.active.clear();
    return count;
  }

  dispose(): void {
    this.clear();
  }
}
