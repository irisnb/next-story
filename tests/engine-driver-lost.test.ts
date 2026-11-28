import test from "node:test";
import assert from "node:assert/strict";
import { Window } from "happy-dom";
import { setupCardConversations } from "../src/making/engine-conversation.ts";
import type { InvokeFn, ListenFn } from "../src/project-api.ts";

for (const delayed of [false, true]) {
  test(`driver lost invalidates hidden and visible dock sessions, late startup=${delayed}`, async () => {
    const w = new Window();
    const previous = globalThis.document;
    Object.assign(globalThis, { document: w.document });
    const handlers = new Map<string, (e: { payload: unknown }) => void>();
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    let n = 0, starts = 0;
    let release: ((v: unknown) => void) | undefined;
    const candidate = { draft: { slot_type: "posture", name: "保留候选", body: "候选正文" }, baseline: null };
    const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
      calls.push({ cmd, args: structuredClone(args) });
      if (cmd === "making_creation_begin") return { id: `s${++n}`, card_id: null, slot_type: "posture", title: "会话", created_at: "", updated_at: "", candidate, turns: [{ role: "user", text: "旧历史", status: "success" }] } as T;
      if (cmd === "making_card_session_start") {
        starts++;
        if (delayed && starts === 2) return new Promise<unknown>(r => { release = r; }) as Promise<T>;
        return { session_id: `driver${starts}`, opening: null, opening_reply: null, opening_error: null } as T;
      }
      if (cmd === "making_card_conversation_save") return { state: "saved" } as T;
      if (cmd === "making_card_message_send") return { request_id: args!.requestId } as T;
      return {} as T;
    };
    const listen: ListenFn = async (name, h) => {
      handlers.set(name, h as (e: { payload: unknown }) => void);
      return () => {};
    };
    const ui = setupCardConversations({
      call,
      listen,
      confirm: async () => true,
      library: () => null,
      onDraftReady: () => {},
      onStateChange: () => {},
    });
    const dock = document.createElement("aside");
    document.body.append(dock);
    const tick = async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); };
    const input = (text: string) => {
      const el = dock.querySelector<HTMLTextAreaElement>("[data-assist-input]")!;
      el.value = text;
      el.dispatchEvent(new w.Event("input") as unknown as Event);
    };
    const send = async () => {
      dock.querySelector<HTMLButtonElement>("[data-assist-chat]")!.click();
      await tick();
    };
    try {
      const r1 = await ui.beginPendingSession("posture");
      ui.mountDock(dock, "assist", r1, () => null, () => {});
      input("第一场问题");
      await send();
      const old = calls.find(c => c.cmd === "making_card_message_send")!.args!;
      handlers.get("making-message-event")!({ payload: { session_id: old.sessionId, message_id: old.requestId, seq: 0, text: "已完成片段" } });

      const r2 = await ui.beginPendingSession("posture");
      ui.mountDock(dock, "assist", r2, () => null, () => {});
      input("第二场问题");
      await send();
      input("未发送输入");

      assert.ok(handlers.has("ai-driver-lost"), "must subscribe before startup");
      handlers.get("ai-driver-lost")!({ payload: null });
      await tick();

      assert.equal(dock.querySelector<HTMLButtonElement>("[data-assist-chat]")!.disabled, false);
      assert.equal(dock.querySelector<HTMLTextAreaElement>("[data-assist-input]")!.value, "未发送输入");
      assert.equal(starts, 2);

      handlers.get("making-card-message-event")!({ payload: { session_id: old.sessionId, request_id: old.requestId, type: "done", text: "迟到正文", candidate: null, sent_confirmed: true } });
      await send();
      assert.equal(starts, 3);
      if (release) {
        release({ session_id: "stale-driver", opening: "迟到开场", opening_reply: "迟到回应", opening_error: null });
        await tick();
      }
      assert.doesNotMatch(dock.querySelector("[data-dock-turns]")!.textContent!, /迟到/);
      assert.equal(dock.querySelector<HTMLButtonElement>("[data-assist-chat]")!.disabled, true, "old startup cannot unlock newer round");

      ui.mountDock(dock, "assist", r1, () => null, () => {});
      input("恢复隐藏会话");
      await send();
      assert.equal(starts, 4);

      const saves = calls.filter(c => c.cmd === "making_card_conversation_save");
      assert.ok(saves.some(c => JSON.stringify(c.args!.turns).includes("failed")));
      assert.ok(saves.some(c => JSON.stringify(c.args!.turns).includes("已完成片段")));
      assert.ok(saves.every(c => JSON.stringify(c.args!.candidate) === JSON.stringify(candidate)));
      assert.ok(!calls.some(c => c.cmd === "making_card_message_send" && c.args!.sessionId === "stale-driver"));
    } finally {
      Object.assign(globalThis, { document: previous });
      await w.happyDOM.close();
    }
  });
}
