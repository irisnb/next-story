import assert from "node:assert/strict";
import test from "node:test";
import { Window } from "happy-dom";
import type { MakingDom } from "../src/dom.ts";
import type { InvokeFn } from "../src/project-api.ts";
import { setupEnginePage } from "../src/making/engine-page.ts";
import { engineApi, type EngineLibrary } from "../src/making/engine-api.ts";

const library: EngineLibrary = {
  cards: [
    { id: "card-1", name: "共享卡", slot_type: "requirement", body: "当前原文", use_when: "适用", avoid_when: "不适用", created_at: "2026-01-01", updated_at: "2026-01-02" },
    { id: "card-2", name: "犀利说法", slot_type: "posture", body: "直接回应", created_at: "2026-01-01", updated_at: "2026-01-02" },
  ],
  presets: [
    { id: "p1", name: "预设甲", card_ids: ["card-2", "card-1"] },
    { id: "p2", name: "预设乙", card_ids: ["card-1"] },
  ],
  active_preset_id: "p1",
  warnings: [],
};

const tick = async () => {
  for (let i = 0; i < 8; i++) await new Promise(r => setTimeout(r, 0));
};

function mount(
  call: InvokeFn,
  confirm: (text: string) => Promise<boolean> = async () => true,
  extra: Partial<Parameters<typeof setupEnginePage>[1]> = {},
) {
  const window = new Window();
  const old = globalThis.document;
  Object.assign(globalThis, { document: window.document });
  const root = window.document.createElement("section");
  window.document.body.append(root);
  const controller = setupEnginePage({ moduleRoot: root } as unknown as MakingDom, { call, confirm, ...extra });
  const click = (selector: string) => {
    const b = window.document.querySelector(selector) as unknown as HTMLButtonElement;
    assert.ok(b, `missing button: ${selector}`);
    b.click();
  };
  return {
    root,
    window,
    controller,
    click,
    cleanup: () => {
      Object.assign(globalThis, { document: old });
      void window.happyDOM.close();
    },
  };
}

test("engine API supports direct card_create and restore, with legacy commands removed", async () => {
  const commands: unknown[] = [];
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>) => {
    commands.push({ cmd, args });
    return undefined as T;
  };
  const api = engineApi(call);
  assert.equal("legacyIndex" in api, false);
  assert.equal("deletedPresets" in api, false);
  const impact = { preset_ids: ["p1", "p2"], active_preset_id: "p1" };
  await api.restore("card-1", 7, library.cards[0], impact);
  await api.createCard({ slot_type: "posture", name: "手写卡", body: "手写正文" });
  assert.deepEqual(commands, [
    { cmd: "engine_card_restore", args: { cardId: "card-1", seq: 7, baseline: library.cards[0], impact } },
    { cmd: "card_create", args: { draft: { slot_type: "posture", name: "手写卡", body: "手写正文" } } },
  ]);
});

test("default view lands on active preset with 5-stage structure diagram and no legacy/refresh clutter", async () => {
  const commands: string[] = [];
  const call: InvokeFn = async <T>(cmd: string) => {
    commands.push(cmd);
    if (cmd === "making_card_conversation_list") return { records: [], warnings: [] } as T;
    return structuredClone(library) as T;
  };
  const app = mount(call);
  try {
    await tick();
    assert.ok(commands.includes("engine_library_read"));
    // No 重新读取, no 旧记录, no single-item 更多 modal on preset page
    assert.doesNotMatch(app.root.textContent!, /重新读取|旧记录/);
    assert.equal(app.root.querySelector('[data-engine-action="legacy"]'), null);
    assert.equal(app.root.querySelector('[data-engine-action="preset-more"]'), null);
    // 5-stage visual diagram present and interactive
    assert.ok(app.root.querySelector(".engine-diagram"));
    app.click('[data-engine-action="inspect-node"][data-id="guardrails"]');
    assert.match(app.root.querySelector(".engine-node-detail")!.textContent!, /永久红线/);
    app.click('[data-engine-action="focus-slot"][data-id="requirement"]');
    assert.ok(app.root.querySelector(".engine-slot-col.is-highlighted.is-requirement"));
    // Jump from preset card into card detail and back to source preset
    app.click('[data-engine-action="open-preset-card"][data-id="card-1"]');
    assert.match(app.root.querySelector(".engine-focus-title")!.textContent!, /共享卡/);
    assert.ok(app.root.querySelector('[data-engine-action="origin-preset"]'));
    // Fixed 4-button topbar slots
    assert.ok(app.root.querySelector('[data-engine-action="toggle-edit"]'));
    assert.ok(app.root.querySelector('[data-engine-action="toggle-dock"][data-id="trial"]'));
    assert.ok(app.root.querySelector('[data-engine-action="toggle-dock"][data-id="assist"]'));
    assert.ok(app.root.querySelector('[data-engine-action="toggle-card-menu"]'));
    assert.doesNotMatch(app.root.textContent!, /单卡试问/);
    app.click('[data-engine-action="origin-preset"]');
    assert.match(app.root.querySelector(".engine-topbar-title")!.textContent!, /预设甲/);
  } finally {
    app.cleanup();
  }
});

