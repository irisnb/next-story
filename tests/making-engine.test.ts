import assert from "node:assert/strict";
import test from "node:test";
import { Window } from "happy-dom";
import type { MakingDom } from "../src/dom.ts";
import type { InvokeFn } from "../src/project-api.ts";
import { setupEnginePage } from "../src/making/engine-page.ts";
import { engineApi, type EngineLibrary } from "../src/making/engine-api.ts";

const library: EngineLibrary = { cards: [{ id: "card-1", name: "共享卡", slot_type: "requirement", body: "当前原文", use_when: "适用", avoid_when: "", created_at: "2026-01-01", updated_at: "2026-01-02" }], presets: [{ id: "p1", name: "预设甲", card_ids: ["card-1"] }, { id: "p2", name: "预设乙", card_ids: ["card-1"] }], active_preset_id: "p1", warnings: [] };
const tick = async () => { for (let i = 0; i < 8; i++) await new Promise(r => setTimeout(r, 0)); };
function mount(call: InvokeFn, confirm: (text: string) => Promise<boolean> = async () => true) {
  const window = new Window();
  const old = globalThis.document;
  Object.assign(globalThis, { document: window.document });
  const root = window.document.createElement("section"); window.document.body.append(root);
  const controller = setupEnginePage({ moduleRoot: root } as unknown as MakingDom, { call, confirm });
  const click = (selector: string) => { const b = window.document.querySelector(selector) as unknown as HTMLButtonElement; assert.ok(b, selector); b.click(); };
  return { root, window, controller, click, cleanup: () => { Object.assign(globalThis, { document: old }); void window.happyDOM.close(); } };
}
test("engine API keeps migration field names and restore baseline intact", async () => {
  const commands: unknown[] = [];
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>) => { commands.push({ cmd, args }); return undefined as T; };
  const impact = { preset_ids: ["p1", "p2"], active_preset_id: "p1" };
  await engineApi(call).restore("card-1", 7, library.cards[0], impact);
  await engineApi(call).legacyIndex();
  assert.deepEqual(commands, [{ cmd: "engine_card_restore", args: { cardId: "card-1", seq: 7, baseline: library.cards[0], impact } }, { cmd: "engine_legacy_index", args: undefined }]);
});
test("browsing reads new library only and never starts generation or legacy writes", async () => {
  const commands: string[] = [];
  const call: InvokeFn = async <T>(cmd: string) => { commands.push(cmd); return structuredClone(library) as T; };
  const app = mount(call);
  try { await tick(); assert.deepEqual(commands, ["engine_library_read"]); app.click('[data-engine-action="type"][data-id="requirement"]'); app.click('[data-engine-action="find-card"]'); app.click('[data-engine-action="select-card"]'); assert.match(app.root.textContent!, /当前原文/); assert.equal(app.root.querySelectorAll('input, textarea').length, 0); assert.doesNotMatch(app.root.textContent!, /新建预设|开始试问/); assert.ok(app.root.querySelector('[data-engine-action="modify-card"]')); assert.deepEqual(commands, ["engine_library_read"]); } finally { app.cleanup(); }
});

