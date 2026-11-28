import test from "node:test";
import assert from "node:assert/strict";
import { Window } from "happy-dom";
import { setupCardConversations } from "../src/making/engine-conversation.ts";
import type { CardDraft } from "../src/making/engine-api.ts";
import type { InvokeFn, ListenFn } from "../src/project-api.ts";

for (const scenario of ["fresh", "trial-only", "opening-error", "archive-error", "existing"] as const) {
  test(`first requirement is consumed once in assist dock: ${scenario}`, async () => {
    const window = new Window();
    const before = globalThis.document;
    Object.assign(globalThis, { document: window.document });
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const oldTurns =
      scenario === "existing"
        ? [{ role: "user", text: "原有记录", status: "success", kind: "chat" }]
        : scenario === "trial-only"
          ? ["user", "assistant"].map(role => ({ role, text: "试问记录", status: "success", kind: "trial" }))
          : [];
    const record = { id: "one", card_id: null, slot_type: "posture" as const, title: "标题不是需求", created_at: "", updated_at: "", turns: oldTurns };
    let release!: (value: unknown) => void;
    const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
      calls.push({ cmd, args: structuredClone(args) });
      if (cmd === "making_creation_begin" || cmd === "making_card_conversation_load") return structuredClone(record) as T;
      if (cmd === "making_card_session_start") return new Promise<unknown>(resolve => { release = resolve; }) as Promise<T>;
      if (cmd === "making_card_conversation_save") {
        if (scenario === "archive-error" && JSON.stringify(args!.turns).includes("开场用户需求")) throw Error("落盘失败");
        return { state: "saved" } as T;
      }
      if (cmd === "making_card_message_send") return { request_id: args!.requestId } as T;
      throw Error(cmd);
    };
    const tick = async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); };
    const ui = setupCardConversations({
      call,
      listen: async () => () => {},
      confirm: async () => true,
      library: () => null,
      onDraftReady: () => {},
      onStateChange: () => {},
    });
    const dock = document.createElement("aside");
    document.body.append(dock);
    try {
      const rt = scenario === "existing" ? await ui.loadSession({ kind: "pending" }, "one") : await ui.beginPendingSession("posture");
      ui.mountDock(dock, "assist", rt, () => null, () => {});
      const input = dock.querySelector<HTMLTextAreaElement>("[data-assist-input]")!;
      input.value = "首次真实需求";
      input.dispatchEvent(new window.Event("input") as unknown as Event);
      dock.querySelector<HTMLButtonElement>("[data-assist-chat]")!.click();
      await tick();

      const start = calls.find(c => c.cmd === "making_card_session_start")!;
      assert.equal(start.args!.requirement, "首次真实需求");
      input.value = "下一条未发送";
      input.dispatchEvent(new window.Event("input") as unknown as Event);
      release({
        session_id: "driver",
        opening: scenario === "existing" ? null : "开场用户需求：首次真实需求",
        opening_reply: scenario === "existing" || scenario === "opening-error" ? null : "真实开场回复",
        opening_error: scenario === "opening-error" ? "附言失败" : null,
      });
      await tick();
      assert.equal(input.value, "下一条未发送");
      const sends = calls.filter(c => c.cmd === "making_card_message_send");
      assert.equal(sends.length, scenario === "existing" ? 1 : 0);
      if (scenario === "existing") {
        assert.equal(sends[0].args!.text, "首次真实需求");
      } else {
        assert.match(dock.querySelector("[data-dock-turns]")!.textContent!, /开场用户需求：首次真实需求/);
      }
    } finally {
      Object.assign(globalThis, { document: before });
      await window.happyDOM.close();
    }
  });
}

test("assist dock: chat cannot replace draft, draft syncs via onDraftReady, cancel rejects late candidate", async () => {
  const window = new Window();
  const before = globalThis.document;
  Object.assign(globalThis, { document: window.document });
  const handlers = new Map<string, (event: { payload: unknown }) => void>();
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  const drafts: CardDraft[] = [];
  let count = 0;
  const tick = async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); };
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
    calls.push({ cmd, args });
    if (cmd === "making_creation_begin") return { id: `c${++count}`, card_id: null, title: "测试", slot_type: "posture", created_at: "", updated_at: "", turns: [] } as T;
    if (cmd === "making_card_session_start") return { session_id: args!.conversationId, opening: "开场材料", opening_reply: "开场回应", opening_error: null } as T;
    if (cmd === "making_card_conversation_save") return { state: "saved" } as T;
    if (cmd === "making_card_message_send") return { request_id: args!.requestId } as T;
    if (cmd === "making_card_message_cancel") return undefined as T;
    return {} as T;
  };
  const listen: ListenFn = async (name, handler) => {
    handlers.set(name, handler as (event: { payload: unknown }) => void);
    return () => {};
  };
  const ui = setupCardConversations({
    call,
    listen,
    confirm: async () => true,
    library: () => null,
    onDraftReady: d => { drafts.push(d); },
    onStateChange: () => {},
  });
  const dock = document.createElement("aside");
  document.body.append(dock);
  const send = async (draft: boolean) => {
    const input = dock.querySelector<HTMLTextAreaElement>("[data-assist-input]")!;
    input.value = "用户需求";
    input.dispatchEvent(new window.Event("input") as unknown as Event);
    dock.querySelector<HTMLButtonElement>(draft ? "[data-assist-draft]" : "[data-assist-chat]")!.click();
    await tick();
    const sends = calls.filter(c => c.cmd === "making_card_message_send");
    return sends[sends.length - 1].args!;
  };
  const done = async (args: Record<string, unknown>, body: string) => {
    handlers.get("making-card-message-event")!({
      payload: { session_id: args.sessionId, request_id: args.requestId, type: "done", text: body, candidate: { slot_type: "posture", name: body, body }, sent_confirmed: true },
    });
    await tick();
  };
  try {
    const rt = await ui.beginPendingSession("posture");
    ui.mountDock(dock, "assist", rt, () => null, () => {});
    const first = await send(true);
    await done(first, "第一候选");
    assert.equal(drafts.length, 1);
    assert.equal(drafts[0].name, "第一候选");

    // Plain chat must NOT overwrite draft
    const chat = await send(false);
    await done(chat, "聊天伪候选");
    assert.equal(drafts.length, 1);
    assert.equal(rt.draft?.name, "第一候选");

    // Cancelled draft must NOT overwrite draft
    const cancelled = await send(true);
    dock.querySelector<HTMLButtonElement>("[data-assist-cancel]")!.click();
    await tick();
    await done(cancelled, "取消的候选");
    assert.equal(drafts.length, 1);
    assert.equal(rt.draft?.name, "第一候选");
  } finally {
    Object.assign(globalThis, { document: before });
    await window.happyDOM.close();
  }
});
