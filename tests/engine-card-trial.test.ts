import test from "node:test";
import assert from "node:assert/strict";
import { Window } from "happy-dom";
import { setupCardConversations } from "../src/making/engine-conversation.ts";
import type { InvokeFn, ListenFn } from "../src/project-api.ts";

test("trial dock displays focus title, blocks send without focus, streams deltas, cancels and reloads archive", async () => {
  const w = new Window();
  const before = globalThis.document;
  Object.assign(globalThis, { document: w.document });
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  const handlers = new Map<string, (e: { payload: unknown }) => void>();
  const focus = { project_path: "project", document_id: "focus", document_version: "hash", snapshot: "PRIVATE_SNAPSHOT" };
  let available = false;
  const card = { id: "card", slot_type: "posture" as const, name: "卡", body: "正文", created_at: "", updated_at: "" };
  const record = { id: "conversation", card_id: "card", slot_type: "posture" as const, title: "会话", created_at: "", updated_at: "", turns: [] as unknown[] };
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
    calls.push({ cmd, args: structuredClone(args) });
    if (cmd === "making_card_conversation_list") return { records: [], warnings: [] } as T;
    if (cmd === "making_card_conversation_create" || cmd === "making_card_conversation_load") return structuredClone(record) as T;
    if (cmd === "making_card_conversation_save") return { state: "saved" } as T;
    if (cmd === "trial_card_list") return { records: [], warnings: [] } as T;
    if (cmd === "trial_card_start") return { request_id: args!.requestId } as T;
    if (cmd === "trial_card_cancel") return undefined as T;
    throw Error(cmd);
  };
  const listen: ListenFn = async (name, handler) => {
    handlers.set(name, handler as (e: { payload: unknown }) => void);
    return () => {};
  };
  const ui = setupCardConversations({
    call,
    listen,
    confirm: async () => true,
    library: () => ({ cards: [card], presets: [], active_preset_id: null, warnings: [] }),
    trialFocus: () => (available ? focus : null),
    trialFocusTitle: () => (available ? "第三场 · 车站告别" : null),
    onDraftReady: () => {},
    onStateChange: () => {},
  });
  const tick = async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); };
  const dock = document.createElement("aside");
  document.body.append(dock);
  try {
    const rt = await ui.ensureCardRuntime(card);
    ui.mountDock(dock, "trial", rt, () => null, () => {});
    assert.equal(dock.querySelector(".engine-dock-title")!.textContent, "试问");
    assert.match(dock.querySelector("[data-trial-focus-bar]")!.textContent!, /没有关注文档/);
    assert.equal(dock.querySelector<HTMLButtonElement>("[data-trial-send]")!.disabled, true);

    available = true;
    ui.paintDock();
    assert.match(dock.querySelector("[data-trial-focus-bar]")!.textContent!, /第三场 · 车站告别/);
    const ta = dock.querySelector<HTMLTextAreaElement>("[data-trial-input]")!;
    ta.value = "我核对的问题";
    ta.dispatchEvent(new w.Event("input") as unknown as Event);
    dock.querySelector<HTMLButtonElement>("[data-trial-send]")!.click();
    await tick();

    const start = calls.find(c => c.cmd === "trial_card_start")!.args!;
    assert.deepEqual(start.focus, focus);
    assert.equal(start.question, "我核对的问题");
    assert.equal(start.draft, null);

    const emit = (payload: unknown) => handlers.get("trial-card-message-event")!({ payload });
    emit({ type: "delta", conversation_id: "other", request_id: start.requestId, seq: 0, text: "串线" });
    assert.doesNotMatch(dock.querySelector("[data-dock-turns]")!.textContent!, /串线/);
    emit({ type: "delta", conversation_id: "conversation", request_id: start.requestId, seq: 0, text: "增量" });
    assert.match(dock.querySelector("[data-dock-turns]")!.textContent!, /增量/);

    dock.querySelector<HTMLButtonElement>("[data-trial-cancel]")!.click();
    await tick();
    assert.deepEqual(calls.find(c => c.cmd === "trial_card_cancel")!.args, { conversationId: "conversation", requestId: start.requestId });

    record.turns = [
      { kind: "trial", role: "user", text: "我核对的问题", status: "success" },
      { kind: "trial", role: "assistant", text: "正式回复", status: "success" },
    ];
    emit({ type: "done", conversation_id: "conversation", request_id: start.requestId, text: "正式回复", sent_confirmed: true });
    await tick();
    assert.match(dock.querySelector("[data-dock-turns]")!.textContent!, /正式回复/);
    assert.ok(calls.some(c => c.cmd === "making_card_conversation_load"));
    assert.ok(calls.filter(c => c.cmd === "making_card_conversation_save").every(c => !JSON.stringify(c.args).includes("PRIVATE_SNAPSHOT")));
  } finally {
    Object.assign(globalThis, { document: before });
    await w.happyDOM.close();
  }
});