test("card header keeps references and more actions, preserves scroll and returns to source preset", async () => {
  const call: InvokeFn = async <T>() => structuredClone(library) as T;
  const app = mount(call);
  try {
    await tick(); app.click('[data-engine-action="presets-home"]');
    app.click('[data-engine-action="preset-cards"][data-id="requirement"]'); app.click('[data-engine-action="read-card"]');
    assert.match(app.root.querySelector('.engine-main header .engine-card-references')!.textContent!, /预设甲.*预设乙/);
    assert.equal(app.root.querySelector('.engine-main [data-engine-action="copy-card"]'), null);
    const main = app.root.querySelector('.engine-main')!; main.scrollTop = 125;
    const more = app.root.querySelector('[data-engine-action="card-more"]')! as unknown as HTMLButtonElement; more.focus(); more.click();
    assert.ok(app.window.document.querySelector('dialog [data-engine-action="copy-card"]'));
    app.click('dialog [data-close]'); await tick(); assert.equal(app.window.document.activeElement?.getAttribute('data-engine-action'), 'card-more');
    app.click('[data-engine-action="origin-preset"]'); assert.match(app.root.querySelector('.engine-main h2')!.textContent!, /预设甲/);
    app.click('[data-engine-action="preset-cards"][data-id="requirement"]'); app.click('[data-engine-action="read-card"]');
    assert.equal(app.root.querySelector('.engine-main')!.scrollTop, 125);
  } finally { app.cleanup(); }
});
test("history restore confirms shared impact and sends exact frozen current baseline", async () => {
  const commands: Array<{ cmd: string; args?: Record<string, unknown> }> = []; let confirmation = "";
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>) => { commands.push({ cmd, args }); if (cmd === "engine_card_history") return [{ seq: 5, saved_at: "昨天", action: "migrate", name: "旧卡", slot_type: "requirement", body: "", use_when: "", avoid_when: "" }] as T; return structuredClone(library) as T; };
  const app = mount(call, async text => { confirmation = text; return true; });
  try { await tick(); app.click('[data-engine-action="type"][data-id="requirement"]'); app.click('[data-engine-action="find-card"]'); app.click('[data-engine-action="select-card"]'); app.click('[data-engine-action="history"]'); await tick(); app.click('[data-engine-action="restore"]'); await tick(); assert.match(confirmation, /预设甲、预设乙/); assert.match(confirmation, /下一轮/); assert.deepEqual(commands.find(c => c.cmd === "engine_card_restore")?.args, { cardId: "card-1", seq: 5, baseline: library.cards[0], impact: { preset_ids: ["p1", "p2"], active_preset_id: "p1" } }); } finally { app.cleanup(); }
});
test("restore conflict preserves history dialog and reports failure without local overwrite", async () => {
  const call: InvokeFn = async <T>(cmd: string) => { if (cmd === "engine_card_history") return [{ seq: 1, saved_at: "昨天", action: "save", name: "旧文", slot_type: "requirement", body: "候选" }] as T; if (cmd === "engine_card_restore") throw Error("基线冲突"); return structuredClone(library) as T; };
  const app = mount(call);
  try { await tick(); app.click('[data-engine-action="type"][data-id="requirement"]'); app.click('[data-engine-action="find-card"]'); app.click('[data-engine-action="select-card"]'); app.click('[data-engine-action="history"]'); await tick(); app.click('[data-engine-action="restore"]'); await tick(); assert.match(app.window.document.querySelector("dialog")!.textContent!, /基线冲突/); assert.match(app.root.textContent!, /当前原文/); } finally { app.cleanup(); }
});
test("late read cannot replace a newer library snapshot", async () => {
  let release!: (x: EngineLibrary) => void; let calls = 0;
  const call: InvokeFn = async <T>() => { calls++; if (calls === 1) return new Promise<EngineLibrary>(r => { release = r; }) as Promise<T>; return { ...structuredClone(library), active_preset_id: "p2" } as T; };
  const app = mount(call);
  try { await app.controller.refresh(); release(structuredClone(library)); await tick(); assert.match(app.root.querySelector(".engine-state")!.textContent!, /预设乙/); } finally { app.cleanup(); }
});
test("library warnings persist across empty refreshes, deduplicate, and never block browsing", async () => {
  let warnings = ["坏卡 <broken> 已跳过", "坏卡 <broken> 已跳过"];
  const call: InvokeFn = async <T>() => ({ ...structuredClone(library), warnings: [...warnings] }) as T;
  const app = mount(call);
  try {
    await tick();
    assert.equal(app.root.querySelector('.engine-page')!.firstElementChild?.getAttribute('data-engine-warnings'), "");
    assert.equal(app.root.querySelectorAll('[data-engine-warnings] li').length, 1);
    assert.match(app.root.querySelector('[data-engine-warnings]')!.textContent!, /坏卡 <broken> 已跳过/);
    assert.equal(app.root.querySelectorAll('broken, dialog').length, 0);
    app.click('[data-engine-action="type"][data-id="requirement"]');
    app.click('[data-engine-action="find-card"]'); app.click('[data-engine-action="select-card"]');
    assert.match(app.root.querySelector('.engine-main')!.textContent!, /当前原文/);
    app.click('[data-engine-action="presets-home"]');
    assert.match(app.root.querySelector('.engine-main')!.textContent!, /预设甲/);
    warnings = []; await app.controller.refresh();
    assert.equal(app.root.querySelectorAll('[data-engine-warnings] li').length, 1);
    warnings = ["坏卡 <broken> 已跳过", "预设引用已修复", "预设引用已修复"];
    await app.controller.refresh();
    assert.deepEqual(Array.from(app.root.querySelectorAll('[data-engine-warnings] li'), li => li.textContent), ["坏卡 <broken> 已跳过", "预设引用已修复"]);
    app.click('[data-engine-action="dismiss-warnings"]');
    assert.equal(app.root.querySelector('[data-engine-warnings]'), null);
    assert.equal(app.window.document.activeElement?.getAttribute('data-engine-action'), "refresh");
    warnings = []; await app.controller.refresh();
    assert.equal(app.root.querySelector('[data-engine-warnings]'), null);
    // A newly reported problem is visible again even if an earlier notice was dismissed.
    warnings = ["预设引用已修复"]; await app.controller.refresh();
    assert.equal(app.root.querySelectorAll('[data-engine-warnings] li').length, 1);
  } finally { app.cleanup(); }
});

