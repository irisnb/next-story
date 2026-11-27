import test from "node:test";
import assert from "node:assert/strict";
import { Window } from "happy-dom";
import { setupCardConversations } from "../src/making/engine-conversation.ts";
import type { InvokeFn, ListenFn } from "../src/project-api.ts";

for (const scenario of ['fresh', 'trial-only', 'opening-error', 'archive-error', 'existing'] as const) test(`first requirement is consumed once: ${scenario}`, async () => {
  const window = new Window(); const before = globalThis.document; Object.assign(globalThis, { document: window.document });
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  const oldTurns = scenario === 'existing' ? [{ role: 'user', text: '原有记录', status: 'success', kind: 'chat' }] : scenario === 'trial-only' ? ['user', 'assistant'].map(role => ({ role, text: '试问记录', status: 'success', kind: 'trial' })) : [];
  const record = { id: 'one', card_id: null, slot_type: 'posture', title: '标题不是需求', turns: oldTurns };
  let release!: (value: unknown) => void;
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
    calls.push({ cmd, args: structuredClone(args) });
    if (cmd === 'making_creation_begin' || cmd === 'making_card_conversation_load') return structuredClone(record) as T;
    if (cmd === 'making_card_conversation_list') return { records: [record], warnings: [] } as T;
    if (cmd === 'making_card_session_start') return new Promise<unknown>(resolve => { release = resolve; }) as Promise<T>;
    if (cmd === 'making_card_conversation_save') {
      if (scenario === 'archive-error' && JSON.stringify(args!.turns).includes('开场用户需求')) throw Error('落盘失败');
      return { state: 'saved' } as T;
    }
    if (cmd === 'making_card_message_send') return { request_id: args!.requestId } as T;
    throw Error(cmd);
  };
  const tick = async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); };
  const dialog = (_title: string, body: string) => { const d = document.createElement('dialog'); d.innerHTML = `<div class="engine-dialog-body">${body}</div>`; document.body.append(d); d.showModal(); return d; };
  const ui = setupCardConversations({ call, listen: async () => () => {}, dialog, confirm: async () => true, library: () => null, saved: async () => {} });
  try {
    if (scenario === 'existing') { await ui.browse({ kind: 'pending' }); document.querySelector<HTMLButtonElement>('.engine-session-row button')!.click(); await tick(); }
    else await ui.create('posture');
    const input = document.querySelector('textarea')!; input.value = '首次真实需求'; input.dispatchEvent(new window.Event('input') as unknown as Event);
    document.querySelector<HTMLButtonElement>('[data-chat]')!.click(); await tick();
    const start = calls.find(c => c.cmd === 'making_card_session_start')!;
    assert.equal(start.args!.requirement, '首次真实需求');
    // Typing while startup waits must not replace the frozen submission or be cleared.
    input.value = '下一条未发送'; input.dispatchEvent(new window.Event('input') as unknown as Event);
    release({ session_id: 'driver', opening: scenario === 'existing' ? null : '开场用户需求：首次真实需求', opening_reply: scenario === 'existing' || scenario === 'opening-error' ? null : '真实开场回复', opening_error: scenario === 'opening-error' ? '附言失败' : null }); await tick();
    assert.equal(input.value, '下一条未发送');
    const sends = calls.filter(c => c.cmd === 'making_card_message_send');
    assert.equal(sends.length, scenario === 'existing' ? 1 : 0);
    if (scenario === 'existing') { assert.equal(sends[0].args!.text, '首次真实需求'); const saves = calls.filter(c => c.cmd === 'making_card_conversation_save'); assert.deepEqual((saves[saves.length - 1].args!.turns as unknown[])[0], oldTurns[0]); }
    else { assert.match(document.querySelector('[data-turns]')!.textContent!, /开场用户需求：首次真实需求/); }
  } finally { Object.assign(globalThis, { document: before }); await window.happyDOM.close(); }
});