test("card library supports dual independent panes, multi-card search/filter, and pending draft items", async () => {
  const manyCards = Array.from({ length: 8 }, (_, i) => ({
    id: `c-${i}`,
    name: i < 4 ? `说法卡${i}` : `做法卡${i}`,
    slot_type: (i < 4 ? "posture" : "requirement") as "posture" | "requirement",
    body: "正文",
    use_when: i >= 4 ? "何时用" : undefined,
    avoid_when: i >= 4 ? "何时不用" : undefined,
    created_at: "2026-01-01",
    updated_at: "2026-01-01",
  }));
  const call: InvokeFn = async <T>(cmd: string) => {
    if (cmd === "making_card_conversation_list") {
      return {
        records: [{ id: "pending-1", card_id: null, slot_type: "posture", title: "未完成草稿", created_at: "2026-01-01", updated_at: "2026-01-01" }],
        warnings: [],
      } as T;
    }
    return { cards: manyCards, presets: [{ id: "p1", name: "预设甲", card_ids: ["c-2"] }], active_preset_id: "p1", warnings: [] } as T;
  };
  const app = mount(call);
  try {
    await tick();
    app.click('[data-engine-action="cards-home"]');
    // >6 cards shows search and real filter bar
    assert.ok(app.root.querySelector("[data-card-search]"));
    assert.equal(app.root.querySelectorAll(".engine-split-pane.is-capped").length, 2);
    // Pending draft appears with 草稿 badge at top of posture group
    assert.ok(app.root.querySelector('[data-engine-action="open-draft"][data-id="pending-1"] .engine-draft-badge'));
    // Filter to requirement only -> single fill pane
    app.click('[data-engine-action="filter-cards"][data-id="requirement"]');
    assert.equal(app.root.querySelectorAll(".engine-split-pane.is-fill").length, 1);
    assert.equal(app.root.querySelector('[data-engine-action="open-card"][data-id="c-0"]'), null);
    assert.ok(app.root.querySelector('[data-engine-action="open-card"][data-id="c-4"]'));
  } finally {
    app.cleanup();
  }
});

test("direct inline editing shows live char counts, guards unsaved edits, and saves via card_save", async () => {
  const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args: structuredClone(args) });
    if (cmd === "making_card_conversation_list") return { records: [], warnings: [] } as T;
    if (cmd === "card_save") {
      const draft = args!.draft as Record<string, string>;
      return { ...library.cards[0], ...draft } as T;
    }
    return structuredClone(library) as T;
  };
  let confirmedText = "";
  const app = mount(call, async text => {
    confirmedText = text;
    return true;
  });
  try {
    await tick();
    app.click('[data-engine-action="cards-home"]');
    app.click('[data-engine-action="open-card"][data-id="card-1"]');
    app.click('[data-engine-action="toggle-edit"]');
    assert.ok(app.root.querySelector("[data-body-count]"));
    assert.ok(app.root.querySelector("[data-when-count]"));
    const nameInput = app.root.querySelector('[data-direct-field="name"]')! as unknown as HTMLInputElement;
    const bodyInput = app.root.querySelector('[data-direct-field="body"]')! as unknown as HTMLTextAreaElement;
    nameInput.value = "直接改名后的卡";
    nameInput.dispatchEvent(new app.window.Event("input") as unknown as Event);
    bodyInput.value = "直接修改后的正文";
    bodyInput.dispatchEvent(new app.window.Event("input") as unknown as Event);
    app.click('[data-engine-action="save-edit"]');
    await tick();
    assert.match(confirmedText, /预设甲、预设乙/);
    const saveCall = calls.find(c => c.cmd === "card_save")!;
    assert.ok(saveCall);
    assert.deepEqual(saveCall.args!.draft, {
      slot_type: "requirement",
      name: "直接改名后的卡",
      body: "直接修改后的正文",
      use_when: "适用",
      avoid_when: "不适用",
    });
  } finally {
    app.cleanup();
  }
});