test("stale library reads cannot append obsolete warnings", async () => {
  let release!: (value: EngineLibrary) => void; let reads = 0;
  const call: InvokeFn = async <T>() => {
    if (++reads === 1) return new Promise<EngineLibrary>(resolve => { release = resolve; }) as Promise<T>;
    return { ...structuredClone(library), warnings: ["最新提示"] } as T;
  };
  const app = mount(call);
  try {
    await app.controller.refresh();
    release({ ...structuredClone(library), warnings: ["过时提示"] }); await tick();
    assert.deepEqual(Array.from(app.root.querySelectorAll('[data-engine-warnings] li'), li => li.textContent), ["最新提示"]);
  } finally { app.cleanup(); }
});
test("legacy record browsing does not start a model or save records", async () => {
  const commands: string[] = [];
  const call: InvokeFn = async <T>(cmd: string) => { commands.push(cmd); if (cmd === "engine_legacy_index") return { records: [{ id: "old", kind: "conversation", preset_id: "p1", title: "旧会话" }], warnings: [] } as T; if (cmd === "making_conversation_load") return { turns: [{ role: "assistant", text: "旧原文" }] } as T; return structuredClone(library) as T; };
  const app = mount(call);
  try { await tick(); app.click('[data-engine-action="presets-home"]'); app.click('[data-engine-action="legacy"]'); await tick(); app.click('[data-legacy-list] button'); await tick(); assert.match(app.window.document.querySelector('[data-old-content]')!.textContent!, /旧原文/); assert.ok(commands.every(c => ["engine_library_read", "engine_legacy_index", "preset_deleted_list", "making_conversation_load"].includes(c))); } finally { app.cleanup(); }
});

test("legacy index includes both kinds in all three groups and opens deleted preset trial read-only", async () => {
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (cmd === "engine_legacy_index") return { records: [
      { id: "c1", kind: "conversation", preset_id: "p1", title: "现存会话" },
      { id: "t1", kind: "trial", preset_id: "p2", title: "现存试问" },
      { id: "t2", kind: "trial", preset_id: "deleted", title: "已删试问" },
      { id: "c2", kind: "conversation", preset_id: "deleted", title: "已删会话" },
      { id: "c3", kind: "conversation", preset_id: null, title: "未归属会话" },
      { id: "t3", kind: "trial", preset_id: null, title: "<未归属试问>" },
    ], warnings: ["坏档案 <broken> 无法读取"] } as T;
    if (cmd === "trial_get") return { chain_name: "旧预设", question: "旧问题", reply_text: "旧回复", feedback: "旧反馈" } as T;
    return structuredClone(library) as T;
  };
  const app = mount(call);
  try {
    await tick(); app.click('[data-engine-action="presets-home"]'); app.click('[data-engine-action="legacy"]'); await tick();
    const doc = app.window.document;
    for (const group of ["现存预设", "已删除预设", "未归属"]) assert.equal(doc.querySelectorAll(`[data-legacy-group="${group}"] button`).length, 2);
    assert.match(doc.querySelector('[data-legacy-group="现存预设"]')!.textContent!, /预设甲/);
    assert.match(doc.querySelector('[data-legacy-group="已删除预设"]')!.textContent!, /原预设编号：deleted/);
    assert.match(doc.querySelector('[data-legacy-list] [role="alert"]')!.textContent!, /坏档案 <broken>/);
    assert.equal(doc.querySelectorAll('dialog input, dialog textarea, dialog broken').length, 0);
    app.click('[data-legacy-group="已删除预设"] button'); await tick();
    assert.match(doc.querySelector('[data-old-content]')!.textContent!, /旧问题\n回复：旧回复\n反馈：旧反馈/);
    assert.equal(calls.filter(c => c.cmd === "engine_legacy_index").length, 1);
    assert.ok(calls.every(c => ["engine_library_read", "engine_legacy_index", "preset_deleted_list", "trial_get"].includes(c.cmd)));
  } finally { app.cleanup(); }
});

