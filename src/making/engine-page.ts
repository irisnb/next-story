import type { MakingDom } from "../dom.ts";
import { confirmInApp } from "../app-confirm.ts";
import { makingConversationLoad, trialGet, type InvokeFn, type ListenFn } from "../project-api.ts";
import { setupCardConversations } from "./engine-conversation.ts";
import { keepDialogTabFocus } from "./engine-dialog-focus.ts";
import { mountPresetEditor } from "./engine-preset-editor.ts";
import { engineApi, type CardCurrent, type CardHistoryEntry, type EngineLibrary, type EnginePreset } from "./engine-api.ts";

const escape = (value: unknown): string => String(value ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const button = (text: string, action: string, id = ""): string => `<button type="button" data-engine-action="${action}" data-id="${escape(id)}">${escape(text)}</button>`;
const typeName = (type: CardCurrent["slot_type"]): string => type === "posture" ? "说法卡" : "做法卡";
const errorText = (e: unknown): string => e instanceof Error ? e.message : String(e);

/** Card library and single-card sessions; legacy records remain read-only. */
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
  const scrollPositions = new Map<string, number>();
  let generation = 0;
  let mutation = false;
  let message = "";
  const warnings = new Set<string>();
  root.classList.add("engine-stage-two");
  // Old mounts were resolved by getAppDom, but must not remain interactive after migration.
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
    d.addEventListener("close", () => { dialogs.delete(d); d.remove(); if (origin?.isConnected) origin.focus({ preventScroll: true }); else page.querySelector<HTMLElement>(".engine-main")?.focus({ preventScroll: true }); });
    keepDialogTabFocus(d);
    document.body.append(d); dialogs.add(d); d.showModal(); return d;
  }
  const confirmation = (body: string): Promise<boolean> => services.confirm
    ? services.confirm(body) : confirmInApp({ title: "确认操作", body, confirmLabel: "确认" });
  const conversations = setupCardConversations({ ...services, dialog, confirm: confirmation, library: () => data,
    saved: async card => { selected = card.id; type = card.slot_type; mode = "card"; await refresh(); } });
  function currentCard(): CardCurrent | undefined { return data?.cards.find(c => c.id === selected); }
  function currentPreset(): EnginePreset | undefined { return data?.presets.find(p => p.id === selected); }
  function content(c: Pick<CardCurrent, "slot_type" | "body" | "use_when" | "avoid_when">): string {
    return `${c.slot_type === "requirement" ? `<h3>什么情况下用</h3><p class="engine-original">${escape(c.use_when || "（未说明）")}</p><h3>什么情况下不用</h3><p class="engine-original">${escape(c.avoid_when || "（未说明）")}</p>` : ""}<h3>正文</h3><p class="engine-original">${escape(c.body || "（无正文）")}</p>`;
  }
  function render(): void {
    const previousMain = page.querySelector<HTMLElement>('.engine-main');
    if (previousMain && renderedKey) scrollPositions.set(renderedKey, previousMain.scrollTop);
    const active = data?.presets.find(p => p.id === data?.active_preset_id);
    const cardsPage = mode !== "preset";
    let body: string;
    if (!data) body = `<p>${message ? "预设库暂不可用，请重试读取。" : "正在读取提示词引擎…"}</p>`;
    else if (mode === "home") body = `<header><h2>${typeName(type)}</h2><button type="button" data-engine-action="find-card" title="查看当前卡片库">卡片库</button></header><div class="engine-home-nodes">${button(type === "posture" ? "用法 · 每轮的回应方式" : "用法 · 遇到明确情形时的方法", "learn", "use")}${button("例子 · 点开了解", "learn", "example")}${button(type === "posture" ? "位置 · 身份之后，红线之前" : "位置 · 红线之后", "learn", "position")}</div><p>两类卡都会发送给 AI；这是给模型的要求，不保证每次遵从。选择卡片后可查看完整原文与历史。</p>`;
    else if (mode === "card") {
      const c = currentCard();
      body = c ? `<header><div>${button("返回" + typeName(c.slot_type) + "主页", "type", c.slot_type)}<h2>${escape(c.name)}</h2><small>${typeName(c.slot_type)} · 当前原文 · 只读</small></div>${button("历史版本", "history", c.id)}</header><p class="engine-position">${c.slot_type === "posture" ? "身份 → 【本卡：说法卡】 → 红线 → 做法卡" : "身份 → 说法卡 → 红线 → 【本卡：做法卡】"}</p>${content(c)}<h3>引用此卡的预设</h3><p>${data.presets.filter(p => p.card_ids.includes(c.id)).map(p => button(p.name, "preset", p.id)).join(" ") || "尚未被预设选用"}</p>` : "<p>这张卡已不存在，请重新打开卡片库。</p>";
    } else {
      const p = currentPreset();
      body = `<header><div><h2>${escape(p?.name || "预设库")}</h2><small>查看不改变在用预设</small></div><div>${button("预设库", "find-preset")}${p ? button("改名", "rename", p.id) + button(p.id === data.active_preset_id ? "停用当前预设" : `启用「${p.name}」`, "toggle", p.id) : ""}${button("旧记录", "legacy")}</div></header>`;
      body += p ? `<h3>提示词组成</h3><div class="engine-graph"><div class="engine-sources"><section><h3>自定义提示词</h3><p>规定回应的方向与说话方式</p>${button("说法卡 · 查看", "preset-cards", "posture")}${button("做法卡 · 查看", "preset-cards", "requirement")}</section><section><h3>公用基础提示词</h3><p>身份、红线与基本立场 · 只读</p></section><section><h3>本次问题与材料</h3><p>提问时自动加入获准材料</p></section></div><span aria-hidden="true">→</span><div class="engine-assemble">组装</div><span aria-hidden="true">→</span><div>完整提示词</div></div><p>连线表示来源汇入，不代表卡片执行顺序或 AI 内部思考过程。</p>` : "<p>暂无预设。已有迁移数据会出现在预设库中。</p>";
    }
    page.innerHTML = `<div class="engine-state">${active ? `当前预设：${escape(active.name)}${active.card_ids.length ? "" : "（未附加自定义）"}｜所有项目共用｜下一轮开始使用` : "当前未启用预设，使用日常陪想"}</div><nav aria-label="提示词引擎顶层导航">${button("卡片库", "cards-home")}${button("预设库", "presets-home")}${button("重新读取", "refresh")}</nav>${cardsPage ? `<nav class="engine-types" aria-label="卡片库内部类型">${button("说法卡", "type", "posture")}${button("做法卡", "type", "requirement")}</nav>` : ""}<p class="engine-error" role="alert">${escape(message)}</p><main class="engine-main" tabindex="0">${body}</main>`;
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
    if (mode === "card" && currentCard()) {
      const card = currentCard()!;
      const header = page.querySelector('.engine-main header')!;
      const refs = document.createElement('div'); refs.className = 'engine-card-references';
      refs.innerHTML = `<small>引用它的预设：</small>${(data?.presets.filter(p => p.card_ids.includes(card.id)) || []).map(p => button(p.name, 'preset', p.id)).join(' ') || '<small>暂无</small>'}`;
      // References belong to the fixed object header, not the end of the manuscript.
      const oldHeading = page.querySelector('.engine-main > h3:last-of-type');
      if (oldHeading?.textContent === '引用此卡的预设') { oldHeading.nextElementSibling?.remove(); oldHeading.remove(); }
      header.append(refs);
      if (originPreset && data?.presets.some(p => p.id === originPreset)) header.querySelector('div')?.insertAdjacentHTML('afterbegin', button('返回来源预设', 'origin-preset', originPreset));
      const tools = document.createElement("div"); tools.className = "engine-card-tools";
      tools.innerHTML = button("修改卡片", "modify-card") + button("会话", "card-conversations") + button("试问记录", "trial-records") + button("更多", "card-more");
      page.querySelector(".engine-main header")?.append(tools);
    }
    if (mode === "home" && data) page.querySelector('.engine-main header')?.insertAdjacentHTML('beforeend', button("创建卡片", "create-card") + button("待续创建会话", "pending-conversations"));
    if (mode === 'preset' && data) {
      page.querySelector('.engine-main header')?.insertAdjacentHTML('beforeend', button('新建预设', 'new-preset') + (currentPreset() ? button('更多', 'preset-more') : ''));
      if (currentPreset()) page.querySelector('.engine-sources section')?.insertAdjacentHTML('beforeend', button('选择已有卡片', 'edit-preset') + button('创建卡片', 'preset-create-card'));
    }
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
    list.addEventListener("click", e => { const b = (e.target as HTMLElement).closest<HTMLButtonElement>("button"); if (!b) return; selected = b.dataset.id!; mode = kind; originPreset = ""; if (kind === "preset") lastPreset = selected; d.close(); render(); page.querySelector<HTMLElement>('.engine-main')?.focus({ preventScroll: true }); });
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
    const d = dialog("预设改名", `<form><label>名称<input value="${escape(name)}" required></label><p>只改名称，不改变卡名单或在用状态。</p><button type="submit">保存名称</button></form>`);
    d.querySelector("form")!.addEventListener("submit", e => { e.preventDefault(); const next = d.querySelector("input")!.value.trim(); if (!next) return;
      void mutate(async () => { const latest = await api.read(); if (latest.presets.find(x => x.id === id)?.name !== name) throw new Error("原预设已被删除或改名，请重新查看"); await api.rename(id, next); }, d);
    });
  }
  async function copyCard(card: CardCurrent): Promise<void> {
    const baseline = structuredClone(card);
    await mutate(async () => {
      const copy = await api.copyCard(baseline.id, baseline);
      selected = copy.id; type = copy.slot_type; mode = "card";
    });
  }
  async function deleteCard(card: CardCurrent): Promise<void> {
    const baseline = structuredClone(card);
    const affected = data?.presets.filter(p => p.card_ids.includes(card.id)) || [];
    const impact = { preset_ids: affected.map(p => p.id), active_preset_id: data?.active_preset_id ?? null };
    if (!await confirmation(`删除「${card.name}」？本卡的历史版本和会话也将删除。将从这些预设移出：${affected.map(p => p.name).join("、") || "无"}。${affected.some(p => p.id === impact.active_preset_id) ? "在用预设从下一轮不再带本卡，正在生成的回复不变。" : "不改变当前在用预设。"}`)) return;
    await mutate(async () => {
      await api.deleteCard(baseline.id, baseline, impact);
      if (selected === baseline.id) { selected = ""; type = baseline.slot_type; mode = "home"; }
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
  page.addEventListener("click", e => { const b = (e.target as HTMLElement).closest<HTMLButtonElement>("[data-engine-action]"); if (!b) return; const id = b.dataset.id || "";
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
      case "origin-preset": selected = id; mode = "preset"; originPreset = ""; render(); page.querySelector<HTMLElement>('.engine-main')?.focus({ preventScroll: true }); break;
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
      case "cards-home": mode = "home"; render(); break;
      case "type": type = id as CardCurrent["slot_type"]; mode = "home"; render(); break;
      case "presets-home": mode = "preset"; selected = data?.presets.find(p => p.id === lastPreset)?.id || data?.presets[0]?.id || ""; render(); break;
      case "find-card": browse("card"); break;
      case "find-preset": browse("preset"); break;
      case "preset": selected = id; lastPreset = id; mode = "preset"; render(); break;
      case "history": { const c = currentCard(); if (c) void history(c); break; }
      case "rename": { const p = currentPreset(); if (p) rename(p); break; }
      case "toggle": { const p = currentPreset(); if (!p || mutation) break; const stop = p.id === data?.active_preset_id; void (async () => { if (await confirmation(stop ? `停用「${p.name}」？下一轮回到日常陪想。` : `启用「${p.name}」？所有项目从下一轮使用，正在生成的回复不变。`)) await mutate(async () => { const latest = await api.read(); if (stop && latest.active_preset_id !== p.id) throw new Error("在用预设已变化，请重新确认"); return stop ? api.deactivate() : api.activate(p.id); }); })(); break; }
      case "preset-cards": { const p = currentPreset(); if (!p) break; const cards = (data?.cards || []).filter(c => p.card_ids.includes(c.id) && c.slot_type === id); const d = dialog(typeName(id as CardCurrent["slot_type"]) + ` · ${cards.length} 张`, cards.map(c => button(c.name, "read-card", c.id)).join("") || "<p>尚未选用此类卡。</p>"); d.addEventListener("click", ev => { const row = (ev.target as HTMLElement).closest<HTMLButtonElement>('[data-engine-action="read-card"]'); if (!row) return; originPreset = p.id; selected = row.dataset.id!; mode = "card"; type = currentCard()!.slot_type; d.close(); render(); page.querySelector<HTMLElement>('.engine-main')?.focus({ preventScroll: true }); }); break; }
      case "legacy": void legacy(); break;
      case "learn": dialog(typeName(type), `<p>${type === "posture" ? "说法卡表达每轮回应的方式，位于身份之后、红线之前。例子：温和、直接，先回应疑问，不替用户判断。" : "做法卡写清适用与不适用情形，位于红线之后。例子：讨论台词时观察言外之意，核对事实时不使用。"}</p>`); break;
    }
  });
  render(); void refresh();
  return { refresh };
}