test("real command contract: chat cannot replace draft, cancel and switched sessions reject late messages", async () => {
  const window = new Window(); const before = globalThis.document; Object.assign(globalThis, { document: window.document });
  const handlers = new Map<string, (event: { payload: unknown }) => void>();
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  let count = 0;
  const tick = async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); };
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
    calls.push({ cmd, args });
    if (cmd === 'making_creation_begin') return { id: `c${++count}`, card_id: null, title: '测试', slot_type: 'posture', turns: [] } as T;
    if (cmd === 'making_card_session_start') return { session_id: args!.conversationId, opening: args!.requirement === undefined ? null : '开场材料', opening_reply: args!.requirement === undefined ? null : '开场回应', opening_error: null } as T;
    if (cmd === 'making_card_conversation_save') return { state: 'saved' } as T;
    if (cmd === 'engine_library_read') return { cards: [], presets: [], active_preset_id: null, warnings: [] } as T;
    if (cmd === 'card_confirm_creation') return { id: 'saved-card', slot_type: 'posture', name: '第一候选', body: '第一候选', created_at: '', updated_at: '' } as T;
    if (cmd === 'making_card_conversation_list') return { records: [{ id: 'c1', title: '已归属会话' }], warnings: [] } as T;
    return {} as T;
  };
  const listen: ListenFn = async (name, handler) => { handlers.set(name, handler as (event: { payload: unknown }) => void); return () => {}; };
  const dialog = (title: string, body: string) => { const d = document.createElement('dialog'); d.innerHTML = `<header>${title}</header><div class="engine-dialog-body">${body}</div>`; document.body.append(d); d.addEventListener('close', () => d.remove()); d.showModal(); return d; };
  const ui = setupCardConversations({ call, listen, dialog, confirm: async () => true, library: () => null, saved: async () => {} });
  const click = (selector: string) => (document.querySelector(selector) as HTMLButtonElement).click();
  const send = async (draft: boolean) => { const input = document.querySelector('textarea')!; input.value = '用户需求'; input.dispatchEvent(new window.Event('input') as unknown as Event); click(draft ? '[data-draft]' : '[data-chat]'); await tick(); const sends = calls.filter(c => c.cmd === 'making_card_message_send'); return sends[sends.length - 1].args!; };
  const done = async (args: Record<string, unknown>, body: string) => { handlers.get('making-card-message-event')!({ payload: { session_id: args.sessionId, request_id: args.requestId, type: 'done', text: body, candidate: { slot_type: 'posture', name: body, body }, sent_confirmed: true } }); await tick(); };
  try {
    await ui.create('posture'); const first = await send(true); await done(first, '第一候选');
    assert.equal(first.text, ''); assert.equal(first.mode, 'draft');
    assert.equal(calls.find(c => c.cmd === 'making_card_session_start')!.args!.requirement, '用户需求');
    assert.ok(calls.some(c => c.cmd === 'making_card_conversation_save' && JSON.stringify(c.args?.candidate) === JSON.stringify({ draft: { slot_type: 'posture', name: '第一候选', body: '第一候选' }, baseline: null })));
    const chat = await send(false); await done(chat, '聊天伪候选');
    click('[data-preview]'); await tick(); assert.equal(document.querySelector<HTMLInputElement>('[data-draft-field=name]')!.value, '第一候选');
    document.querySelector<HTMLDialogElement>('.engine-card-preview')!.close(); await tick();
    assert.equal(document.activeElement?.hasAttribute('data-preview'), true);
    const cancelled = await send(true); click('[data-cancel]'); await tick(); await done(cancelled, '取消的候选');
    click('[data-preview]'); await tick(); assert.equal(document.querySelector<HTMLInputElement>('[data-draft-field=name]')!.value, '第一候选'); document.querySelector<HTMLDialogElement>('.engine-card-preview')!.close();
    const late = await send(false); await ui.create('posture'); await done(late, '旧会话迟到回复');
    assert.doesNotMatch(document.querySelector('[data-turns]')!.textContent!, /旧会话迟到回复/);
    assert.ok(calls.some(c => c.cmd === 'making_card_conversation_save' && c.args?.conversationId === 'c1' && JSON.stringify(c.args.turns).includes('旧会话迟到回复')));
    await ui.browse({ kind: 'pending' });
    (Array.from(document.querySelectorAll('button')).find(b => b.textContent === '已归属会话') as HTMLButtonElement).click(); await tick();
    click('[data-preview]'); await tick(); click('[data-confirm-card]'); await tick();
    await ui.browse({ kind: 'card', card_id: 'saved-card' });
    (Array.from(document.querySelectorAll('button')).find(b => b.textContent === '已归属会话') as HTMLButtonElement).click(); await tick();
    const rebound = await send(false); await done(rebound, '归属后的回复');
    const saves = calls.filter(c => c.cmd === 'making_card_conversation_save');
    assert.deepEqual(saves[saves.length - 1].args?.owner, { kind: 'card', card_id: 'saved-card' });
    assert.equal(saves[saves.length - 1].args?.candidate, null);
  } finally { Object.assign(globalThis, { document: before }); await window.happyDOM.close(); }
});