for (const warnings of [[], ["损坏记录已跳过"]]) test(`legacy empty index distinguishes unreadable records (${warnings.length} warnings)`, async () => {
  const call: InvokeFn = async <T>(cmd: string) => (cmd === "preset_deleted_list" ? { records: [] } : cmd === "engine_legacy_index" ? { records: [], warnings } : { ...structuredClone(library), presets: [] }) as T;
  const app = mount(call);
  try {
    await tick(); app.click('[data-engine-action="presets-home"]'); app.click('[data-engine-action="legacy"]'); await tick();
    const list = app.window.document.querySelector('[data-legacy-list]')!;
    assert.match(list.textContent!, warnings.length ? /暂无可读取的旧记录/ : /暂无旧记录/);
    assert.equal(list.querySelectorAll('[data-legacy-group]').length, 3);
    assert.equal(list.querySelectorAll('button').length, 0);
    assert.equal(list.querySelectorAll('[role="alert"]').length, warnings.length);
  } finally { app.cleanup(); }
});

test("legacy index failure can retry and detail failure preserves the list", async () => {
  let reads = 0;
  const call: InvokeFn = async <T>(cmd: string) => {
    if (cmd === "engine_legacy_index") {
      if (++reads === 1) throw Error("索引暂不可读");
      return { records: [{ id: "old", kind: "conversation", preset_id: null, title: "未归属旧会话" }], warnings: [] } as T;
    }
    if (cmd === "making_conversation_load") throw Error("档案已损坏");
    return structuredClone(library) as T;
  };
  const app = mount(call);
  try {
    await tick(); app.click('[data-engine-action="presets-home"]'); app.click('[data-engine-action="legacy"]'); await tick();
    assert.match(app.window.document.querySelector('[data-legacy-list]')!.textContent!, /索引暂不可读/);
    app.click('[data-legacy-list] button'); await tick();
    app.click('[data-legacy-group="未归属"] button'); await tick();
    assert.match(app.window.document.querySelector('[data-old-content]')!.textContent!, /档案已损坏/);
    assert.equal(app.window.document.querySelectorAll('[data-legacy-group="未归属"] button').length, 1);
  } finally { app.cleanup(); }
});

test("activation cancellation never mutates and failed activation preserves active status", async () => {
  const commands: string[] = []; let accepted = false;
  const call: InvokeFn = async <T>(cmd: string) => { commands.push(cmd); if (cmd === "engine_preset_activate") throw Error("超过启用上限"); return structuredClone(library) as T; };
  const app = mount(call, async () => accepted);
  try {
    await tick(); app.click('[data-engine-action="presets-home"]'); app.click('[data-engine-action="find-preset"]'); app.click('[data-engine-action="select-preset"][data-id="p2"]'); app.click('[data-engine-action="toggle"]'); await tick();
    assert.equal(app.root.querySelector('[data-engine-action="toggle"]')!.textContent, "启用「预设乙」");
    assert.ok(!commands.includes("engine_preset_activate"));
    accepted = true; app.click('[data-engine-action="toggle"]'); await tick();
    assert.match(app.root.querySelector('[role="alert"]')!.textContent!, /超过启用上限/);
    assert.match(app.root.querySelector('.engine-state')!.textContent!, /预设甲/);
  } finally { app.cleanup(); }
});

test("rename targets captured preset, retains input and surfaces backend failure", async () => {
  const writes: unknown[] = [];
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>) => { if (cmd === "engine_preset_rename") { writes.push(args); throw Error("写入失败"); } return structuredClone(library) as T; };
  const app = mount(call);
  try {
    await tick(); app.click('[data-engine-action="presets-home"]'); app.click('[data-engine-action="rename"]');
    const input = app.window.document.querySelector('dialog input')! as unknown as HTMLInputElement; input.value = "改后的名字";
    app.window.document.querySelector('dialog form')!.dispatchEvent(new app.window.Event("submit", { bubbles: true, cancelable: true })); await tick();
    assert.deepEqual(writes, [{ presetId: "p1", name: "改后的名字" }]); assert.equal(input.value, "改后的名字");
    assert.match(app.window.document.querySelector('dialog [role="alert"]')!.textContent!, /写入失败/);
    assert.match(app.root.querySelector('.engine-state')!.textContent!, /预设甲/);
  } finally { app.cleanup(); }
});

