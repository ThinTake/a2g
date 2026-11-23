import { describe, expect, it } from "vitest";
import { showConfirmPopover, showUndoToast } from "./overlay.js";

describe("overlay", () => {
  it("creates singleton root + confirm approve/reject", async () => {
    const c = showConfirmPopover(null, "preview");
    expect(document.getElementById("agentbus-visual-root")).not.toBeNull();
    c.clickApprove();
    await expect(c.promise).resolves.toBe(true);

    const c2 = showConfirmPopover(null, "preview2");
    c2.clickReject();
    await expect(c2.promise).resolves.toBe(false);
  });

  it("undo toast click runs callback once", async () => {
    let n = 0;
    const t = showUndoToast(() => void n++, 50);
    t.clickUndo();
    expect(n).toBe(1);
  });
});
