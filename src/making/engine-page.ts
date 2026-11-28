import type { MakingDom } from "../dom.ts";
import { confirmInApp } from "../app-confirm.ts";
import { makingConversationLoad, trialGet, type InvokeFn, type ListenFn } from "../project-api.ts";
import { setupCardConversations } from "./engine-conversation.ts";
import { keepDialogTabFocus } from "./engine-dialog-focus.ts";
import { mountPresetEditor } from "./engine-preset-editor.ts";
import { engineApi, type CardCurrent, type CardDraft, type CardHistoryEntry, type EngineLibrary, type EnginePreset } from "./engine-api.ts";

const escape = (value: unknown): string => String(value ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const button = (text: string, action: string, id = "", cls = ""): string =>
  `<button type="button"${cls ? ` class="${cls}"` : ""} data-engine-action="${action}" data-id="${escape(id)}">${escape(text)}</button>`;
const typeName = (type: CardCurrent["slot_type"]): string => type === "posture" ? "说法卡" : "做法卡";
const errorText = (e: unknown): string => e instanceof Error ? e.message : String(e);

function countPresetChars(preset: EnginePreset, cards: CardCurrent[]): number {
  let total = 0;
  for (const id of preset.card_ids) {
    const c = cards.find(x => x.id === id);
    if (!c) continue;
    total += [...(c.body || "")].length;
    if (c.slot_type === "requirement") {
      total += [...(c.use_when || "")].length + [...(c.avoid_when || "")].length;
    }
  }
  return total;
}

/** Card library, direct manuscript editor, preset dual-column roster, and 4-color semantic micro-dots (v7). */
export function setupEnginePage(dom: MakingDom, services: { call?: InvokeFn; listen?: ListenFn; trialFocus?: () => import('./engine-api.ts').TrialFocus | null; confirm?: (message: string) => Promise<boolean> } = {}) {
  const root = dom.moduleRoot;
  const api = engineApi(services.call);
  let data: EngineLibrary | null = null;
  let mode: "home" | "card" | "preset" = "home";
  let type: CardCurrent["slot_type"] = "posture";
  let selected = "";
  let lastPreset = "";
  let originPreset = "";
  let renderedKey = "";
  let directEdit: { baseline: CardCurrent; draft: CardDraft } | null = null;
  const scrollPositions = new Map<string, number>();
  let generation = 0;
  let mutation = false;
  let message = "";
  const warnings = new Set<string>();
  root.classList.add("engine-stage-two");
  root.replaceChildren();
  const page = document.createElement("div"); page.className = "engine-page";
  root.append(page);
  const dialogs = new Set<HTMLDialogElement>();

  function dialog(title: string, body: string): HTMLDialogElement {
    const origin = document.activeElement as HTMLElement | null;
    const d = document.createElement("dialog"); d.className = "engine-dialog";
    d.setAttribute("aria-label", title);
    d.innerHTML = `<header><h2>${escape(title)}</h2><button type="button" data-close>关闭</button></header><div class="engine-dialog-body">${body}</div>`;
    d.querySelector("[data-close]")!.addEventListener("click", () => d.close());
    d.addEventListener("close", () => {
      dialogs.delete(d);
      page.classList.toggle("engine-studio-active", [...dialogs].some(x => x.classList.contains("engine-conversation")));
      d.remove();
      if (origin?.isConnected) origin.focus({ preventScroll: true });
      else page.querySelector<HTMLElement>(".engine-main")?.focus({ preventScroll: true });
    });
    keepDialogTabFocus(d);
    document.body.append(d); dialogs.add(d); d.showModal();
    if (body.includes("engine-studio-grid")) page.classList.add("engine-studio-active");
    return d;
  }

  const confirmation = (body: string): Promise<boolean> => services.confirm
    ? services.confirm(body) : confirmInApp({ title: "确认操作", body, confirmLabel: "确认" });
  const conversations = setupCardConversations({
    ...services, dialog, confirm: confirmation, library: () => data,
    saved: async card => { directEdit = null; selected = card.id; type = card.slot_type; mode = "card"; await refresh(); },
  });

  function currentCard(): CardCurrent | undefined { return data?.cards.find(c => c.id === selected); }
  function currentPreset(): EnginePreset | undefined { return data?.presets.find(p => p.id === selected); }

  function content(c: Pick<CardCurrent, "slot_type" | "body" | "use_when" | "avoid_when">): string {
    return `${c.slot_type === "requirement" ? `<section class="engine-when-box"><div class="engine-when-col"><small><span class="ns-dot ns-dot-green"></span>什么情况下用</small><p class="engine-original">${escape(c.use_when || "（未说明）")}</p></div><div class="engine-when-col"><small><span class="ns-dot ns-dot-amber"></span>什么情况下不用</small><p class="engine-original">${escape(c.avoid_when || "（未说明）")}</p></div></section>` : ""}<article class="engine-main-prose"><h3>正文</h3><p class="engine-original">${escape(c.body || "（无正文）")}</p></article>`;
  }

  function renderSidebar(cardsPage: boolean): string {
    if (!data) return "";
    if (cardsPage) {
      const postureCards = data.cards.filter(c => c.slot_type === "posture");
      const reqCards = data.cards.filter(c => c.slot_type === "requirement");
      return `
        <div class="engine-nav-list" aria-label="卡片目录">
          <div class="engine-group-label"><span class="ns-dot ns-dot-blue"></span>说法卡</div>
          ${postureCards.map(c => `<button type="button" class="engine-nav-item${mode === "card" && selected === c.id ? " is-selected" : ""}" data-engine-action="open-card" data-id="${escape(c.id)}"><span class="engine-nav-item-text">${escape(c.name)}</span></button>`).join("") || `<p class="engine-nav-empty">暂无说法卡</p>`}
          <div class="engine-group-label"><span class="ns-dot ns-dot-green"></span>做法卡</div>
          ${reqCards.map(c => `<button type="button" class="engine-nav-item${mode === "card" && selected === c.id ? " is-selected" : ""}" data-engine-action="open-card" data-id="${escape(c.id)}"><span class="engine-nav-item-text">${escape(c.name)}</span></button>`).join("") || `<p class="engine-nav-empty">暂无做法卡</p>`}
        </div>
        <div class="engine-sidebar-foot">
          ${button("＋ 新建卡片", "preset-create-card", "", "engine-sidebar-add")}
        </div>
      `;
    }
    return `
      <div class="engine-nav-list" aria-label="预设目录">
        ${data.presets.map(p => `<button type="button" class="engine-nav-item${mode === "preset" && selected === p.id ? " is-selected" : ""}" data-engine-action="preset" data-id="${escape(p.id)}"><span class="engine-nav-item-text">${escape(p.name)}</span>${p.id === data?.active_preset_id ? '<span class="ns-dot ns-dot-red" title="当前使用中"></span>' : ""}</button>`).join("") || `<p class="engine-nav-empty">暂无预设</p>`}
      </div>
      <div class="engine-sidebar-foot">
        ${button("＋ 新建预设", "new-preset", "", "engine-sidebar-add")}
      </div>
    `;
  }

  function renderDirectEditor(edit: { baseline: CardCurrent; draft: CardDraft }): string {
    const isReq = edit.draft.slot_type === "requirement";
    const dotCls = isReq ? "ns-dot-green" : "ns-dot-blue";
    return `
      <div class="engine-sheet">
        <header class="engine-sheet-head">
          <div>
            <span class="engine-type-pill"><span class="ns-dot ${dotCls}"></span>${typeName(edit.draft.slot_type)} · 直接编辑</span>
            <h2 class="engine-focus-title">${escape(edit.baseline.name)}</h2>
          </div>
          <div class="engine-card-tools">
            ${button("取消", "cancel-direct-edit")}
            ${button("保存", "save-direct-edit", edit.baseline.id, "btn-primary")}
          </div>
        </header>
        <div class="engine-direct-form">
          <label class="engine-direct-field"><span>卡名</span><input type="text" data-direct-field="name" value="${escape(edit.draft.name)}"></label>
          ${isReq ? `
            <div class="engine-when-box">
              <label class="engine-direct-field"><span><i class="ns-dot ns-dot-green"></i>什么情况下用</span><textarea rows="3" data-direct-field="use_when">${escape(edit.draft.use_when || "")}</textarea></label>
              <label class="engine-direct-field"><span><i class="ns-dot ns-dot-amber"></i>什么情况下不用</span><textarea rows="3" data-direct-field="avoid_when">${escape(edit.draft.avoid_when || "")}</textarea></label>
            </div>
          ` : ""}
          <label class="engine-direct-field"><span>正文</span><textarea rows="8" data-direct-field="body">${escape(edit.draft.body)}</textarea></label>
        </div>
      </div>
    `;
  }

  function render(): void {
    const previousMain = page.querySelector<HTMLElement>('.engine-main');
    if (previousMain && renderedKey) scrollPositions.set(renderedKey, previousMain.scrollTop);
    const active = data?.presets.find(p => p.id === data?.active_preset_id);
    const cardsPage = mode !== "preset";
    let body: string;
    if (!data) {
      body = `<p>${message ? "预设库暂不可用，请重试读取。" : "正在读取提示词引擎…"}</p>`;
    } else if (mode === "home") {
      const dotCls = type === "posture" ? "ns-dot-blue" : "ns-dot-green";
      body = `<div class="engine-sheet"><header class="engine-sheet-head"><div><span class="engine-type-pill"><span class="ns-dot ${dotCls}"></span>${typeName(type)}</span><h2 class="engine-focus-title">${typeName(type)}</h2></div><div class="engine-card-tools"><button type="button" data-engine-action="find-card" title="查看当前卡片库">卡片库</button></div></header><div class="engine-home-nodes">${button(type === "posture" ? "用法 · 每轮的回应方式" : "用法 · 遇到明确情形时的方法", "learn", "use")}${button("例子 · 点开了解", "learn", "example")}${button(type === "posture" ? "位置 · 身份之后，红线之前" : "位置 · 红线之后", "learn", "position")}</div><p class="engine-home-note">从左侧直接选择卡片即可查看或编辑原文；两类卡都会发送给 AI，实际是否遵从取决于模型。</p></div>`;
    } else if (mode === "card") {
      const c = currentCard();
      if (!c) {
        body = "<p>这张卡已不存在，请从左侧卡片库重新选择。</p>";
      } else if (directEdit && directEdit.baseline.id === c.id) {
        body = renderDirectEditor(directEdit);
      } else {
        const dotCls = c.slot_type === "posture" ? "ns-dot-blue" : "ns-dot-green";
        body = `<div class="engine-sheet"><header class="engine-sheet-head"><div><div class="engine-head-meta">${button("返回" + typeName(c.slot_type) + "主页", "type", c.slot_type, "btn-quiet")}<span class="engine-type-pill"><span class="ns-dot ${dotCls}"></span>${typeName(c.slot_type)} · 当前原文 · 只读</span></div><h2 class="engine-focus-title">${escape(c.name)}</h2></div><div class="engine-card-tools">${button("历史版本", "history", c.id)}</div></header>${content(c)}<footer class="engine-quiet-foot"><p class="engine-position">${c.slot_type === "posture" ? "身份 → 【本卡：说法卡】 → 红线 → 做法卡" : "身份 → 说法卡 → 红线 → 【本卡：做法卡】"}</p></footer></div>`;
      }
    } else {
      const p = currentPreset();
      const isActive = p && p.id === data.active_preset_id;
      const postureCards = p ? (p.card_ids.map(id => data?.cards.find(c => c.id === id)).filter((c): c is CardCurrent => !!c && c.slot_type === "posture")) : [];
      const reqCards = p ? (p.card_ids.map(id => data?.cards.find(c => c.id === id)).filter((c): c is CardCurrent => !!c && c.slot_type === "requirement")) : [];
      const totalChars = p ? countPresetChars(p, data.cards) : 0;
      body = `<div class="engine-sheet engine-preset-sheet"><header class="engine-sheet-head"><div><span class="engine-type-pill">${isActive ? '<span class="ns-dot ns-dot-red"></span>当前使用中' : '查看不改变在用预设'}</span><h2 class="engine-focus-title">${escape(p?.name || "预设库")}</h2></div><div class="engine-card-tools">${button("预设库", "find-preset")}${p ? button("改名", "rename", p.id) + button(isActive ? "停用当前预设" : `启用「${p.name}」`, "toggle", p.id, "btn-primary") : ""}${button("旧记录", "legacy")}</div></header>`;
      body += p ? `
        <section class="engine-preset-columns" aria-label="提示词组成">
          <div class="engine-slot-col">
            <div class="engine-slot-head">
              <span class="engine-slot-title"><span class="ns-dot ns-dot-blue"></span>说法卡（回应方式）</span>
              ${button("说法卡 · 查看", "preset-cards", "posture", "btn-quiet")}
            </div>
            <div class="engine-slot-list">
              ${postureCards.map((c, idx) => `<div class="engine-slot-card">${button(c.name, "open-preset-card", c.id, "engine-slot-card-name")}<div class="engine-slot-card-actions">${idx > 0 ? button("↑", "move-preset-card", `${c.id}:-1`, "btn-quiet") : ""}${idx < postureCards.length - 1 ? button("↓", "move-preset-card", `${c.id}:1`, "btn-quiet") : ""}${button("移除", "remove-preset-card", c.id, "btn-quiet")}</div></div>`).join("") || `<p class="engine-slot-empty">尚未选用说法卡</p>`}
            </div>
          </div>
          <div class="engine-slot-col">
            <div class="engine-slot-head">
              <span class="engine-slot-title"><span class="ns-dot ns-dot-green"></span>做法卡（按情形启用）</span>
              ${button("做法卡 · 查看", "preset-cards", "requirement", "btn-quiet")}
            </div>
            <div class="engine-slot-list">
              ${reqCards.map((c, idx) => `<div class="engine-slot-card">${button(c.name, "open-preset-card", c.id, "engine-slot-card-name")}<div class="engine-slot-card-actions">${idx > 0 ? button("↑", "move-preset-card", `${c.id}:-1`, "btn-quiet") : ""}${idx < reqCards.length - 1 ? button("↓", "move-preset-card", `${c.id}:1`, "btn-quiet") : ""}${button("移除", "remove-preset-card", c.id, "btn-quiet")}</div></div>`).join("") || `<p class="engine-slot-empty">尚未选用做法卡</p>`}
            </div>
          </div>
        </section>
        <div class="engine-sources"><section class="engine-custom-actions"><h3 class="sr-only">自定义提示词</h3><p class="sr-only">规定回应的方向与说话方式</p></section></div>
        <footer class="engine-quiet-foot">
          <span class="engine-flow-chain">发送结构：身份 → <b>说法卡 (${postureCards.length})</b> → 红线 → <b>做法卡 (${reqCards.length})</b> → 问题与材料</span>
          <span>${totalChars} / 12,000 字</span>
        </footer>
      ` : "<p>暂无预设。已有迁移数据会出现在预设库中。</p>";
      body += `</div>`;
    }

    page.innerHTML = `
      <div class="engine-state">${active ? `<span class="ns-dot ns-dot-red"></span>当前预设：${escape(active.name)}${active.card_ids.length ? "" : "（未附加自定义）"}｜所有项目共用｜下一轮开始使用` : "当前未启用预设，使用日常陪想"}</div>
      <div class="engine-workspace">
        <aside class="engine-sidebar">
          <nav class="engine-lib-tabs" aria-label="提示词引擎顶层导航">${button("卡片库", "cards-home")}${button("预设库", "presets-home")}${button("重新读取", "refresh", "", "btn-quiet")}</nav>
          ${cardsPage ? `<nav class="engine-types" aria-label="卡片库内部类型">${button("说法卡", "type", "posture")}${button("做法卡", "type", "requirement")}</nav>` : ""}
          ${renderSidebar(cardsPage)}
        </aside>
        <div class="engine-stage-wrap">
          <p class="engine-error" role="alert">${escape(message)}</p>
          <main class="engine-main" tabindex="0">${body}</main>
        </div>
      </div>
    `;

    if (warnings.size) {
      const notice = document.createElement("section");
      notice.dataset.engineWarnings = "";
      notice.setAttribute("aria-label", "预设库读取提示");
      notice.innerHTML = `<div role="status"><strong>预设库读取提示</strong><ul>${[...warnings].map(text => `<li>${escape(text)}</li>`).join("")}</ul></div>${button("关闭提示", "dismiss-warnings")}`;
      page.prepend(notice);
    }
    page.querySelector('[data-engine-action="cards-home"]')?.setAttribute("title", "查看当前卡片库");
    page.querySelector('[data-engine-action="cards-home"]')?.setAttribute("aria-pressed", String(cardsPage));
    page.querySelector('[data-engine-action="presets-home"]')?.setAttribute("aria-pressed", String(!cardsPage));
    page.querySelectorAll<HTMLElement>('[data-engine-action="type"]').forEach(b => b.setAttribute("aria-pressed", String(b.dataset.id === type)));

    if (mode === "card" && currentCard() && (!directEdit || directEdit.baseline.id !== currentCard()!.id)) {
      const card = currentCard()!;
      const header = page.querySelector('.engine-main header')!;
      const refs = document.createElement('div'); refs.className = 'engine-card-references';
      refs.innerHTML = `<small>引用它的预设：</small>${(data?.presets.filter(p => p.card_ids.includes(card.id)) || []).map(p => button(p.name, 'preset', p.id)).join(' ') || '<small>暂无</small>'}`;
      if (originPreset && data?.presets.some(p => p.id === originPreset)) header.querySelector('.engine-head-meta')?.insertAdjacentHTML('afterbegin', button('返回来源预设', 'origin-preset', originPreset, 'btn-quiet'));
      header.querySelector('.engine-card-tools')?.insertAdjacentHTML('beforeend', button("编辑", "direct-edit-card") + button("修改卡片", "modify-card", "", "btn-primary") + button("会话", "card-conversations") + button("试问记录", "trial-records") + button("更多", "card-more"));
      header.append(refs);
    }
    if (mode === "home" && data) {
      page.querySelector('.engine-main header .engine-card-tools')?.insertAdjacentHTML('beforeend', button("创建卡片", "create-card", "", "btn-primary") + button("待续创建会话", "pending-conversations"));
    }
    if (mode === 'preset' && data) {
      page.querySelector('.engine-main header .engine-card-tools')?.insertAdjacentHTML('beforeend', button('新建预设', 'new-preset') + (currentPreset() ? button('更多', 'preset-more') : ''));
      if (currentPreset()) page.querySelector('.engine-sources section')?.insertAdjacentHTML('beforeend', button('选择已有卡片', 'edit-preset') + button('创建卡片', 'preset-create-card'));
    }

    page.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("[data-direct-field]").forEach(el => {
      el.addEventListener("input", () => {
        if (!directEdit) return;
        const key = el.dataset.directField as keyof CardDraft;
        Object.assign(directEdit.draft, { [key]: el.value });
      });
    });

    renderedKey = `${mode}:${mode === 'home' ? type : selected}`;
    const main = page.querySelector<HTMLElement>('.engine-main')!;
    main.dataset.view = mode; main.scrollTop = scrollPositions.get(renderedKey) || 0;
  }

  async function refresh(): Promise<void> {
    const token = ++generation;
    try { const result = await api.read(); if (token !== generation) return; data = result; result.warnings.forEach(text => warnings.add(text)); message = ""; }
    catch (e) { if (token !== generation) return; data = null; message = `读取失败：${errorText(e)}`; }
    render();
  }

  function browse(kind: "card" | "preset"): void {
    const items = kind === "card" ? (data?.cards.filter(c => c.slot_type === type) || []) : data?.presets || [];
    const d = dialog(kind === "card" ? typeName(type) + " · 卡片库" : "预设库", '<label>搜索名称<input type="search" aria-label="搜索名称"></label><div data-results></div>');
    const input = d.querySelector("input")!;
    const list = d.querySelector("[data-results]")!;
    function update(): void { list.innerHTML = items.filter(x => x.name.includes(input.value.trim())).map(x => button(x.name, "select-" + kind, x.id)).join("") || "<p>没有匹配结果</p>"; }
    input.addEventListener("input", update); update();
    list.addEventListener("click", e => { const b = (e.target as HTMLElement).closest<HTMLButtonElement>("button"); if (!b) return; directEdit = null; selected = b.dataset.id!; mode = kind; originPreset = ""; if (kind === "preset") lastPreset = selected; d.close(); render(); page.querySelector<HTMLElement>('.engine-main')?.focus({ preventScroll: true }); });
    input.focus();
  }

  async function mutate(work: () => Promise<unknown>, d?: HTMLDialogElement): Promise<void> {
    if (mutation) return;
    mutation = true;
    d?.querySelectorAll<HTMLButtonElement>("button").forEach(b => { b.disabled = true; });
    const preventCancel = (e: Event): void => e.preventDefault(); d?.addEventListener("cancel", preventCancel);
    try { await work(); d?.close(); message = ""; await refresh(); }
    catch (e) {
      message = `操作未确认成功：${errorText(e)}。当前原文不作本地覆盖，请重新读取核对。`;
      if (d?.isConnected) { let error = d.querySelector<HTMLElement>("[data-error]"); if (!error) { error = document.createElement("p"); error.dataset.error = ""; error.setAttribute("role", "alert"); d.querySelector(".engine-dialog-body")!.append(error); } error.textContent = message; }
      render();
    } finally { mutation = false; d?.removeEventListener("cancel", preventCancel); d?.querySelectorAll<HTMLButtonElement>("button").forEach(b => { b.disabled = false; }); }
  }

  async function saveDirectEdit(): Promise<void> {
    if (!directEdit || mutation) return;
    const { baseline, draft } = directEdit;
    const trimmed: CardDraft = {
      slot_type: baseline.slot_type,
      name: draft.name.trim(),
      body: draft.body,
      ...(baseline.slot_type === "requirement" ? { use_when: (draft.use_when || "").trim(), avoid_when: (draft.avoid_when || "").trim() } : {}),
    };
    if (!trimmed.name || !trimmed.body.trim() || (baseline.slot_type === "requirement" && (!trimmed.use_when || !trimmed.avoid_when))) {
      message = "请填写卡名、正文和该类别需要的适用情形。"; render(); return;
    }
    if ([...trimmed.body].length > 2000 || [...(trimmed.use_when || "") + (trimmed.avoid_when || "")].length > 400) {
      message = "正文最多 2000 字，适用与不适用情形合计最多 400 字。"; render(); return;
    }
    const affected = data?.presets.filter(p => p.card_ids.includes(baseline.id)) || [];
    const impact = { preset_ids: affected.map(p => p.id), active_preset_id: data?.active_preset_id ?? null };
    if (!await confirmation(`保存对「${baseline.name}」的修改？只更新这一张卡，旧原文进入历史版本。引用预设：${affected.map(p => p.name).join("、") || "无"}。${affected.some(p => p.id === impact.active_preset_id) ? "在用预设下一轮使用新写法。" : "不会自动启用预设。"}`)) return;
    await mutate(async () => {
      const saved = await api.saveCard(baseline.id, baseline, impact, trimmed);
      directEdit = null; selected = saved.id; type = saved.slot_type; mode = "card";
    });
  }

  async function history(card: CardCurrent): Promise<void> {
    const baseline = structuredClone(card);
    const d = dialog("历史版本 · " + card.name, "<p>正在读取…</p>");
    try { const entries = await api.history(card.id); if (!d.isConnected) return;
      const body = d.querySelector(".engine-dialog-body")!;
      body.innerHTML = entries.map(h => `<details><summary>${escape(h.saved_at)} · ${escape(({ save: "保存", restore: "恢复", migrate: "迁移" })[h.action])}</summary><h3>${escape(h.name)}</h3>${content(h)}${button("回到这一版", "restore", String(h.seq))}</details>`).join("") || "<p>尚无历史版本。</p>";
      body.addEventListener("click", e => { const b = (e.target as HTMLElement).closest<HTMLButtonElement>('[data-engine-action="restore"]'); if (!b || mutation) return; const h = entries.find(x => x.seq === Number(b.dataset.id)); if (h) void restore(baseline, h, d); });
    } catch (e) { if (d.isConnected) d.querySelector(".engine-dialog-body")!.textContent = `历史读取失败：${errorText(e)}`; }
  }

  async function restore(baseline: CardCurrent, h: CardHistoryEntry, d: HTMLDialogElement): Promise<void> {
    const affected = data?.presets.filter(p => p.card_ids.includes(baseline.id)) || [];
    const yes = await confirmation(`将「${baseline.name}」回到 ${h.saved_at} 的写法？只恢复这一张卡，被替换原文保留在历史。引用预设：${affected.map(p => p.name).join("、") || "无"}。${affected.some(p => p.id === data?.active_preset_id) ? "在用预设下一轮使用恢复后的写法。" : "不会自动启用预设。"}`);
    if (!yes || !d.isConnected) return;
    const impact = affected.map(p => p.id).sort().join("\n");
    const activeId = data?.active_preset_id;
    await mutate(async () => {
      const latest = await api.read();
      const currentImpact = latest.presets.filter(p => p.card_ids.includes(baseline.id)).map(p => p.id).sort().join("\n");
      if (impact !== currentImpact || latest.active_preset_id !== activeId) throw new Error("引用关系或在用预设已变化，请关闭历史窗口后重新确认");
      return api.restore(baseline.id, h.seq, baseline, { preset_ids: affected.map(p => p.id), active_preset_id: activeId ?? null });
    }, d);
  }

  function rename(p: EnginePreset): void {
    const id = p.id, name = p.name;
    const d = dialog("预设改名", `<form><label>名称<input value="${escape(name)}" required></label><p>只改名称，不改变卡名单或在用状态。</p><button type="submit" class="btn-primary">保存名称</button></form>`);
    d.querySelector("form")!.addEventListener("submit", e => { e.preventDefault(); const next = d.querySelector("input")!.value.trim(); if (!next) return;
      void mutate(async () => { const latest = await api.read(); if (latest.presets.find(x => x.id === id)?.name !== name) throw new Error("原预设已被删除或改名，请重新查看"); await api.rename(id, next); }, d);
    });
  }

  async function copyCard(card: CardCurrent): Promise<void> {
    const baseline = structuredClone(card);
    await mutate(async () => {
      const copy = await api.copyCard(baseline.id, baseline);
      directEdit = null; selected = copy.id; type = copy.slot_type; mode = "card";
    });
  }

  async function deleteCard(card: CardCurrent): Promise<void> {
    const baseline = structuredClone(card);
    const affected = data?.presets.filter(p => p.card_ids.includes(card.id)) || [];
    const impact = { preset_ids: affected.map(p => p.id), active_preset_id: data?.active_preset_id ?? null };
    if (!await confirmation(`删除「${card.name}」？本卡的历史版本和会话也将删除。将从这些预设移出：${affected.map(p => p.name).join("、") || "无"}。${affected.some(p => p.id === impact.active_preset_id) ? "在用预设从下一轮不再带本卡，正在生成的回复不变。" : "不改变当前在用预设。"}`)) return;
    await mutate(async () => {
      await api.deleteCard(baseline.id, baseline, impact);
      if (selected === baseline.id) { directEdit = null; selected = ""; type = baseline.slot_type; mode = "home"; }
    });
  }

  async function legacy(): Promise<void> {
    const d = dialog("旧记录 · 只读", '<p>全部旧会话和旧试问只供回看，不可续聊或保存反馈。</p><div data-legacy-list aria-live="polite">正在读取旧记录…</div><div data-old-content aria-live="polite"></div>');
    const list = d.querySelector("[data-legacy-list]")!;
    const presets = new Map(data?.presets.map(p => [p.id, p.name]));
    async function load(): Promise<void> {
      list.textContent = "正在读取旧记录…";
      try {
        const index = await api.legacyIndex(); if (!d.isConnected) return;
        try { const deleted = await api.deletedPresets(); for (const p of deleted.records) if (!presets.has(p.preset_id)) deletedNames.set(p.preset_id, p.name); }
        catch (e) { index.warnings.push(`已删除预设名称读取失败：${errorText(e)}`); }
        if (!d.isConnected) return;
        list.replaceChildren();
        if (index.warnings.length) {
          const warning = document.createElement("div"); warning.setAttribute("role", "alert");
          const heading = document.createElement("p"); heading.textContent = "部分旧记录未能读取，以下列表可能不完整："; warning.append(heading);
          const items = document.createElement("ul");
          for (const text of index.warnings) { const item = document.createElement("li"); item.textContent = text; items.append(item); }
          warning.append(items); list.append(warning);
        }
        if (!index.records.length) { const empty = document.createElement("p"); empty.textContent = index.warnings.length ? "暂无可读取的旧记录。" : "暂无旧记录。"; list.append(empty); }
        for (const group of ["现存预设", "已删除预设", "未归属"] as const) {
          const records = index.records.filter(r => (r.preset_id === null ? "未归属" : presets.has(r.preset_id) ? "现存预设" : "已删除预设") === group);
          const section = document.createElement("section"); section.dataset.legacyGroup = group;
          const heading = document.createElement("h3"); heading.textContent = `${group} · ${records.length}`; section.append(heading);
          for (const r of records) {
            const row = document.createElement("p");
            const b = document.createElement("button"); b.type = "button";
            b.textContent = `${r.kind === "trial" ? "旧试问" : "旧会话"} · ${r.title || "未命名记录"}`;
            b.addEventListener("click", () => { void openOld(r.id, r.kind, d); }); row.append(b);
            if (r.preset_id !== null) { const owner = document.createElement("small"); owner.textContent = ` · ${presets.get(r.preset_id) ?? deletedNames.get(r.preset_id) ?? `原预设编号：${r.preset_id}`}`; row.append(owner); }
            section.append(row);
          }
          if (!records.length) { const empty = document.createElement("p"); empty.textContent = "暂无可读取的旧记录。"; section.append(empty); }
          list.append(section);
        }
      } catch (e) {
        if (!d.isConnected) return;
        const error = document.createElement("p"); error.setAttribute("role", "alert"); error.textContent = `旧记录读取失败：${errorText(e)}`;
        const retry = document.createElement("button"); retry.type = "button"; retry.textContent = "重新读取旧记录"; retry.addEventListener("click", () => { void load(); });
        list.replaceChildren(error, retry);
      }
    }
    const deletedNames = new Map<string, string>();
    await load();
  }

  let oldRequest = 0;
  async function openOld(id: string, kind: string, d: HTMLDialogElement): Promise<void> {
    const request = ++oldRequest; const target = d.querySelector("[data-old-content]")!; target.textContent = "正在读取…";
    try { const text = kind === "trial" ? await trialGet(id, services.call).then(r => `${r.chain_name}\n问题：${r.question}\n回复：${r.reply_text}\n反馈：${r.feedback || "（无）"}`) : await makingConversationLoad(id, services.call).then(r => r.turns.map(t => `${t.role === "user" ? "用户" : "提示词助手"}：${t.text}`).join("\n\n")); if (!d.isConnected || request !== oldRequest) return; const pre = document.createElement("pre"); pre.className = "engine-original"; pre.textContent = text; target.replaceChildren(pre); } catch (e) { if (d.isConnected && request === oldRequest) target.textContent = `读取失败：${errorText(e)}`; }
  }

  page.addEventListener("click", e => {
    const b = (e.target as HTMLElement).closest<HTMLButtonElement>("[data-engine-action]"); if (!b) return;
    const id = b.dataset.id || "";
    switch (b.dataset.engineAction) {
      case 'new-preset': case 'edit-preset': {
        if (!data) break;
        const preset = b.dataset.engineAction === 'edit-preset' ? currentPreset() : null;
        const baseline = [...(preset?.card_ids || [])];
        const d = dialog(preset ? '选择已有卡片 · ' + preset.name : '新建预设', '');
        mountPresetEditor(d, structuredClone(data), preset || null, async (name, ids) => {
          const saved = preset ? await api.setPresetCards(preset.id, baseline, ids) : await api.createPreset(name, ids);
          selected = lastPreset = saved.id; mode = 'preset'; await refresh();
        }); break;
      }
      case 'preset-create-card': { const d = dialog('创建卡片 · 选择固定类别', button('说法卡', 'new-slot', 'posture') + button('做法卡', 'new-slot', 'requirement')); d.addEventListener('click', ev => { const b = (ev.target as HTMLElement).closest<HTMLButtonElement>('[data-engine-action="new-slot"]'); if (!b) return; d.close(); void conversations.create(b.dataset.id as CardCurrent['slot_type']).catch(e => { message = errorText(e); render(); }); }); break; }
      case 'preset-more': { const p = currentPreset(); if (!p) break; const d = dialog('预设操作 · ' + p.name, button('删除预设', 'delete-preset')); d.addEventListener('click', ev => { if (!(ev.target as HTMLElement).closest('[data-engine-action="delete-preset"]')) return; d.close(); void (async () => { if (await confirmation(`删除「${p.name}」？只删除这一组合方式，卡保留在卡片库；它的旧对话与旧试问记录保留可查看。${p.id === data?.active_preset_id ? '下一轮回到日常陪想。' : ''}`)) await mutate(() => api.deletePreset(p.id)); })(); }); break; }
      case "open-card": {
        const target = data?.cards.find(c => c.id === id);
        if (!target) break;
        directEdit = null; originPreset = ""; selected = target.id; type = target.slot_type; mode = "card"; render();
        break;
      }
      case "open-preset-card": {
        const p = currentPreset();
        const target = data?.cards.find(c => c.id === id);
        if (!target) break;
        directEdit = null; originPreset = p?.id || ""; selected = target.id; type = target.slot_type; mode = "card"; render();
        break;
      }
      case "remove-preset-card": {
        const p = currentPreset();
        if (!p || mutation) break;
        const baseline = [...p.card_ids];
        const nextIds = baseline.filter(cid => cid !== id);
        void mutate(() => api.setPresetCards(p.id, baseline, nextIds));
        break;
      }
      case "move-preset-card": {
        const p = currentPreset();
        if (!p || !data || mutation) break;
        const [cardId, dirStr] = id.split(":");
        const delta = Number(dirStr);
        const card = data.cards.find(c => c.id === cardId);
        if (!card || !delta) break;
        const baseline = [...p.card_ids];
        const sameSlot = baseline.filter(cid => data?.cards.find(c => c.id === cid)?.slot_type === card.slot_type);
        const peerId = sameSlot[sameSlot.indexOf(cardId) + delta];
        if (!peerId) break;
        const nextIds = [...baseline];
        const i = nextIds.indexOf(cardId), j = nextIds.indexOf(peerId);
        if (i >= 0 && j >= 0) {
          [nextIds[i], nextIds[j]] = [nextIds[j], nextIds[i]];
          void mutate(() => api.setPresetCards(p.id, baseline, nextIds));
        }
        break;
      }
      case "direct-edit-card": {
        const c = currentCard();
        if (!c) break;
        directEdit = {
          baseline: structuredClone(c),
          draft: { slot_type: c.slot_type, name: c.name, body: c.body, use_when: c.use_when ?? "", avoid_when: c.avoid_when ?? "" },
        };
        message = ""; render();
        page.querySelector<HTMLInputElement>('[data-direct-field="name"]')?.focus();
        break;
      }
      case "cancel-direct-edit": directEdit = null; message = ""; render(); break;
      case "save-direct-edit": void saveDirectEdit(); break;
      case "origin-preset": directEdit = null; selected = id; mode = "preset"; originPreset = ""; render(); page.querySelector<HTMLElement>('.engine-main')?.focus({ preventScroll: true }); break;
      case "trial-records": { const c = currentCard(); if (!c) break; const d = dialog('试问记录', '<p>正在读取…</p>'); void api.trialRecords(c.id).then(result => { if (d.isConnected) d.querySelector('.engine-dialog-body')!.innerHTML = `<p role="alert">${result.warnings.map(escape).join('\n')}</p>` + (result.records.map(r => `<article><h3>问题</h3><p class="engine-original">${escape(r.question)}</p><h3>回复</h3><p class="engine-original">${escape(r.answer)}</p></article>`).join('') || '<p>尚无试问记录</p>'); }).catch(e => { if (d.isConnected) d.querySelector('.engine-dialog-body')!.textContent = errorText(e); }); break; }
      case "card-more": {
        const card = currentCard(); if (!card) break;
        const d = dialog("卡片操作 · " + card.name, button("复制卡片", "copy-card") + button("删除卡片", "delete-card"));
        d.addEventListener('click', ev => { const action = (ev.target as HTMLElement).closest<HTMLButtonElement>('[data-engine-action]')?.dataset.engineAction; if (!action || mutation) return; d.close(); if (action === 'copy-card') void copyCard(card); if (action === 'delete-card') void deleteCard(card); });
        break;
      }
      case "create-card": void conversations.create(type).catch(e => { message = errorText(e); render(); }); break;
      case "modify-card": { const c = currentCard(); if (c) void conversations.create(c.slot_type, c).catch(e => { message = errorText(e); render(); }); break; }
      case "card-conversations": { const c = currentCard(); if (c) void conversations.browse({ kind: "card", card_id: c.id }); break; }
      case "pending-conversations": void conversations.browse({ kind: "pending" }); break;
      case "copy-card": { const c = currentCard(); if (c && !mutation) void copyCard(c); break; }
      case "delete-card": { const c = currentCard(); if (c && !mutation) void deleteCard(c); break; }
      case "dismiss-warnings": warnings.clear(); render(); page.querySelector<HTMLButtonElement>('[data-engine-action="refresh"]')?.focus(); break;
      case "refresh": void refresh(); break;
      case "cards-home": directEdit = null; mode = "home"; render(); break;
      case "type": directEdit = null; type = id as CardCurrent["slot_type"]; mode = "home"; render(); break;
      case "presets-home": directEdit = null; mode = "preset"; selected = data?.presets.find(p => p.id === lastPreset)?.id || data?.presets[0]?.id || ""; render(); break;
      case "find-card": browse("card"); break;
      case "find-preset": browse("preset"); break;
      case "preset": directEdit = null; selected = id; lastPreset = id; mode = "preset"; render(); break;
      case "history": { const c = currentCard(); if (c) void history(c); break; }
      case "rename": { const p = currentPreset(); if (p) rename(p); break; }
      case "toggle": { const p = currentPreset(); if (!p || mutation) break; const stop = p.id === data?.active_preset_id; void (async () => { if (await confirmation(stop ? `停用「${p.name}」？下一轮回到日常陪想。` : `启用「${p.name}」？所有项目从下一轮使用，正在生成的回复不变。`)) await mutate(async () => { const latest = await api.read(); if (stop && latest.active_preset_id !== p.id) throw new Error("在用预设已变化，请重新确认"); return stop ? api.deactivate() : api.activate(p.id); }); })(); break; }
      case "preset-cards": { const p = currentPreset(); if (!p) break; const cards = (data?.cards || []).filter(c => p.card_ids.includes(c.id) && c.slot_type === id); const d = dialog(typeName(id as CardCurrent["slot_type"]) + ` · ${cards.length} 张`, cards.map(c => button(c.name, "read-card", c.id)).join("") || "<p>尚未选用此类卡。</p>"); d.addEventListener("click", ev => { const row = (ev.target as HTMLElement).closest<HTMLButtonElement>('[data-engine-action="read-card"]'); if (!row) return; directEdit = null; originPreset = p.id; selected = row.dataset.id!; mode = "card"; type = currentCard()!.slot_type; d.close(); render(); page.querySelector<HTMLElement>('.engine-main')?.focus({ preventScroll: true }); }); break; }
      case "legacy": void legacy(); break;
      case "learn": {
        const isSay = type === "posture";
        const texts: Record<string, string> = {
          use: isSay
            ? "说法卡表达你希望 AI 每轮以怎样的声音与姿态陪你讨论，没有适用情形字段；判断权仍留给你。"
            : "做法卡写明什么情况下用、什么情况下不用，以及遇到时怎样提供观察。是否在本轮使用由 AI 判断。",
          example: isSay
            ? "例子：用温和而直接的语气回应。先回答我在意的问题，再给出有依据的可能性；底线不换皮，不替我作判断。"
            : "例子：讨论人物台词时，观察话语与行动之间的差异；只核对事实时不使用。提出可能的潜台词并说明依据。",
          position: isSay
            ? "说法卡位于身份之后、红线之前，每轮发送正文；不能覆盖红线，也不代表模型的思考先后。"
            : "做法卡位于红线之后，发送卡名、适用与不适用情形及正文；位置不等于思考优先级。",
        };
        dialog(typeName(type), `<p>${texts[id] || texts.use}</p>`);
        break;
      }
    }
  });
  render(); void refresh();
  return { refresh };
}