test("reopened candidate retains original baseline, edits persist separately from turns, conflict preserves candidate", async () => {
  const window = new Window(); const before = globalThis.document; Object.assign(globalThis, { document: window.document });
  const baseline = { id: 'card', slot_type: 'posture' as const, name: '原卡', body: '起草时原文', created_at: '', updated_at: 'old' };
  const latest = { ...baseline, body: '他处新原文', updated_at: 'new' };
  let archive = { id: 'session', card_id: 'card', slot_type: 'posture' as const, title: '待续', created_at: '', updated_at: '', turns: [], candidate: { draft: { slot_type: 'posture' as const, name: '候选', body: '候选正文' }, baseline } };
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  const library = { cards: [latest], presets: [], active_preset_id: null, warnings: [] };
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
    calls.push({ cmd, args });
    if (cmd === 'making_card_conversation_list') return { records: [archive], warnings: [] } as T;
    if (cmd === 'making_card_conversation_load') return structuredClone(archive) as T;
    if (cmd === 'engine_library_read') return library as T;
    if (cmd === 'making_card_conversation_save') { archive = { ...archive, candidate: structuredClone(args!.candidate) as typeof archive.candidate }; return { state: 'saved' } as T; }
    if (cmd === 'card_save') throw Error('基线冲突');
    throw Error(cmd);
  };
  const tick = async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); };
  const dialog = (_title: string, body: string) => { const d = document.createElement('dialog'); d.innerHTML = `<div class="engine-dialog-body">${body}</div>`; document.body.append(d); d.addEventListener('close', () => d.remove()); d.showModal(); return d; };
  const mount = () => setupCardConversations({ call, dialog, confirm: async () => true, library: () => library, saved: async () => {} });
  const reopen = async () => { await mount().browse({ kind: 'card', card_id: 'card' }); document.querySelector<HTMLButtonElement>('.engine-session-row button')!.click(); await tick(); document.querySelector<HTMLButtonElement>('[data-preview]')!.click(); await tick(); };
  try {
    await reopen();
    const input = document.querySelector<HTMLInputElement>('[data-draft-field=name]')!; input.value = '编辑后候选'; input.dispatchEvent(new window.Event('input') as unknown as Event); await tick();
    assert.equal(archive.candidate.draft.name, '编辑后候选'); assert.deepEqual(archive.candidate.baseline, baseline);
    document.querySelector<HTMLDialogElement>('.engine-card-preview')!.close(); document.querySelector<HTMLDialogElement>('.engine-conversation')!.close();
    await reopen(); assert.equal(document.querySelector<HTMLInputElement>('[data-draft-field=name]')!.value, '编辑后候选');
    document.querySelector<HTMLButtonElement>('[data-confirm-card]')!.click(); await tick();
    assert.deepEqual(calls.find(c => c.cmd === 'card_save')!.args!.baseline, baseline);
    assert.match(document.querySelector('.engine-card-preview')!.textContent!, /基线冲突/);
    assert.equal(archive.candidate.draft.name, '编辑后候选');
    assert.ok(calls.filter(c => c.cmd === 'making_card_conversation_save').every(c => JSON.stringify(c.args!.turns) === '[]'));
    assert.ok(!calls.some(c => c.cmd === 'making_card_message_send'));
  } finally { Object.assign(globalThis, { document: before }); await window.happyDOM.close(); }
});
