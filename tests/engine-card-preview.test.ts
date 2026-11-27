import assert from "node:assert/strict";
import test from "node:test";
import { Window } from "happy-dom";
import { openCardPreview } from "../src/making/engine-card-preview.ts";
import type { CardDraft, EngineLibrary } from "../src/making/engine-api.ts";
import type { InvokeFn } from "../src/project-api.ts";

test("central preview cancels without IPC, retains edits, then confirms creation only once", async () => {
  const window = new Window(); const before = globalThis.document;
  Object.assign(globalThis, { document: window.document });
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  const draft: CardDraft = { slot_type: "posture", name: "候选", body: "正文" };
  const library: EngineLibrary = { cards: [], presets: [], active_preset_id: null, warnings: [] };
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => { calls.push({ cmd, args }); throw Error("确认意图冲突"); };
  try {
    let dialog = openCardPreview({ conversationId: "pending-1", draft, baseline: null, library, call, onSaved: () => assert.fail("must not save") });
    const name = dialog.querySelector<HTMLInputElement>('input')!; name.value = "亲手修改";
    name.dispatchEvent(new window.Event("input") as unknown as Event);
    dialog.close(); assert.equal(draft.name, "亲手修改"); assert.equal(calls.length, 0);
    dialog = openCardPreview({ conversationId: "pending-1", draft, baseline: null, library, call, onSaved: () => assert.fail("must not save") });
    const save = dialog.querySelector<HTMLButtonElement>('[data-confirm-card]')!; save.click(); save.click();
    await new Promise(resolve => setTimeout(resolve, 0));
    assert.equal(calls.length, 1); assert.equal(calls[0].cmd, "card_confirm_creation");
    assert.deepEqual(calls[0].args, { conversationId: "pending-1", draft });
    assert.match(dialog.textContent!, /确认意图冲突/); assert.equal(dialog.open, true);
    assert.equal(dialog.querySelectorAll('[data-draft-field="use_when"]').length, 0);
  } finally { Object.assign(globalThis, { document: before }); await window.happyDOM.close(); }
});