test("history drawer restores single card with shared impact confirmation and handles conflicts", async () => {
  const commands: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
  let failRestore = false;
  let confirmation = "";
  const call: InvokeFn = async <T>(cmd: string, args?: Record<string, unknown>) => {
    commands.push({ cmd, args });
    if (cmd === "making_card_conversation_list") return { records: [], warnings: [] } as T;
    if (cmd === "engine_card_history") {
      return [{ seq: 5, saved_at: "昨天", action: "save", name: "旧卡", slot_type: "requirement", body: "旧正文", use_when: "适用", avoid_when: "不适用" }] as T;
    }
    if (cmd === "engine_card_restore" && failRestore) throw Error("基线冲突");
    return structuredClone(library) as T;
  };
  const app = mount(call, async text => {
    confirmation = text;
    return true;
  });
  try {
    await tick();
    app.click('[data-engine-action="cards-home"]');
    app.click('[data-engine-action="open-card"][data-id="card-1"]');
    app.click('[data-engine-action="open-drawer"][data-id="history"]');
    await tick();
    assert.equal((app.root.querySelector("[data-engine-drawer-backdrop]") as unknown as HTMLElement).hidden, false);
    failRestore = true;
    app.click('[data-engine-action="restore-history"]');
    await tick();
    assert.match(app.root.querySelector(".engine-error-bar")!.textContent!, /基线冲突/);
    assert.match(app.root.textContent!, /当前原文/);
    failRestore = false;
    app.click('[data-engine-action="restore-history"]');
    await tick();
    assert.match(confirmation, /预设甲、预设乙/);
    assert.deepEqual(commands.filter(c => c.cmd === "engine_card_restore").pop()?.args, {
      cardId: "card-1",
      seq: 5,
      baseline: library.cards[0],
      impact: { preset_ids: ["p1", "p2"], active_preset_id: "p1" },
    });
  } finally {
    app.cleanup();
  }
});

test("late read cannot replace newer snapshot and warnings deduplicate cleanly", async () => {
  let release!: (x: EngineLibrary) => void;
  let reads = 0;
  const call: InvokeFn = async <T>(cmd: string) => {
    if (cmd === "making_card_conversation_list") return { records: [], warnings: [] } as T;
    reads++;
    if (reads === 1) return new Promise<EngineLibrary>(r => { release = r; }) as Promise<T>;
    return { ...structuredClone(library), active_preset_id: "p2", warnings: ["最新提示", "最新提示"] } as T;
  };
  const app = mount(call);
  try {
    await app.controller.refresh();
    release({ ...structuredClone(library), active_preset_id: "p1", warnings: ["过时提示"] });
    await tick();
    assert.match(app.root.querySelector(".engine-state")!.textContent!, /预设乙/);
    assert.deepEqual(Array.from(app.root.querySelectorAll("[data-engine-warnings] li"), li => li.textContent), ["最新提示"]);
    app.click('[data-engine-action="dismiss-warnings"]');
    assert.equal(app.root.querySelector("[data-engine-warnings]"), null);
  } finally {
    app.cleanup();
  }
});

test("activation and rename respect confirmation and surface backend failures", async () => {
  const commands: string[] = [];
  let accepted = false;
  const call: InvokeFn = async <T>(cmd: string) => {
    commands.push(cmd);
    if (cmd === "making_card_conversation_list") return { records: [], warnings: [] } as T;
    if (cmd === "engine_preset_activate") throw Error("超过启用上限");
    if (cmd === "engine_preset_rename") throw Error("写入失败");
    return structuredClone(library) as T;
  };
  const app = mount(call, async () => accepted);
  try {
    await tick();
    app.click('.engine-sidebar [data-engine-action="preset"][data-id="p2"]');
    app.click('[data-engine-action="toggle"]');
    await tick();
    assert.ok(!commands.includes("engine_preset_activate"));
    accepted = true;
    app.click('[data-engine-action="toggle"]');
    await tick();
    assert.match(app.root.querySelector('[role="alert"]')!.textContent!, /超过启用上限/);
    app.click('[data-engine-action="rename"]');
    const input = app.window.document.querySelector("dialog input")! as unknown as HTMLInputElement;
    input.value = "改后的名字";
    app.window.document.querySelector("dialog form")!.dispatchEvent(new app.window.Event("submit", { bubbles: true, cancelable: true }));
    await tick();
    assert.match(app.window.document.querySelector('dialog [role="alert"]')!.textContent!, /写入失败/);
  } finally {
    app.cleanup();
  }
});
