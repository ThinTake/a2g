import { describe, it, expect, vi } from "vitest";
import { TauriBridge } from "./tauri.js";

describe("TauriBridge", () => {
  it("registers tools and communicates over simulated Tauri IPC", async () => {
    const invokedCommands: Array<{ cmd: string; args?: Record<string, unknown> | undefined }> = [];
    const eventListeners = new Map<string, (ev: { payload: unknown }) => void>();

    const fakeInvoke = vi.fn(async (cmd: string, args?: Record<string, unknown> | undefined) => {
      invokedCommands.push({ cmd, args });
      return { ok: true };
    });

    const fakeListen = vi.fn(async (event: string, handler: (ev: { payload: unknown }) => void) => {
      eventListeners.set(event, handler);
      return () => {
        eventListeners.delete(event);
      };
    });

    const bridge = new TauriBridge({ invoke: fakeInvoke, listen: fakeListen });
    await bridge.init();

    expect(fakeListen).toHaveBeenCalledWith("agentbus://invoke-tool", expect.any(Function));
    expect(fakeListen).toHaveBeenCalledWith("agentbus://undo-tool", expect.any(Function));

    let executedText = "";
    bridge.registerTool(
      "editor.set_text",
      async (args) => {
        const text = (args as { text: string }).text;
        executedText = text;
        return { data: { success: true }, undo: () => { executedText = "undone"; } };
      },
      { tier: "mutate", visualMode: "fast" },
    );

    expect(fakeInvoke).toHaveBeenCalledWith(
      "plugin:agentbus|register_webview_tools",
      expect.objectContaining({
        tools: [
          expect.objectContaining({
            name: "editor.set_text",
            tier: "mutate",
            defaultVisualMode: "fast",
          }),
        ],
      }),
    );

    // Simulate agentbus://invoke-tool event from Rust backend
    const invokeHandler = eventListeners.get("agentbus://invoke-tool");
    expect(invokeHandler).toBeDefined();

    await invokeHandler!({
      payload: {
        requestId: "req-1",
        target: "editor.set_text",
        arguments: { text: "Hello AgentBus" },
        visualMode: "fast",
      },
    });

    expect(executedText).toBe("Hello AgentBus");
    expect(fakeInvoke).toHaveBeenCalledWith("plugin:agentbus|complete_tool_invoke", {
      requestId: "req-1",
      data: { success: true },
      undoAvailable: true,
    });

    // Simulate agentbus://undo-tool event
    const undoHandler = eventListeners.get("agentbus://undo-tool");
    expect(undoHandler).toBeDefined();

    await undoHandler!({ payload: { toolName: "editor.set_text" } });
    expect(executedText).toBe("undone");

    // Simulate agentbus://locate-ui event (§11.1, v0.3.0)
    const locateHandler = eventListeners.get("agentbus://locate-ui");
    expect(locateHandler).toBeDefined();
    await locateHandler!({
      payload: {
        requestId: "loc-1",
        target: "a2g://tauri.demo/main/tools/editor.set_text",
        scrollIntoView: false,
      },
    });
    expect(fakeInvoke).toHaveBeenCalledWith(
      "plugin:agentbus|complete_ui_locate",
      expect.objectContaining({
        requestId: "loc-1",
        result: expect.objectContaining({ targetRect: null, reason: "no_visual_target" }),
      }),
    );

    bridge.destroy();
  });
});
