import type { MakingDom } from "../dom.ts";
import { confirmInApp } from "../app-confirm.ts";
import type { InvokeFn, ListenFn } from "../project-api.ts";
import { setupCardConversations, type CardDockRuntime } from "./engine-conversation.ts";
import { keepDialogTabFocus } from "./engine-dialog-focus.ts";
import { mountPresetEditor } from "./engine-preset-editor.ts";
import {
  engineApi,
  type CardCurrent,
  type CardDraft,
  type CardHistoryEntry,
  type CardSessionSummary,
  type EngineLibrary,
  type EnginePreset,
  type TrialFocus,
} from "./engine-api.ts";

const escape = (value: unknown): string =>
  String(value ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const button = (text: string, action: string, id = "", cls = ""): string =>
  `<button type="button"${cls ? ` class="${cls}"` : ""} data-engine-action="${action}" data-id="${escape(id)}">${escape(text)}</button>`;
const typeName = (type: CardCurrent["slot_type"]): string => (type === "posture" ? "说法卡" : "做法卡");
const errorText = (e: unknown): string => (e instanceof Error ? e.message : String(e));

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

const FIXED_NODE_DETAILS: Record<"identity" | "guardrails" | "materials", { title: string; desc: string }> = {
  identity: {
    title: "① 身份与基本立场（系统固定 · 只读）",
    desc: "告诉 AI 它是辅助剧本创作的陪想搭档，陪你一起看清故事、展开思路，而不是代写机器。",
  },
  guardrails: {
    title: "③ 永久红线（系统固定 · 不可覆盖）",
    desc: "永远不直接改你的文档、不把假设冒充作品事实、不替你作无依据的裁决、判断权永远归你。无论说法卡怎么写，都无法突破这一层。",
  },
  materials: {
    title: "⑤ 本次问题与故事材料（每轮自动组装 · 只读）",
    desc: "你发出的问题、选区重点提示、关注文档现场内容，以及你授权补读的故事材料。",
  },
};

interface EditState {
  mode: "edit" | "create";
  baseline: CardCurrent | null;
  draft: CardDraft;
  initialSnapshot: string;
  attachPresetId?: string;
  pendingSessionId?: string;
}

/** Prompt Engine v8: 5-stage visual structure diagram, 0px-jump topbar, dual independent scroll panes, draft-in-list, right dock (试问 / AI 陪改) & comparison drawer. */
export function setupEnginePage(
  dom: MakingDom,
  services: {
    call?: InvokeFn;
    listen?: ListenFn;
    trialFocus?: () => TrialFocus | null;
    trialFocusTitle?: () => string | null;
    confirm?: (message: string) => Promise<boolean>;
  } = {},
) {
  const root = dom.moduleRoot;
  const api = engineApi(services.call);
  let data: EngineLibrary | null = null;
  let pendingDrafts: CardSessionSummary[] = [];

  // Default lands on presets!
  let lib: "presets" | "cards" = "presets";
  let selectedPresetId = "";
  let selectedCardId = "";
  let selectedDraftId = "";
  let originPresetId = "";

  // Preset visual diagram interactive state
  let activeNodeDetail: "identity" | "guardrails" | "materials" | null = null;
  let highlightSlot: CardCurrent["slot_type"] | null = null;

  // Card sidebar multi-card state
  let cardSearch = "";
  let cardFilter: "all" | "posture" | "requirement" = "all";
  const collapsed: Record<CardCurrent["slot_type"], boolean> = { posture: false, requirement: false };

  // Editing, right dock ("trial" | "assist"), card menu & comparison drawer
  let editing: EditState | null = null;
  let dockMode: "trial" | "assist" | null = null;
  let activeRuntime: CardDockRuntime | null = null;
  let openCardMenu = false;
  let drawer: { kind: "history" | "sessions" | "trials"; card: CardCurrent } | null = null;

  let generation = 0;
  let mutation = false;
  let message = "";
  const warnings = new Set<string>();
  const dialogs = new Set<HTMLDialogElement>();

  root.classList.add("engine-stage-two");
  root.replaceChildren();
  const page = document.createElement("div");
  page.className = "engine-page";
  root.append(page);

  function dialog(title: string, body: string): HTMLDialogElement {
    const origin = document.activeElement as HTMLElement | null;
    const d = document.createElement("dialog");
    d.className = "engine-dialog";
    d.setAttribute("aria-label", title);
    d.innerHTML = `<header><h2>${escape(title)}</h2><button type="button" class="btn-quiet" data-close>关闭</button></header><div class="engine-dialog-body">${body}</div>`;
    d.querySelector("[data-close]")!.addEventListener("click", () => d.close());
    d.addEventListener("close", () => {
      dialogs.delete(d);
      d.remove();
      if (origin?.isConnected) origin.focus({ preventScroll: true });
      else page.querySelector<HTMLElement>(".engine-main")?.focus({ preventScroll: true });
    });
    keepDialogTabFocus(d);
    document.body.append(d);
    dialogs.add(d);
    d.showModal();
    return d;
  }

  const confirmation = (body: string, danger = false): Promise<boolean> =>
    services.confirm
      ? services.confirm(body)
      : confirmInApp({ title: "确认操作", body, confirmLabel: danger ? "确认删除" : "确认", danger });

  const conversations = setupCardConversations({
    call: services.call,
    listen: services.listen,
    trialFocus: services.trialFocus,
    trialFocusTitle: services.trialFocusTitle,
    confirm: confirmation,
    library: () => data,
    onDraftReady: (draft, runtime) => {
      const card = runtime.record.card_id ? data?.cards.find(c => c.id === runtime.record.card_id) ?? null : null;
      if (!editing) {
        editing = {
          mode: card ? "edit" : "create",
          baseline: card ? structuredClone(card) : null,
          draft: structuredClone(draft),
          initialSnapshot: JSON.stringify(draft),
          pendingSessionId: runtime.owner.kind === "pending" ? runtime.record.id : undefined,
        };
      } else {
        editing.draft = structuredClone(draft);
      }
      render();
    },
    onStateChange: () => {
      void refreshPendingDrafts();
    },
  });

  function currentCard(): CardCurrent | undefined {
    return data?.cards.find(c => c.id === selectedCardId);
  }
  function currentPreset(): EnginePreset | undefined {
    return data?.presets.find(p => p.id === selectedPresetId);
  }
  function isEditDirty(): boolean {
    if (!editing) return false;
    return JSON.stringify(editing.draft) !== editing.initialSnapshot;
  }
  async function cleanupEmptyPendingDraft(): Promise<void> {
    if (!selectedDraftId || !activeRuntime || activeRuntime.record.id !== selectedDraftId) return;
    const hasTurns = activeRuntime.record.turns.length > 0;
    const hasText = editing ? !!(editing.draft.name.trim() || editing.draft.body.trim() || (editing.draft.use_when || "").trim() || (editing.draft.avoid_when || "").trim()) : false;
    if (!hasTurns && !hasText) {
      const id = selectedDraftId;
      selectedDraftId = "";
      activeRuntime = null;
      try {
        await conversations.deleteSession({ kind: "pending" }, id);
        await refreshPendingDrafts();
      } catch { /* ignore */ }
    }
  }
  async function guardUnsavedEdit(): Promise<boolean> {
    if (!isEditDirty()) {
      await cleanupEmptyPendingDraft();
      return true;
    }
    const ok = await confirmation("当前编辑尚未保存，离开将放弃本次未保存改动。确认离开？");
    if (ok) await cleanupEmptyPendingDraft();
    return ok;
  }
  function runAfterGuard(fn: () => void): void {
    if (!isEditDirty() && !selectedDraftId) {
      fn();
      return;
    }
    void guardUnsavedEdit().then(ok => {
      if (ok) fn();
    });
  }

  function ensureSelections(): void {
    if (!data) return;
    if (!data.presets.some(p => p.id === selectedPresetId)) {
      selectedPresetId = data.active_preset_id && data.presets.some(p => p.id === data!.active_preset_id)
        ? data.active_preset_id
        : data.presets[0]?.id || "";
    }
    if (!data.cards.some(c => c.id === selectedCardId)) {
      selectedCardId = data.cards[0]?.id || "";
    }
    if (selectedDraftId && !pendingDrafts.some(d => d.id === selectedDraftId)) {
      selectedDraftId = "";
    }
  }

  async function refreshPendingDrafts(): Promise<void> {
    try {
      const res = await api.conversations({ kind: "pending" });
      pendingDrafts = res.records;
      renderSidebarListOnly();
    } catch {
      /* non-fatal */
    }
  }

  async function refresh(): Promise<void> {
    const token = ++generation;
    try {
      const [result, pendingRes] = await Promise.all([
        api.read(),
        api.conversations({ kind: "pending" }).catch(() => ({ records: [] as CardSessionSummary[], warnings: [] })),
      ]);
      if (token !== generation) return;
      data = result;
      pendingDrafts = pendingRes.records;
      result.warnings.forEach(text => warnings.add(text));
      message = "";
      ensureSelections();
    } catch (e) {
      if (token !== generation) return;
      data = null;
      message = `读取失败：${errorText(e)}`;
    }
    render();
  }

  function activePresetCardSet(): Set<string> {
    const active = data?.presets.find(p => p.id === data?.active_preset_id);
    return new Set(active?.card_ids || []);
  }

  function renderSidebarControlsHtml(): string {
    if (!data || lib !== "cards") return "";
    const showControls = data.cards.length > 6 || !!cardSearch || cardFilter !== "all";
    if (!showControls) return "";
    const fCls = (val: typeof cardFilter) => `engine-filter-btn${cardFilter === val ? " is-active" : ""}`;
    return `
      <div class="engine-sidebar-controls">
        <input type="search" class="engine-sidebar-search" data-card-search value="${escape(cardSearch)}" placeholder="搜索卡名…" aria-label="搜索卡名" />
        <div class="engine-filter-bar" role="group" aria-label="筛选卡片类别">
          <button type="button" class="${fCls("all")}" data-engine-action="filter-cards" data-id="all">全部 (${data.cards.length})</button>
          <button type="button" class="${fCls("posture")}" data-engine-action="filter-cards" data-id="posture">说法</button>
          <button type="button" class="${fCls("requirement")}" data-engine-action="filter-cards" data-id="requirement">做法</button>
        </div>
      </div>
    `;
  }

  function renderSidebarListHtml(): string {
    if (!data) return "";
    if (lib === "presets") {
      return `
        <div class="engine-nav-pane-single">
          ${data.presets
            .map(
              p => `<button type="button" class="engine-nav-item${selectedPresetId === p.id ? " is-selected" : ""}" data-engine-action="preset" data-id="${escape(p.id)}" title="${escape(p.name)}"><span class="engine-nav-item-text">${escape(p.name)}</span>${p.id === data?.active_preset_id ? '<span class="ns-dot ns-dot-red" title="当前使用中"></span>' : ""}</button>`,
            )
            .join("") || `<p class="engine-nav-empty">暂无预设</p>`}
        </div>
      `;
    }

    const q = cardSearch.trim().toLowerCase();
    const activeSet = activePresetCardSet();
    const match = (name: string) => !q || name.toLowerCase().includes(q);
    const sortCards = (arr: CardCurrent[]) => [...arr].sort((a, b) => (activeSet.has(b.id) ? 1 : 0) - (activeSet.has(a.id) ? 1 : 0));

    const postures = sortCards(data.cards.filter(c => c.slot_type === "posture" && match(c.name)));
    const reqs = sortCards(data.cards.filter(c => c.slot_type === "requirement" && match(c.name)));
    const postureDrafts = pendingDrafts.filter(d => d.slot_type === "posture" && match(d.title || "未命名草稿"));
    const reqDrafts = pendingDrafts.filter(d => d.slot_type === "requirement" && match(d.title || "未命名草稿"));

    const draftRow = (d: CardSessionSummary) => `
      <button type="button" class="engine-nav-item engine-nav-draft${selectedDraftId === d.id ? " is-selected" : ""}" data-engine-action="open-draft" data-id="${escape(d.id)}" title="${escape(d.title || "未命名草稿")}（未保存草稿，不可加入预设）">
        <span class="engine-nav-item-text">${escape(d.title || "未命名草稿")}</span>
        <span class="engine-draft-badge">草稿</span>
      </button>`;

    const cardRow = (c: CardCurrent) => {
      const inActive = activeSet.has(c.id);
      const sel = !selectedDraftId && editing?.mode !== "create" && selectedCardId === c.id;
      return `<button type="button" class="engine-nav-item${sel ? " is-selected" : ""}" data-engine-action="open-card" data-id="${escape(c.id)}" title="${escape(c.name)}${inActive ? "（在用预设已引用）" : ""}">
        <span class="engine-nav-item-text">${escape(c.name)}</span>
        ${inActive ? '<span class="ns-dot ns-dot-red" title="当前在用预设已引用"></span>' : ""}
      </button>`;
    };

    const bothVisible = cardFilter === "all";
    const pCollapsed = collapsed.posture && !q;
    const rCollapsed = collapsed.requirement && !q;

    const paneHtml = (
      slot: CardCurrent["slot_type"],
      label: string,
      dotCls: string,
      drafts: CardSessionSummary[],
      cards: CardCurrent[],
      isCollapsed: boolean,
      isSecond: boolean,
    ): string => {
      if (cardFilter !== "all" && cardFilter !== slot) return "";
      const otherCollapsed = slot === "posture" ? rCollapsed : pCollapsed;
      const paneCls = isCollapsed
        ? "engine-split-pane is-collapsed"
        : bothVisible && !otherCollapsed
          ? "engine-split-pane is-capped"
          : "engine-split-pane is-fill";
      const sepCls = isSecond && bothVisible ? " has-sep" : "";
      const hasAny = drafts.length > 0 || cards.length > 0;
      return `
        <div class="${paneCls}${sepCls}">
          <button type="button" class="engine-group-toggle" data-engine-action="toggle-group" data-id="${slot}" aria-expanded="${String(!isCollapsed)}">
            <span class="engine-group-title"><span class="ns-dot ${dotCls}"></span>${label} · ${cards.length}${drafts.length ? ` (+${drafts.length}草稿)` : ""}</span>
            <span class="engine-group-caret" aria-hidden="true">${isCollapsed ? "▸" : "▾"}</span>
          </button>
          ${isCollapsed ? "" : `
            <div class="engine-pane-scroll">
              ${drafts.map(draftRow).join("")}
              ${cards.map(cardRow).join("")}
              ${!hasAny ? `<p class="engine-nav-empty">${q ? "无匹配项" : `暂无${label}`}</p>` : ""}
            </div>
          `}
        </div>
      `;
    };

    return (
      paneHtml("posture", "说法卡", "ns-dot-blue", postureDrafts, postures, pCollapsed, false) +
      paneHtml("requirement", "做法卡", "ns-dot-green", reqDrafts, reqs, rCollapsed, true)
    );
  }

  function renderSidebarListOnly(): void {
    const listEl = page.querySelector<HTMLElement>("[data-sidebar-list]");
    if (listEl) listEl.innerHTML = renderSidebarListHtml();
  }

  function renderTopbarHtml(): string {
    if (!data) return `<span class="engine-topbar-muted">提示词引擎</span>`;
    if (lib === "presets") {
      const p = currentPreset();
      if (!p) return `<span class="engine-topbar-muted">预设库</span>`;
      const isActive = p.id === data.active_preset_id;
      return `
        <div class="engine-topbar-left">
          <span class="engine-type-pill">${isActive ? '<span class="ns-dot ns-dot-red"></span>当前使用中' : "未启用"}</span>
          <h2 class="engine-topbar-title">${escape(p.name)}</h2>
          ${button("改名", "rename", p.id, "btn-quiet")}
        </div>
        <div class="engine-topbar-right">
          ${button(isActive ? "停用当前预设" : "启用此预设", "toggle", p.id, "btn-primary")}
          ${button("删除", "delete-preset", p.id, "btn-danger-quiet")}
        </div>
      `;
    }

    const card = editing ? null : currentCard();
    const source = editing ? editing.draft : card;
    if (!source) return `<span class="engine-topbar-muted">卡片库</span>`;
    const isReq = source.slot_type === "requirement";
    const dotCls = isReq ? "ns-dot-green" : "ns-dot-blue";
    const originPreset = !editing && originPresetId ? data.presets.find(p => p.id === originPresetId) : null;

    // 0px-JUMP FIXED 4-BUTTON SLOT: same labels, same count, same coordinates in every state!
    return `
      <div class="engine-topbar-left">
        ${originPreset ? `${button(`← ${originPreset.name}`, "origin-preset", originPreset.id, "btn-quiet")}<span class="engine-crumb-sep">/</span>` : ""}
        <span class="engine-type-pill"><span class="ns-dot ${dotCls}"></span>${typeName(source.slot_type)}</span>
        ${editing ? `<span class="engine-editing-pill">${selectedDraftId ? "草稿 · 未保存" : editing.mode === "create" ? "新建中" : "编辑中 · 未保存"}</span>` : ""}
      </div>
      <div class="engine-topbar-right">
        <button type="button" class="${editing ? "btn-primary" : ""}" data-engine-action="toggle-edit">直接编辑</button>
        <button type="button" class="${dockMode === "trial" ? "btn-primary" : ""}" data-engine-action="toggle-dock" data-id="trial">试问</button>
        <button type="button" class="${dockMode === "assist" ? "btn-primary" : ""}" data-engine-action="toggle-dock" data-id="assist">AI 陪改</button>
        <button type="button" class="engine-more-btn" data-engine-action="toggle-card-menu" aria-label="更多操作" aria-expanded="${String(openCardMenu)}"${editing?.mode === "create" ? " disabled" : ""}>⋯</button>
        ${openCardMenu && card ? `
          <div class="engine-card-menu" role="menu">
            <button type="button" role="menuitem" data-engine-action="open-drawer" data-id="sessions">过往会话</button>
            <button type="button" role="menuitem" data-engine-action="open-drawer" data-id="trials">试问记录</button>
            <button type="button" role="menuitem" data-engine-action="copy-card">复制卡片</button>
            <div class="engine-menu-sep"></div>
            <button type="button" role="menuitem" class="is-danger" data-engine-action="delete-card">删除卡片</button>
          </div>
        ` : ""}
      </div>
    `;
  }

  function renderMainHtml(): string {
    if (!data) {
      return `<div class="engine-empty-state"><p>${message ? "提示词引擎暂不可用，请重试读取。" : "正在读取提示词引擎…"}</p>${message ? button("重试", "refresh", "", "btn-primary") : ""}</div>`;
    }

    if (lib === "presets") {
      const p = currentPreset();
      if (!p) {
        return `<div class="engine-empty-state"><p>还没有预设。点击左下角「＋ 新建预设」把卡片组合成一套陪想风格。</p></div>`;
      }
      const postureCards = p.card_ids.map(id => data?.cards.find(c => c.id === id)).filter((c): c is CardCurrent => !!c && c.slot_type === "posture");
      const reqCards = p.card_ids.map(id => data?.cards.find(c => c.id === id)).filter((c): c is CardCurrent => !!c && c.slot_type === "requirement");
      const totalChars = countPresetChars(p, data.cards);
      const detail = activeNodeDetail ? FIXED_NODE_DETAILS[activeNodeDetail] : null;

      const renderCol = (slot: CardCurrent["slot_type"], title: string, dotCls: string, list: CardCurrent[]) => `
        <div class="engine-slot-col${highlightSlot === slot ? ` is-highlighted is-${slot}` : ""}">
          <div class="engine-slot-head">
            <span class="engine-slot-title"><span class="ns-dot ${dotCls}"></span>${title}</span>
            ${button("＋ 添加", "pick-preset-cards", slot, "btn-quiet")}
          </div>
          <div class="engine-slot-list">
            ${list
              .map(
                (c, idx) => `<div class="engine-slot-card">${button(c.name, "open-preset-card", c.id, "engine-slot-card-name")}<div class="engine-slot-card-actions">${idx > 0 ? button("↑", "move-preset-card", `${c.id}:-1`, "btn-quiet") : ""}${idx < list.length - 1 ? button("↓", "move-preset-card", `${c.id}:1`, "btn-quiet") : ""}${button("移除", "remove-preset-card", c.id, "btn-danger-quiet")}</div></div>`,
              )
              .join("") || `<div class="engine-slot-empty">尚未选用${typeName(slot)}</div>`}
          </div>
        </div>
      `;

      return `
        <div class="engine-preset-layout">
          <section class="engine-diagram" aria-label="提示词组装结构">
            <div class="engine-diagram-head">
              <div>
                <strong class="engine-diagram-title">提示词组装结构</strong>
                <span class="engine-diagram-sub">每次提问按从左到右拼装（点击节点查看说明）</span>
              </div>
              <span class="engine-diagram-count">自定义字数：${totalChars} / 12,000</span>
            </div>
            <div class="engine-diagram-flow">
              <button type="button" class="engine-node is-fixed${activeNodeDetail === "identity" ? " is-active" : ""}" data-engine-action="inspect-node" data-id="identity"><small>① 固定 · 只读</small><span>身份与立场</span></button>
              <span class="engine-node-arrow" aria-hidden="true">→</span>
              <button type="button" class="engine-node is-posture${highlightSlot === "posture" ? " is-active" : ""}" data-engine-action="focus-slot" data-id="posture"><small><i class="ns-dot ns-dot-blue"></i>② 可定制</small><span>说法卡 · ${postureCards.length} 张</span></button>
              <span class="engine-node-arrow" aria-hidden="true">→</span>
              <button type="button" class="engine-node is-fixed${activeNodeDetail === "guardrails" ? " is-active" : ""}" data-engine-action="inspect-node" data-id="guardrails"><small>③ 固定 · 不可覆盖</small><span>永久红线</span></button>
              <span class="engine-node-arrow" aria-hidden="true">→</span>
              <button type="button" class="engine-node is-requirement${highlightSlot === "requirement" ? " is-active" : ""}" data-engine-action="focus-slot" data-id="requirement"><small><i class="ns-dot ns-dot-green"></i>④ 可定制</small><span>做法卡 · ${reqCards.length} 张</span></button>
              <span class="engine-node-arrow" aria-hidden="true">→</span>
              <button type="button" class="engine-node is-fixed${activeNodeDetail === "materials" ? " is-active" : ""}" data-engine-action="inspect-node" data-id="materials"><small>⑤ 自动 · 只读</small><span>问题与材料</span></button>
            </div>
            ${detail ? `
              <div class="engine-node-detail">
                <div><strong>${escape(detail.title)}</strong><p>${escape(detail.desc)}</p></div>
                ${button("收起", "close-node", "", "btn-quiet")}
              </div>
            ` : ""}
          </section>
          <section class="engine-preset-columns" aria-label="预设卡片槽位">
            ${renderCol("posture", "② 说法卡（回应语气与姿态）", "ns-dot-blue", postureCards)}
            ${renderCol("requirement", "④ 做法卡（按情形触发的方法）", "ns-dot-green", reqCards)}
          </section>
        </div>
      `;
    }

    // Cards mode: Direct Edit / Draft Form
    if (editing) {
      const d = editing.draft;
      const isReq = d.slot_type === "requirement";
      const bodyLen = [...(d.body || "")].length;
      const whenLen = [...(d.use_when || "")].length + [...(d.avoid_when || "")].length;
      return `
        <div class="engine-sheet">
          <div class="engine-direct-form">
            <label class="engine-direct-field">
              <span>卡名</span>
              <input type="text" data-direct-field="name" value="${escape(d.name)}" placeholder="给这张卡起个好认的名字" />
            </label>
            ${isReq ? `
              <div class="engine-when-edit-wrap">
                <div class="engine-when-box">
                  <label class="engine-direct-field">
                    <span><i class="ns-dot ns-dot-green"></i>什么情况下用</span>
                    <textarea rows="3" data-direct-field="use_when" placeholder="例如：打磨人物对话时">${escape(d.use_when || "")}</textarea>
                  </label>
                  <label class="engine-direct-field">
                    <span><i class="ns-dot ns-dot-amber"></i>什么情况下不用</span>
                    <textarea rows="3" data-direct-field="avoid_when" placeholder="例如：只核对剧情事实时">${escape(d.avoid_when || "")}</textarea>
                  </label>
                </div>
                <div class="engine-char-count${whenLen > 400 ? " is-over" : ""}" data-when-count>适用与不适用情形合计：${whenLen} / 400 字</div>
              </div>
            ` : ""}
            <label class="engine-direct-field">
              <div class="engine-field-head">
                <span>正文</span>
                <span class="engine-char-count${bodyLen > 2000 ? " is-over" : ""}" data-body-count>${bodyLen} / 2,000 字</span>
              </div>
              <textarea rows="9" data-direct-field="body" placeholder="写清楚你希望 AI 怎么回应或观察…">${escape(d.body)}</textarea>
            </label>
            <div class="engine-edit-footer">
              <span class="engine-edit-hint">${selectedDraftId ? "这是尚未保存的新建草稿，保存后将转正为正式卡片。" : "保存后旧原文会自动记入历史版本，不会自动启用预设。"}</span>
              <div class="engine-edit-actions">
                ${selectedDraftId ? button("放弃草稿", "discard-draft", "", "btn-danger-quiet") : button("取消", "cancel-edit")}
                ${button("保存卡片", "save-edit", "", "btn-primary")}
              </div>
            </div>
          </div>
        </div>
      `;
    }

    // Cards mode: Read-Only View
    const c = currentCard();
    if (!c) {
      return `<div class="engine-empty-state"><p>卡片库还是空的。点击左下角「＋ 新建卡片」创建你的第一张说法卡或做法卡。</p></div>`;
    }
    const refs = data.presets.filter(p => p.card_ids.includes(c.id));
    return `
      <div class="engine-sheet">
        <h2 class="engine-focus-title">${escape(c.name)}</h2>
        ${c.slot_type === "requirement" ? `
          <section class="engine-when-box">
            <div class="engine-when-col"><small><span class="ns-dot ns-dot-green"></span>什么情况下用</small><p class="engine-original">${escape(c.use_when || "（未说明）")}</p></div>
            <div class="engine-when-col"><small><span class="ns-dot ns-dot-amber"></span>什么情况下不用</small><p class="engine-original">${escape(c.avoid_when || "（未说明）")}</p></div>
          </section>
        ` : `<div class="engine-title-rule"></div>`}
        <article class="engine-main-prose"><p class="engine-original">${escape(c.body || "（无正文）")}</p></article>
        <footer class="engine-quiet-foot">
          <div class="engine-card-references">
            <small>引用它的预设：</small>
            ${refs.map(p => button(p.name, "preset", p.id)).join("") || "<small>暂无</small>"}
          </div>
          ${button("历史版本", "open-drawer", "history", "btn-quiet")}
        </footer>
      </div>
    `;
  }

  function render(): void {
    const active = data?.presets.find(p => p.id === data?.active_preset_id);
    const activeJump = active && (lib !== "presets" || selectedPresetId !== active.id)
      ? button("查看在用预设", "jump-active", "", "btn-quiet engine-state-jump")
      : "";

    page.innerHTML = `
      <div class="engine-state">
        <div class="engine-state-text">
          ${active ? `<span class="ns-dot ns-dot-red"></span>当前预设：<strong>${escape(active.name)}</strong>${active.card_ids.length ? "" : "（未附加自定义）"}｜所有项目共用｜下一轮开始使用` : "当前未启用预设，使用日常陪想"}
        </div>
        ${activeJump}
      </div>
      <div class="engine-workspace">
        <aside class="engine-sidebar">
          <nav class="engine-lib-tabs" aria-label="提示词引擎顶层导航">
            ${button("预设", "presets-home")}
            ${button("卡片", "cards-home")}
          </nav>
          ${renderSidebarControlsHtml()}
          <div class="engine-sidebar-list" data-sidebar-list>${renderSidebarListHtml()}</div>
          <div class="engine-sidebar-foot">
            ${lib === "presets" ? button("＋ 新建预设", "new-preset", "", "engine-sidebar-add") : button("＋ 新建卡片", "open-create-card", "", "engine-sidebar-add")}
          </div>
        </aside>
        <div class="engine-right-col">
          <div class="engine-topbar">${renderTopbarHtml()}</div>
          ${message ? `<div class="engine-error-bar" role="alert"><span>${escape(message)}</span>${!data ? button("重试", "refresh", "", "btn-quiet") : ""}</div>` : ""}
          <div class="engine-content-row">
            <main class="engine-main" tabindex="0">${renderMainHtml()}</main>
            <aside class="engine-dock" data-engine-dock hidden></aside>
          </div>
        </div>
      </div>
      <div class="engine-drawer-backdrop" data-engine-drawer-backdrop hidden>
        <div class="engine-drawer" data-engine-drawer role="dialog" aria-label="侧边抽屉"></div>
      </div>
    `;

    if (warnings.size) {
      const notice = document.createElement("section");
      notice.dataset.engineWarnings = "";
      notice.setAttribute("aria-label", "预设库读取提示");
      notice.innerHTML = `<div role="status"><strong>预设库读取提示</strong><ul>${[...warnings].map(t => `<li>${escape(t)}</li>`).join("")}</ul></div>${button("关闭提示", "dismiss-warnings")}`;
      page.prepend(notice);
    }

    page.querySelector('[data-engine-action="presets-home"]')?.setAttribute("aria-pressed", String(lib === "presets"));
    page.querySelector('[data-engine-action="cards-home"]')?.setAttribute("aria-pressed", String(lib === "cards"));

    // Wire search input without losing focus
    const searchEl = page.querySelector<HTMLInputElement>("[data-card-search]");
    if (searchEl) {
      searchEl.addEventListener("input", () => {
        cardSearch = searchEl.value;
        renderSidebarListOnly();
      });
    }

    // Wire live direct edit fields + char counters
    page.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("[data-direct-field]").forEach(el => {
      el.addEventListener("input", () => {
        if (!editing) return;
        const key = el.dataset.directField as keyof CardDraft;
        Object.assign(editing.draft, { [key]: el.value });
        const bc = page.querySelector<HTMLElement>("[data-body-count]");
        if (bc) {
          const n = [...(editing.draft.body || "")].length;
          bc.textContent = `${n} / 2,000 字`;
          bc.classList.toggle("is-over", n > 2000);
        }
        const wc = page.querySelector<HTMLElement>("[data-when-count]");
        if (wc) {
          const n = [...(editing.draft.use_when || "")].length + [...(editing.draft.avoid_when || "")].length;
          wc.textContent = `适用与不适用情形合计：${n} / 400 字`;
          wc.classList.toggle("is-over", n > 400);
        }
      });
    });

    // Re-mount right dock if active in cards mode
    const dockEl = page.querySelector<HTMLElement>("[data-engine-dock]")!;
    if (lib === "cards" && dockMode && activeRuntime) {
      conversations.mountDock(
        dockEl,
        dockMode,
        activeRuntime,
        () => (editing ? editing.draft : null),
        () => { dockMode = null; render(); },
      );
    } else {
      conversations.unmountDock();
    }

    // Render comparison drawer if open
    if (drawer) void paintDrawer();
  }

  async function paintDrawer(): Promise<void> {
    const backdrop = page.querySelector<HTMLElement>("[data-engine-drawer-backdrop]");
    const panel = page.querySelector<HTMLElement>("[data-engine-drawer]");
    if (!backdrop || !panel || !drawer) return;
    const { kind, card } = drawer;
    backdrop.hidden = false;
    const title = kind === "history" ? `历史版本 · ${card.name}` : kind === "sessions" ? `过往会话 · ${card.name}` : `试问记录 · ${card.name}`;
    panel.innerHTML = `<header class="engine-drawer-head"><h3>${escape(title)}</h3>${button("关闭", "close-drawer", "", "btn-quiet")}</header><div class="engine-drawer-body"><p class="engine-nav-empty">正在读取…</p></div>`;
    const body = panel.querySelector<HTMLElement>(".engine-drawer-body")!;
    try {
      if (kind === "history") {
        const entries = await api.history(card.id);
        if (!panel.isConnected || drawer?.kind !== "history") return;
        body.innerHTML = entries.length
          ? entries
              .map(
                h => `<details class="engine-drawer-card"><summary>${escape(h.saved_at)} · ${escape(({ save: "保存", restore: "恢复", migrate: "迁移" })[h.action])}</summary><h4>${escape(h.name)}</h4><p class="engine-original">${escape(h.body)}</p>${button("回到这一版", "restore-history", String(h.seq))}</details>`,
              )
              .join("")
          : `<p class="engine-nav-empty">尚无历史版本。</p>`;
        body.addEventListener("click", e => {
          const b = (e.target as HTMLElement).closest<HTMLButtonElement>('[data-engine-action="restore-history"]');
          if (!b || mutation) return;
          const h = entries.find(x => x.seq === Number(b.dataset.id));
          if (h) void restoreHistory(card, h);
        });
      } else if (kind === "sessions") {
        const res = await api.conversations({ kind: "card", card_id: card.id });
        if (!panel.isConnected || drawer?.kind !== "sessions") return;
        body.innerHTML = res.records.length
          ? res.records
              .map(
                s => `<div class="engine-drawer-card"><div class="engine-drawer-row-head"><strong>${escape(s.title || "未命名会话")}</strong><small>${escape(s.updated_at.slice(0, 16).replace("T", " "))}</small></div><div class="engine-drawer-row-actions">${button("继续对话", "resume-session", s.id)}${button("删除", "delete-session", s.id, "btn-danger-quiet")}</div></div>`,
              )
              .join("")
          : `<p class="engine-nav-empty">暂无过往会话。</p>`;
      } else {
        const res = await api.trialRecords(card.id);
        if (!panel.isConnected || drawer?.kind !== "trials") return;
        body.innerHTML = res.records.length
          ? res.records
              .map(
                r => `<article class="engine-drawer-card"><div class="engine-trial-q">问：${escape(r.question)}</div><div class="engine-trial-a engine-original">${escape(r.answer)}</div></article>`,
              )
              .join("")
          : `<p class="engine-nav-empty">尚无试问记录。</p>`;
      }
    } catch (e) {
      if (panel.isConnected) body.innerHTML = `<p role="alert">读取失败：${escape(errorText(e))}</p>`;
    }
  }

  async function mutate(work: () => Promise<unknown>, d?: HTMLDialogElement): Promise<void> {
    if (mutation) return;
    mutation = true;
    d?.querySelectorAll<HTMLButtonElement>("button").forEach(b => { b.disabled = true; });
    try {
      await work();
      d?.close();
      message = "";
      await refresh();
    } catch (e) {
      message = `操作未确认成功：${errorText(e)}。`;
      if (d?.isConnected) {
        let err = d.querySelector<HTMLElement>("[data-error]");
        if (!err) {
          err = document.createElement("p");
          err.dataset.error = "";
          err.setAttribute("role", "alert");
          d.querySelector(".engine-dialog-body")!.append(err);
        }
        err.textContent = message;
      }
      render();
    } finally {
      mutation = false;
      d?.querySelectorAll<HTMLButtonElement>("button").forEach(b => { b.disabled = false; });
    }
  }

  async function saveEdit(): Promise<void> {
    if (!editing || mutation) return;
    const { mode, baseline, draft, attachPresetId, pendingSessionId } = editing;
    const trimmed: CardDraft = {
      slot_type: draft.slot_type,
      name: draft.name.trim(),
      body: draft.body,
      ...(draft.slot_type === "requirement" ? { use_when: (draft.use_when || "").trim(), avoid_when: (draft.avoid_when || "").trim() } : {}),
    };
    if (!trimmed.name || !trimmed.body.trim() || (draft.slot_type === "requirement" && (!trimmed.use_when || !trimmed.avoid_when))) {
      message = "请填写卡名、正文和该类别需要的适用情形。";
      render();
      return;
    }
    if ([...trimmed.body].length > 2000 || [...(trimmed.use_when || "") + (trimmed.avoid_when || "")].length > 400) {
      message = "正文最多 2000 字，适用与不适用情形合计最多 400 字。";
      render();
      return;
    }

    if (mode === "create") {
      const targetPreset = attachPresetId ? data?.presets.find(p => p.id === attachPresetId) : null;
      const yes = await confirmation(
        `保存新${typeName(trimmed.slot_type)}「${trimmed.name}」？${targetPreset ? `保存后将自动加入预设「${targetPreset.name}」。` : "不会自动启用预设。"}`,
      );
      if (!yes) return;
      await mutate(async () => {
        let saved: CardCurrent;
        if (pendingSessionId) {
          if (activeRuntime && activeRuntime.record.id === pendingSessionId) {
            await conversations.syncDraftToRuntime(activeRuntime, trimmed);
          }
          saved = await api.confirmCreation(pendingSessionId, trimmed);
          if (activeRuntime && activeRuntime.record.id === pendingSessionId) {
            await conversations.finishAfterCardSave(activeRuntime, saved);
          }
        } else {
          saved = await api.createCard(trimmed);
        }
        if (targetPreset) {
          await api.setPresetCards(targetPreset.id, [...targetPreset.card_ids], [...targetPreset.card_ids, saved.id]);
          editing = null;
          selectedDraftId = "";
          dockMode = null;
          activeRuntime = null;
          lib = "presets";
          selectedPresetId = targetPreset.id;
        } else {
          editing = null;
          selectedDraftId = "";
          selectedCardId = saved.id;
          lib = "cards";
        }
      });
      return;
    }

    if (!baseline) return;
    const affected = data?.presets.filter(p => p.card_ids.includes(baseline.id)) || [];
    const impact = { preset_ids: affected.map(p => p.id), active_preset_id: data?.active_preset_id ?? null };
    const yes = await confirmation(
      `保存对「${baseline.name}」的修改？只更新这一张卡，旧原文进入历史版本。引用预设：${affected.map(p => p.name).join("、") || "无"}。${affected.some(p => p.id === impact.active_preset_id) ? "在用预设下一轮使用新写法。" : "不会自动启用预设。"}`,
    );
    if (!yes) return;
    await mutate(async () => {
      const saved = await api.saveCard(baseline.id, baseline, impact, trimmed);
      if (activeRuntime && activeRuntime.record.card_id === saved.id) {
        await conversations.finishAfterCardSave(activeRuntime, saved);
      }
      editing = null;
      selectedCardId = saved.id;
    });
  }

  async function restoreHistory(card: CardCurrent, h: CardHistoryEntry): Promise<void> {
    const baseline = structuredClone(card);
    const affected = data?.presets.filter(p => p.card_ids.includes(baseline.id)) || [];
    const yes = await confirmation(
      `将「${baseline.name}」回到 ${h.saved_at} 的写法？只恢复这一张卡，被替换原文保留在历史。引用预设：${affected.map(p => p.name).join("、") || "无"}。${affected.some(p => p.id === data?.active_preset_id) ? "在用预设下一轮使用恢复后的写法。" : "不会自动启用预设。"}`,
    );
    if (!yes) return;
    const impactKey = affected.map(p => p.id).sort().join("\n");
    const activeId = data?.active_preset_id ?? null;
    await mutate(async () => {
      const latest = await api.read();
      const currentImpact = latest.presets.filter(p => p.card_ids.includes(baseline.id)).map(p => p.id).sort().join("\n");
      if (impactKey !== currentImpact || latest.active_preset_id !== activeId) {
        throw new Error("引用关系或在用预设已变化，请重新确认");
      }
      await api.restore(baseline.id, h.seq, baseline, { preset_ids: affected.map(p => p.id), active_preset_id: activeId });
      drawer = null;
    });
  }

  function openCreateCardDialog(presetSlot?: CardCurrent["slot_type"], attachPresetId?: string): void {
    let chosenSlot: CardCurrent["slot_type"] = presetSlot || "posture";
    const d = dialog(attachPresetId ? "新建卡片并加入当前预设" : "新建卡片", "");
    const draw = () => {
      const body = d.querySelector(".engine-dialog-body")!;
      body.innerHTML = `
        <div class="engine-create-slots">
          <button type="button" class="engine-slot-choice${chosenSlot === "posture" ? " is-selected" : ""}" data-choose-slot="posture">
            <strong><span class="ns-dot ns-dot-blue"></span>说法卡</strong>
            <small>决定每轮回应的语气与姿态</small>
          </button>
          <button type="button" class="engine-slot-choice${chosenSlot === "requirement" ? " is-selected" : ""}" data-choose-slot="requirement">
            <strong><span class="ns-dot ns-dot-green"></span>做法卡</strong>
            <small>遇到特定情形时的观察方法</small>
          </button>
        </div>
        <div class="engine-create-modes">
          <button type="button" data-create-mode="direct">直接手写</button>
          <button type="button" class="btn-primary" data-create-mode="ai">AI 陪写</button>
        </div>
      `;
      body.querySelectorAll<HTMLButtonElement>("[data-choose-slot]").forEach(b => {
        b.addEventListener("click", () => { chosenSlot = b.dataset.chooseSlot as CardCurrent["slot_type"]; draw(); });
      });
      body.querySelector('[data-create-mode="direct"]')!.addEventListener("click", () => {
        d.close();
        lib = "cards";
        selectedDraftId = "";
        dockMode = null;
        activeRuntime = null;
        const draft: CardDraft = { slot_type: chosenSlot, name: "", body: "", use_when: "", avoid_when: "" };
        editing = { mode: "create", baseline: null, draft, initialSnapshot: JSON.stringify(draft), attachPresetId };
        render();
      });
      body.querySelector('[data-create-mode="ai"]')!.addEventListener("click", () => {
        d.close();
        void (async () => {
          try {
            const rt = await conversations.beginPendingSession(chosenSlot);
            lib = "cards";
            selectedDraftId = rt.record.id;
            activeRuntime = rt;
            dockMode = "assist";
            const draft: CardDraft = { slot_type: chosenSlot, name: "", body: "", use_when: "", avoid_when: "" };
            editing = { mode: "create", baseline: null, draft, initialSnapshot: JSON.stringify(draft), attachPresetId, pendingSessionId: rt.record.id };
            await refreshPendingDrafts();
            render();
          } catch (e) {
            message = errorText(e);
            render();
          }
        })();
      });
    };
    draw();
  }

  function openRenameDialog(p: EnginePreset): void {
    const id = p.id, oldName = p.name;
    const d = dialog(
      "重命名预设",
      `<form class="engine-rename-form"><label class="engine-picker-field"><span>名称</span><input type="text" value="${escape(oldName)}" required /></label><p class="engine-edit-hint">只改名称，不改变卡名单或在用状态。</p><div class="engine-picker-foot"><button type="submit" class="btn-primary">保存名称</button></div></form>`,
    );
    d.querySelector("form")!.addEventListener("submit", e => {
      e.preventDefault();
      const next = d.querySelector("input")!.value.trim();
      if (!next) return;
      void mutate(async () => {
        const latest = await api.read();
        if (latest.presets.find(x => x.id === id)?.name !== oldName) throw new Error("原预设已被删除或改名，请重新查看");
        await api.rename(id, next);
      }, d);
    });
  }

  page.addEventListener("click", e => {
    const target = e.target as HTMLElement;
    if (target.hasAttribute("data-engine-drawer-backdrop")) {
      drawer = null;
      render();
      return;
    }
    const b = target.closest<HTMLButtonElement>("[data-engine-action]");
    if (!b) {
      if (openCardMenu && !target.closest(".engine-card-menu")) {
        openCardMenu = false;
        render();
      }
      return;
    }
    const action = b.dataset.engineAction!;
    const id = b.dataset.id || "";
    if (action !== "toggle-card-menu") openCardMenu = false;

    switch (action) {
      case "presets-home":
        runAfterGuard(() => {
          editing = null; selectedDraftId = ""; dockMode = null; drawer = null; lib = "presets";
          ensureSelections(); render();
        });
        break;
      case "cards-home":
        runAfterGuard(() => {
          editing = null; selectedDraftId = ""; drawer = null; lib = "cards";
          ensureSelections(); render();
        });
        break;
      case "jump-active":
        runAfterGuard(() => {
          if (!data?.active_preset_id) return;
          editing = null; selectedDraftId = ""; dockMode = null; drawer = null; lib = "presets";
          selectedPresetId = data.active_preset_id; render();
        });
        break;
      case "preset":
        runAfterGuard(() => {
          editing = null; selectedDraftId = ""; dockMode = null; drawer = null; lib = "presets";
          selectedPresetId = id; originPresetId = ""; activeNodeDetail = null; highlightSlot = null; render();
        });
        break;
      case "open-card":
        runAfterGuard(() => {
          editing = null; selectedDraftId = ""; drawer = null; selectedCardId = id; originPresetId = ""; lib = "cards";
          if (dockMode) {
            const c = currentCard();
            if (c) void conversations.ensureCardRuntime(c).then(rt => { activeRuntime = rt; render(); });
          } else render();
        });
        break;
      case "open-draft":
        void guardUnsavedEdit().then(async ok => {
          if (!ok) return;
          try {
            const rt = await conversations.loadSession({ kind: "pending" }, id);
            lib = "cards"; selectedDraftId = id; drawer = null; activeRuntime = rt; dockMode = "assist";
            const d: CardDraft = rt.draft
              ? structuredClone(rt.draft)
              : { slot_type: rt.record.slot_type, name: "", body: "", use_when: "", avoid_when: "" };
            editing = { mode: "create", baseline: null, draft: d, initialSnapshot: JSON.stringify(d), pendingSessionId: id };
            render();
          } catch (err) { message = errorText(err); render(); }
        });
        break;
      case "open-preset-card": {
        const p = currentPreset();
        originPresetId = p?.id || "";
        selectedCardId = id;
        selectedDraftId = "";
        editing = null;
        drawer = null;
        lib = "cards";
        render();
        break;
      }
      case "origin-preset":
        runAfterGuard(() => {
          editing = null; selectedDraftId = ""; dockMode = null; drawer = null; lib = "presets";
          selectedPresetId = id; originPresetId = ""; render();
        });
        break;
      case "filter-cards":
        cardFilter = id as typeof cardFilter;
        render();
        break;
      case "toggle-group":
        collapsed[id as CardCurrent["slot_type"]] = !collapsed[id as CardCurrent["slot_type"]];
        renderSidebarListOnly();
        break;
      case "inspect-node":
        highlightSlot = null;
        activeNodeDetail = activeNodeDetail === id ? null : (id as typeof activeNodeDetail);
        render();
        break;
      case "close-node":
        activeNodeDetail = null;
        render();
        break;
      case "focus-slot":
        activeNodeDetail = null;
        highlightSlot = highlightSlot === id ? null : (id as CardCurrent["slot_type"]);
        render();
        break;
      case "new-preset": {
        if (!data) break;
        const d = dialog("新建预设", "");
        mountPresetEditor(d, structuredClone(data), null, async (name, ids) => {
          const saved = await api.createPreset(name, ids);
          selectedPresetId = saved.id;
          lib = "presets";
          await refresh();
        });
        break;
      }
      case "pick-preset-cards": {
        const p = currentPreset();
        if (!data || !p) break;
        const slot = id as CardCurrent["slot_type"];
        const baseline = [...p.card_ids];
        const d = dialog(`添加${typeName(slot)}到「${p.name}」`, "");
        mountPresetEditor(
          d,
          structuredClone(data),
          p,
          async (_name, ids) => {
            await api.setPresetCards(p.id, baseline, ids);
            await refresh();
          },
          { slot, onCreateAndAttach: s => openCreateCardDialog(s, p.id) },
        );
        break;
      }
      case "rename": {
        const p = currentPreset();
        if (p) openRenameDialog(p);
        break;
      }
      case "toggle": {
        const p = currentPreset();
        if (!p || mutation) break;
        const stop = p.id === data?.active_preset_id;
        void (async () => {
          if (
            await confirmation(
              stop
                ? `停用「${p.name}」？下一轮回到日常陪想。`
                : `启用「${p.name}」？所有项目从下一轮使用，正在生成的回复不变。`,
            )
          ) {
            await mutate(async () => {
              const latest = await api.read();
              if (stop && latest.active_preset_id !== p.id) throw new Error("在用预设已变化，请重新确认");
              return stop ? api.deactivate() : api.activate(p.id);
            });
          }
        })();
        break;
      }
      case "delete-preset": {
        const p = currentPreset();
        if (!p || mutation) break;
        void (async () => {
          if (
            await confirmation(
              `删除「${p.name}」？只删除这一组合方式，卡片仍保留在卡片库。${p.id === data?.active_preset_id ? "下一轮回到日常陪想。" : ""}`,
              true,
            )
          ) {
            await mutate(() => api.deletePreset(p.id));
          }
        })();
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
      case "remove-preset-card": {
        const p = currentPreset();
        if (!p || mutation) break;
        const baseline = [...p.card_ids];
        void mutate(() => api.setPresetCards(p.id, baseline, baseline.filter(cid => cid !== id)));
        break;
      }
      case "open-create-card":
        void guardUnsavedEdit().then(ok => { if (ok) openCreateCardDialog(); });
        break;
      case "toggle-edit": {
        if (editing) {
          void guardUnsavedEdit().then(ok => {
            if (!ok) return;
            const attach = editing?.attachPresetId;
            editing = null;
            selectedDraftId = "";
            if (attach) { lib = "presets"; selectedPresetId = attach; dockMode = null; }
            render();
          });
          break;
        }
        const c = currentCard();
        if (!c) break;
        drawer = null;
        const draft: CardDraft = { slot_type: c.slot_type, name: c.name, body: c.body, use_when: c.use_when ?? "", avoid_when: c.avoid_when ?? "" };
        editing = { mode: "edit", baseline: structuredClone(c), draft, initialSnapshot: JSON.stringify(draft) };
        render();
        break;
      }
      case "cancel-edit":
        void guardUnsavedEdit().then(ok => {
          if (!ok) return;
          const attach = editing?.attachPresetId;
          editing = null;
          if (attach) { lib = "presets"; selectedPresetId = attach; dockMode = null; }
          render();
        });
        break;
      case "save-edit":
        void saveEdit();
        break;
      case "discard-draft": {
        const sid = selectedDraftId;
        if (!sid) break;
        void (async () => {
          if (!await confirmation("放弃这份未保存草稿？其创建对话也会一并删除。", true)) return;
          try {
            await conversations.deleteSession({ kind: "pending" }, sid);
            selectedDraftId = "";
            editing = null;
            dockMode = null;
            activeRuntime = null;
            await refreshPendingDrafts();
            render();
          } catch (err) { message = errorText(err); render(); }
        })();
        break;
      }
      case "toggle-dock": {
        const targetMode = id as "trial" | "assist";
        drawer = null;
        if (dockMode === targetMode) {
          dockMode = null;
          render();
          break;
        }
        if (selectedDraftId && activeRuntime?.record.id === selectedDraftId) {
          dockMode = targetMode;
          render();
          break;
        }
        const c = currentCard();
        if (!c) break;
        void conversations
          .ensureCardRuntime(c)
          .then(rt => {
            activeRuntime = rt;
            dockMode = targetMode;
            render();
          })
          .catch(err => { message = errorText(err); render(); });
        break;
      }
      case "toggle-card-menu":
        openCardMenu = !openCardMenu;
        render();
        break;
      case "open-drawer": {
        const c = currentCard();
        if (!c) break;
        dockMode = null;
        drawer = { kind: id as "history" | "sessions" | "trials", card: c };
        render();
        break;
      }
      case "close-drawer":
        drawer = null;
        render();
        break;
      case "resume-session": {
        const c = drawer?.card || currentCard();
        if (!c) break;
        void conversations
          .loadSession({ kind: "card", card_id: c.id }, id)
          .then(rt => {
            activeRuntime = rt;
            drawer = null;
            dockMode = "assist";
            render();
          })
          .catch(err => { message = errorText(err); render(); });
        break;
      }
      case "delete-session": {
        const c = drawer?.card || currentCard();
        if (!c) break;
        void (async () => {
          if (!await confirmation("删除这场会话？其记录将删除，卡片原文保留。", true)) return;
          try {
            await conversations.deleteSession({ kind: "card", card_id: c.id }, id);
            void paintDrawer();
          } catch (err) { message = errorText(err); render(); }
        })();
        break;
      }
      case "copy-card": {
        const c = currentCard();
        if (!c || mutation) break;
        const baseline = structuredClone(c);
        void mutate(async () => {
          const copy = await api.copyCard(baseline.id, baseline);
          editing = null; selectedDraftId = ""; selectedCardId = copy.id; lib = "cards";
        });
        break;
      }
      case "delete-card": {
        const c = currentCard();
        if (!c || mutation) break;
        const baseline = structuredClone(c);
        const affected = data?.presets.filter(p => p.card_ids.includes(c.id)) || [];
        const impact = { preset_ids: affected.map(p => p.id), active_preset_id: data?.active_preset_id ?? null };
        void (async () => {
          if (
            !await confirmation(
              `删除「${c.name}」？本卡的历史版本和会话也将删除。将从这些预设移出：${affected.map(p => p.name).join("、") || "无"}。${affected.some(p => p.id === impact.active_preset_id) ? "在用预设从下一轮不再带本卡，正在生成的回复不变。" : "不改变当前在用预设。"}`,
              true,
            )
          ) return;
          await mutate(async () => {
            await api.deleteCard(baseline.id, baseline, impact);
            editing = null; dockMode = null; activeRuntime = null; drawer = null;
          });
        })();
        break;
      }
      case "dismiss-warnings":
        warnings.clear();
        render();
        break;
      case "refresh":
        void refresh();
        break;
    }
  });

  render();
  void refresh();
  return { refresh };
}