test("rename rejects externally changed name before calling write endpoint", async () => {
  let count = 0; const writes: string[] = [];
  const call: InvokeFn = async <T>(cmd: string) => { if (cmd === "engine_preset_rename") writes.push(cmd); const next = structuredClone(library); if (++count > 1) next.presets[0].name = "他处改名"; return next as T; };
  const app = mount(call);
  try {
    await tick(); app.click('[data-engine-action="presets-home"]'); app.click('[data-engine-action="rename"]');
    (app.window.document.querySelector('dialog input')! as unknown as HTMLInputElement).value = "我的改名";
    app.window.document.querySelector('dialog form')!.dispatchEvent(new app.window.Event("submit", { bubbles: true, cancelable: true })); await tick();
    assert.equal(writes.length, 0); assert.match(app.window.document.querySelector('dialog')!.textContent!, /已被删除或改名/);
  } finally { app.cleanup(); }
});


test("v7 sidebar lists cards directly, supports direct inline card editing, and renders two-column preset roster with semantic dots", async () => {
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args: structuredClone(args) });
    if (cmd === "card_save") {
      const draft = args!.draft as Record<string, string>;
      return { ...library.cards[0], ...draft } as T;
    }
    return structuredClone(library) as T;
  };
  let confirmedText = "";
  const app = mount(call, async text => { confirmedText = text; return true; });
  try {
    await tick();
    // 1. Left sidebar directly lists cards without needing a modal dialog
    assert.ok(app.root.querySelector('.engine-sidebar [data-engine-action="open-card"][data-id="card-1"]'));
    app.click('.engine-sidebar [data-engine-action="open-card"][data-id="card-1"]');
    assert.match(app.root.querySelector('.engine-focus-title')!.textContent!, /共享卡/);
    // 2. Direct inline editing saves card directly after single confirmation
    app.click('[data-engine-action="direct-edit-card"]');
    const nameInput = app.root.querySelector('[data-direct-field="name"]')! as unknown as HTMLInputElement;
    const avoidInput = app.root.querySelector('[data-direct-field="avoid_when"]')! as unknown as HTMLTextAreaElement;
    const bodyInput = app.root.querySelector('[data-direct-field="body"]')! as unknown as HTMLTextAreaElement;
    const inputEvt = () => new app.window.Event("input") as unknown as Event;
    nameInput.value = "直接改名后的卡"; nameInput.dispatchEvent(inputEvt());
    avoidInput.value = "只核对事实时不用"; avoidInput.dispatchEvent(inputEvt());
    bodyInput.value = "直接修改后的正文"; bodyInput.dispatchEvent(inputEvt());
    app.click('[data-engine-action="save-direct-edit"]');
    await tick();
    assert.match(confirmedText, /预设甲、预设乙/);
    const saveCall = calls.find(c => c.cmd === "card_save")!;
    assert.ok(saveCall, "direct edit should invoke card_save");
    assert.deepEqual(saveCall.args!.draft, {
      slot_type: "requirement",
      name: "直接改名后的卡",
      body: "直接修改后的正文",
      use_when: "适用",
      avoid_when: "只核对事实时不用",
    });
    // 3. Preset view renders two-column side-by-side roster and semantic red dot for active preset
    app.click('[data-engine-action="presets-home"]');
    assert.ok(app.root.querySelector('.engine-preset-columns'));
    assert.ok(app.root.querySelector('.ns-dot-red'));
    assert.ok(app.root.querySelector('.engine-sidebar-foot [data-engine-action="new-preset"]'));
    app.click('[data-engine-action="open-preset-card"][data-id="card-1"]');
    assert.ok(app.root.querySelector('[data-engine-action="origin-preset"]'));
    assert.ok(app.root.querySelector('.engine-sidebar-foot [data-engine-action="preset-create-card"]'));
    app.click('[data-engine-action="origin-preset"]');
    app.click('[data-engine-action="remove-preset-card"][data-id="card-1"]');
    await tick();
    const removeCall = calls.find(c => c.cmd === "preset_set_cards")!;
    assert.deepEqual(removeCall.args, { presetId: "p1", baselineCardIds: ["card-1"], cardIds: [] });
  } finally {
    app.cleanup();
  }
});
