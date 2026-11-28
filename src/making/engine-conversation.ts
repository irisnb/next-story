import { listen as tauriListen } from "@tauri-apps/api/event";
import type { InvokeFn, ListenFn, MakingMessageEventPayload } from "../project-api.ts";
import {
  engineApi,
  type CardConversationOwner,
  type CardCurrent,
  type CardDraft,
  type CardMessageEvent,
  type CardSession,
  type CardTrialEvent,
  type EngineLibrary,
  type TrialFocus,
} from "./engine-api.ts";

const esc = (text: string) =>
  text.replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export interface CardDockRuntime {
  record: CardSession;
  owner: CardConversationOwner;
  baseline: CardCurrent | null;
  driver: string | null;
  request: string | null;
  mode: "chat" | "draft";
  seq: number;
  draft: CardDraft | null;
  input: string;
  trialInput: string;
  busy: boolean;
  cancelled: boolean;
  error: string;
  queue: Promise<void>;
  deleted: boolean;
  scrollTop?: number;
  trial?: { request: string; question: string; text: string; seq: number; cancelRequested: boolean };
  needsReload?: boolean;
}

/** Formats turn text: hides raw draft marker blocks and collapses system opening boilerplate visually. */
function renderTurnContent(turn: { role: "user" | "assistant"; text: string; kind?: string | null }): string {
  const raw = turn.text || "";
  if (turn.role === "user" && raw.startsWith("【卡片现状】")) {
    const reqMatch = raw.match(/用户需求：([^\n]*)/);
    const userNeed = reqMatch?.[1]?.trim() || "开始调整这张卡";
    return `<p class="engine-turn-need">${esc(userNeed)}</p><details class="engine-opening-meta"><summary>已带入本卡原文与类别规则</summary><p class="engine-original">${esc(raw)}</p></details>`;
  }
  if (turn.role === "assistant" && raw.includes("【卡草稿开始】") && raw.includes("【卡草稿结束】")) {
    const [before, rest] = raw.split("【卡草稿开始】");
    const [inside, after] = (rest || "").split("【卡草稿结束】");
    const prose = `${before || ""}\n${after || ""}`.trim();
    const note = prose
      ? `<p class="engine-original">${esc(prose)}</p>`
      : `<p class="engine-draft-synced-note">已生成新一版完整草稿并放入左侧编辑框，可直接微调或点顶栏「试问」测试效果。</p>`;
    return `${note}<details class="engine-raw-draft-block"><summary>查看本次起草原文</summary><p class="engine-original">${esc((inside || "").trim())}</p></details>`;
  }
  return `<p class="engine-original">${esc(raw)}</p>`;
}

export function setupCardConversations(services: {
  call?: InvokeFn;
  listen?: ListenFn;
  trialFocus?: () => TrialFocus | null;
  trialFocusTitle?: () => string | null;
  confirm: (text: string) => Promise<boolean>;
  library: () => EngineLibrary | null;
  onDraftReady: (draft: CardDraft, runtime: CardDockRuntime) => void;
  onStateChange: () => void;
}) {
  const api = engineApi(services.call);
  const listen = services.listen ?? (tauriListen as ListenFn);
  const sessions = new Map<string, CardDockRuntime>();
  let subscriptions: Promise<unknown> | null = null;
  let trialSubscription: Promise<unknown> | null = null;
  let lostSubscription: Promise<unknown> | null = null;
  let driverEpoch = 0;

  // Currently mounted right-side dock view
  let mounted: { host: HTMLElement; mode: "assist" | "trial"; runtime: CardDockRuntime; getTrialDraft: () => CardDraft | null; onClose: () => void } | null = null;
  const trialRecordsCache = new Map<string, Array<{ question: string; answer: string }>>();

  function subscribeLost(): Promise<unknown> {
    return (lostSubscription ??= listen<null>("ai-driver-lost", () => {
      driverEpoch++;
      for (const r of sessions.values()) {
        const affected = !!r.driver || r.busy;
        r.driver = null;
        r.request = null;
        if (!affected) continue;
        r.record.turns.forEach(t => { if (t.status === "pending") t.status = "failed"; });
        if (r.trial) { r.trial = undefined; r.needsReload = true; }
        r.busy = false;
        r.cancelled = false;
        r.error = "AI 连接已中断，已保留输入、候选和现有内容。下次发送时重新连接，不会自动重发。";
        const epoch = driverEpoch;
        void persist(r).catch(e => { if (epoch === driverEpoch) { r.error = `中断记录保存失败：${errorText(e)}`; paintDock(); } });
        paintDock();
      }
    }).catch(e => { lostSubscription = null; throw e; }));
  }

  function subscribe(): Promise<unknown> {
    if (!subscriptions) {
      subscriptions = (async () => {
        await subscribeLost();
        const off = await listen<CardMessageEvent>("making-card-message-event", ({ payload }) => {
          const r = [...sessions.values()].find(x => x.driver === payload.session_id && x.request === payload.request_id);
          if (r) void terminal(r, payload);
        });
        try {
          await listen<MakingMessageEventPayload>("making-message-event", ({ payload }) => {
            const r = [...sessions.values()].find(x => x.driver === payload.session_id && x.request === payload.message_id);
            if (!r || r.cancelled || payload.seq <= r.seq) return;
            r.seq = payload.seq;
            r.record.turns[r.record.turns.length - 1].text += payload.text;
            paintDock();
          });
        } catch (e) { off(); throw e; }
      })().catch(e => { subscriptions = null; throw e; });
    }
    return subscriptions;
  }

  function subscribeTrial(): Promise<unknown> {
    return (trialSubscription ??= subscribeLost()
      .then(() =>
        listen<CardTrialEvent>("trial-card-message-event", ({ payload }) => {
          const r = sessions.get(payload.conversation_id), trial = r?.trial;
          if (!r || !trial || trial.request !== payload.request_id) return;
          if (payload.type === "delta") {
            if (payload.seq > trial.seq) {
              trial.seq = payload.seq;
              trial.text += payload.text;
              paintDock();
            }
            return;
          }
          const finishedQuestion = trial.question;
          const finishedAnswer = payload.type === "done" ? payload.text : "";
          r.trial = undefined;
          r.needsReload = true;
          const epoch = driverEpoch;
          if (payload.type !== "done") r.error = payload.error;
          else if (r.record.card_id && finishedAnswer) {
            const existing = trialRecordsCache.get(r.record.card_id) || [];
            trialRecordsCache.set(r.record.card_id, [{ question: finishedQuestion, answer: finishedAnswer }, ...existing]);
          }
          void reloadTrial(r)
            .catch(e => { if (epoch === driverEpoch) r.error = `试问结束，但记录读取失败：${errorText(e)}。再次操作时会重试读取。`; })
            .finally(() => {
              if (epoch === driverEpoch) {
                r.busy = false;
                paintDock();
              }
            });
        }),
      )
      .catch(e => { trialSubscription = null; throw e; }));
  }

  async function reloadTrial(r: CardDockRuntime): Promise<void> {
    const epoch = driverEpoch;
    const saved = await api.loadConversation(r.owner, r.record.id);
    if (epoch !== driverEpoch) throw new Error("驱动状态已变化，请重试读取");
    r.record.turns = saved.turns;
    r.needsReload = false;
  }

  function persist(r: CardDockRuntime): Promise<void> {
    if (r.needsReload) return reloadTrial(r).then(() => persist(r));
    const owner = structuredClone(r.owner);
    const turns = structuredClone(r.record.turns);
    const candidate = r.draft ? structuredClone({ draft: r.draft, baseline: r.baseline }) : null;
    const job = r.queue.catch(() => {}).then(async () => {
      const result = await api.saveConversation(owner, r.record.id, r.record.title, turns, candidate);
      if (result.state === "discarded_deleted") {
        r.deleted = true;
        r.draft = null;
        r.error = "卡片已删除，会话不再保存。";
      }
    });
    r.queue = job;
    return job;
  }

  async function terminal(r: CardDockRuntime, event: CardMessageEvent): Promise<void> {
    const epoch = driverEpoch;
    r.request = null;
    const turn = r.record.turns[r.record.turns.length - 1];
    if (r.cancelled) turn.status = "cancelled";
    else if (event.type === "done") {
      turn.text = event.text;
      turn.status = "success";
      if (r.mode === "draft") {
        if (event.candidate?.slot_type === r.record.slot_type) {
          r.draft = structuredClone(event.candidate);
          services.onDraftReady(structuredClone(event.candidate), r);
        } else {
          r.error = "这次未得到有效的同类别候选，原候选已保留。";
        }
      }
    } else {
      turn.status = "failed";
      r.error = event.error;
    }
    paintDock();
    try { await persist(r); } catch (e) { if (epoch === driverEpoch) r.error = `会话保存失败：${errorText(e)}`; }
    finally {
      if (epoch === driverEpoch) {
        r.busy = false;
        paintDock();
        services.onStateChange();
      }
    }
  }

  async function send(r: CardDockRuntime, mode: "chat" | "draft"): Promise<void> {
    if (r.busy || r.deleted || (mode === "chat" && !r.input.trim())) return;
    const submitted = r.input;
    const epoch = driverEpoch;
    const stale = () => epoch !== driverEpoch;
    let consumedByOpening = false;
    const clearSubmitted = (): void => {
      if (r.input !== submitted) return;
      r.input = "";
      const ta = mounted?.runtime === r ? mounted.host.querySelector<HTMLTextAreaElement>("[data-assist-input]") : null;
      if (ta) ta.value = "";
    };
    r.busy = true;
    r.error = "";
    paintDock();
    try {
      await subscribe();
      if (stale()) return;
      await persist(r);
      if (stale()) return;
      if (r.deleted) { r.busy = false; paintDock(); return; }
      if (mode === "draft" && r.record.card_id) {
        const latest = await api.read();
        if (stale()) return;
        const card = latest.cards.find(c => c.id === r.record.card_id);
        if (!card) throw new Error("卡片已删除，不能继续起草。");
        if (r.baseline && JSON.stringify(card) !== JSON.stringify(r.baseline)) {
          throw new Error("卡片原文已变化，请重新打开新的陪改会话；现有候选保留。");
        }
      }
      if (!r.driver) {
        const start = await api.start(r.owner, r.record.id, submitted);
        if (stale()) { void api.end(start.session_id).catch(() => {}); return; }
        r.driver = start.session_id;
        if (start.opening !== null) {
          consumedByOpening = !!submitted.trim();
          if (consumedByOpening) clearSubmitted();
          r.record.turns.push({ role: "user", text: start.opening, status: "success", kind: "chat" });
          if (start.opening_reply !== null) r.record.turns.push({ role: "assistant", text: start.opening_reply, status: "success", kind: "chat" });
          if (start.opening_error) r.error = `开场附言未完成：${start.opening_error}`;
          await persist(r);
          if (stale()) return;
          if (consumedByOpening && (mode === "chat" || start.opening_error)) {
            r.busy = false;
            paintDock();
            services.onStateChange();
            return;
          }
        }
      }
      const text = consumedByOpening ? "" : submitted;
      clearSubmitted();
      r.record.turns.push({ role: "user", text: text || "起草到左侧", status: "success", kind: "chat" });
      await persist(r);
      if (stale()) return;
      r.record.turns.push({ role: "assistant", text: "", status: "pending", kind: "chat" });
      r.mode = mode;
      r.seq = -1;
      r.cancelled = false;
      r.request = crypto.randomUUID();
      paintDock();
      const request = r.request;
      try {
        await api.send(r.driver, request, text, mode);
      } catch (e) {
        if (r.request === request) await terminal(r, { type: "failed", error: errorText(e), session_id: r.driver, request_id: request });
      }
    } catch (e) {
      if (!stale()) { r.error = errorText(e); r.busy = false; paintDock(); }
    }
  }

  async function startTrial(r: CardDockRuntime, draftOverride: CardDraft | null): Promise<void> {
    if (r.busy || r.deleted) return;
    const text = r.trialInput.trim();
    if (!text) { r.error = "请先填写试问问题。"; paintDock(); return; }
    const effectiveDraft = draftOverride ?? r.draft;
    if (!effectiveDraft && !r.record.card_id) { r.error = "请先起草或填写卡片内容，再试问。"; paintDock(); return; }
    const focus = services.trialFocus?.();
    if (!focus) { r.error = "当前没有关注文档，请先在写作页打开要试问的文档。"; paintDock(); return; }

    r.busy = true;
    r.error = "";
    const epoch = driverEpoch;
    paintDock();
    try {
      await subscribeTrial();
      if (epoch !== driverEpoch) return;
      await persist(r);
      if (epoch !== driverEpoch) return;
      if (r.deleted) throw new Error("卡片已删除");
      const request = crypto.randomUUID();
      r.trialInput = "";
      const ta = mounted?.runtime === r ? mounted.host.querySelector<HTMLTextAreaElement>("[data-trial-input]") : null;
      if (ta) ta.value = "";
      r.trial = { request, question: text, text: "", seq: -1, cancelRequested: false };
      paintDock();
      try {
        await api.startTrial(r.owner, r.record.id, request, text, effectiveDraft ? structuredClone(effectiveDraft) : null, focus);
      } catch (e) {
        if (r.trial?.request === request) { r.trial = undefined; throw e; }
      }
    } catch (e) {
      if (epoch === driverEpoch) { r.error = errorText(e); r.busy = false; paintDock(); }
    }
  }

  function remember(record: CardSession): CardDockRuntime {
    const prior = sessions.get(record.id);
    if (prior) return prior;
    const interrupted = record.turns.some(t => t.status === "pending");
    record.turns.forEach(t => { if (t.status === "pending") t.status = "failed"; });
    const baseline = record.candidate
      ? record.candidate.baseline
      : record.card_id
        ? services.library()?.cards.find(c => c.id === record.card_id) ?? null
        : null;
    const r: CardDockRuntime = {
      record,
      owner: record.card_id ? { kind: "card", card_id: record.card_id } : { kind: "pending" },
      baseline: baseline ? structuredClone(baseline) : null,
      driver: null,
      request: null,
      mode: "chat",
      seq: -1,
      draft: record.candidate ? structuredClone(record.candidate.draft) : null,
      input: "",
      trialInput: "",
      busy: false,
      cancelled: false,
      error: interrupted ? "上次生成未完成，已保留现有内容，可继续提问。" : "",
      queue: Promise.resolve(),
      deleted: false,
    };
    sessions.set(record.id, r);
    return r;
  }

  function paintDock(): void {
    if (!mounted || !mounted.host.isConnected) return;
    const { host, mode, runtime: r } = mounted;
    const turnsBox = host.querySelector<HTMLElement>("[data-dock-turns]");
    const errEl = host.querySelector<HTMLElement>("[data-dock-error]");
    if (errEl) errEl.textContent = r.error;

    if (mode === "trial") {
      const focusNow = services.trialFocus?.();
      const focusTitle = services.trialFocusTitle?.();
      const focusBar = host.querySelector<HTMLElement>("[data-trial-focus-bar]");
      if (focusBar) {
        const draftLabel = mounted.getTrialDraft() ? "当前草稿" : "原文";
        focusBar.innerHTML = focusNow
          ? `关注文档：<strong>${esc(focusTitle ? `《${focusTitle}》` : "当前写作文档")}</strong>（只带本卡${draftLabel}试答，不影响日常讨论）`
          : `当前没有关注文档，请先在写作页打开要试问的文档。`;
      }
      if (turnsBox) {
        const cached = r.record.card_id ? (trialRecordsCache.get(r.record.card_id) || []) : [];
        const sessionTrials: Array<{ question: string; answer: string }> = [];
        for (let i = 0; i < r.record.turns.length; i++) {
          const t = r.record.turns[i];
          if (t.kind === "trial" && t.role === "assistant") {
            const prev = r.record.turns[i - 1];
            sessionTrials.unshift({ question: prev?.role === "user" ? prev.text : "", answer: t.text });
          }
        }
        const items = cached.length ? cached : sessionTrials;
        let html = "";
        if (r.trial) {
          html += `<article class="engine-trial-item is-streaming"><div class="engine-trial-q">问：${esc(r.trial.question)}</div><div class="engine-trial-a engine-original">${esc(r.trial.text || "生成中…")}</div></article>`;
        }
        html += items
          .map(it => `<article class="engine-trial-item"><div class="engine-trial-q">问：${esc(it.question)}</div><div class="engine-trial-a engine-original">${esc(it.answer)}</div></article>`)
          .join("");
        if (!html) {
          html = `<p class="engine-dock-empty">在下方提一个关于当前文档的问题，直接感受这张卡的效果；试问记录只供你回看，不进入 AI 陪改上下文。</p>`;
        }
        turnsBox.innerHTML = html;
      }
      const sendBtn = host.querySelector<HTMLButtonElement>("[data-trial-send]");
      const cancelBtn = host.querySelector<HTMLButtonElement>("[data-trial-cancel]");
      if (sendBtn) sendBtn.disabled = r.busy || r.deleted || !services.trialFocus?.();
      if (cancelBtn) {
        cancelBtn.hidden = !r.trial;
        cancelBtn.disabled = !!r.trial?.cancelRequested;
      }
      return;
    }

    // Assist mode
    if (turnsBox) {
      const chatTurns = r.record.turns.filter(t => t.kind !== "trial");
      turnsBox.innerHTML =
        chatTurns
          .map(t => `<article class="engine-turn engine-turn-${t.role}"><strong>${t.role === "user" ? "你" : "提示词助手"}</strong>${renderTurnContent(t)}${t.status !== "success" ? `<small>${({ pending: "生成中…", failed: "未完成", cancelled: "已取消" })[t.status]}</small>` : ""}</article>`)
          .join("") ||
        `<p class="engine-dock-empty">像写作页的 AI 陪想一样，在这里和助手聊你想怎么改。普通发送只聊天，点「起草到左侧」会把完整候选直接放入左侧编辑框。</p>`;
      turnsBox.scrollTop = turnsBox.scrollHeight;
    }
    host.querySelectorAll<HTMLButtonElement>("[data-assist-chat], [data-assist-draft]").forEach(b => {
      b.disabled = r.busy || r.deleted;
    });
    const cancelBtn = host.querySelector<HTMLButtonElement>("[data-assist-cancel]");
    if (cancelBtn) cancelBtn.hidden = !r.request || r.cancelled;
  }

  function mountDock(
    host: HTMLElement,
    mode: "assist" | "trial",
    r: CardDockRuntime,
    getTrialDraft: () => CardDraft | null,
    onClose: () => void,
  ): void {
    mounted = { host, mode, runtime: r, getTrialDraft, onClose };
    host.hidden = false;
    if (mode === "trial") {
      host.innerHTML = `
        <header class="engine-dock-head">
          <span class="engine-dock-title">试问</span>
          <button type="button" class="btn-quiet engine-dock-close" data-dock-close aria-label="收起试问">✕</button>
        </header>
        <div class="engine-trial-focus-bar" data-trial-focus-bar></div>
        <div class="engine-dock-turns" data-dock-turns tabindex="0"></div>
        <p class="engine-dock-error" data-dock-error role="alert"></p>
        <div class="engine-dock-composer">
          <textarea data-trial-input rows="2" aria-label="试问问题" placeholder="输入试问问题，例如：这场戏结尾是不是卸力了？"></textarea>
          <div class="engine-dock-actions">
            <button type="button" data-trial-cancel hidden>取消试问</button>
            <button type="button" class="btn-primary" data-trial-send>发起试问</button>
          </div>
        </div>
      `;
      const ta = host.querySelector<HTMLTextAreaElement>("[data-trial-input]")!;
      ta.value = r.trialInput;
      ta.addEventListener("input", () => { r.trialInput = ta.value; });
      host.querySelector("[data-dock-close]")!.addEventListener("click", onClose);
      host.querySelector("[data-trial-send]")!.addEventListener("click", () => { void startTrial(r, getTrialDraft()); });
      host.querySelector("[data-trial-cancel]")!.addEventListener("click", () => {
        const trial = r.trial;
        if (!trial || trial.cancelRequested) return;
        trial.cancelRequested = true;
        paintDock();
        void api.cancelTrial(r.record.id, trial.request).catch(e => {
          if (r.trial === trial) { trial.cancelRequested = false; r.error = errorText(e); paintDock(); }
        });
      });
      if (r.record.card_id) {
        const cid = r.record.card_id;
        void api.trialRecords(cid).then(res => {
          trialRecordsCache.set(cid, res.records.map(x => ({ question: x.question, answer: x.answer })));
          paintDock();
        }).catch(() => {});
      }
      paintDock();
      return;
    }

    host.innerHTML = `
      <header class="engine-dock-head">
        <span class="engine-dock-title">AI 陪改</span>
        <button type="button" class="btn-quiet engine-dock-close" data-dock-close aria-label="收起 AI 陪改">✕</button>
      </header>
      <div class="engine-dock-turns" data-dock-turns tabindex="0"></div>
      <p class="engine-dock-error" data-dock-error role="alert"></p>
      <div class="engine-dock-composer">
        <textarea data-assist-input rows="2" aria-label="AI 陪改输入" placeholder="告诉助手你想怎么调整这张卡…（普通发送只聊天）"></textarea>
        <div class="engine-dock-actions">
          <button type="button" data-assist-draft>起草到左侧</button>
          <button type="button" data-assist-cancel hidden>取消生成</button>
          <button type="button" class="btn-primary" data-assist-chat>发送</button>
        </div>
      </div>
    `;
    const ta = host.querySelector<HTMLTextAreaElement>("[data-assist-input]")!;
    ta.value = r.input;
    ta.addEventListener("input", () => { r.input = ta.value; });
    host.querySelector("[data-dock-close]")!.addEventListener("click", onClose);
    host.querySelector("[data-assist-chat]")!.addEventListener("click", () => { void send(r, "chat"); });
    host.querySelector("[data-assist-draft]")!.addEventListener("click", () => { void send(r, "draft"); });
    host.querySelector("[data-assist-cancel]")!.addEventListener("click", () => {
      if (!r.driver || !r.request || r.cancelled) return;
      const request = r.request;
      r.cancelled = true;
      paintDock();
      void api.cancel(r.driver, request).catch(e => {
        if (r.request === request) { r.cancelled = false; r.error = errorText(e); paintDock(); }
      });
    });
    paintDock();
  }

  function unmountDock(): void {
    if (mounted) {
      mounted.host.hidden = true;
      mounted.host.replaceChildren();
      mounted = null;
    }
  }

  async function ensureCardRuntime(card: CardCurrent): Promise<CardDockRuntime> {
    const existing = [...sessions.values()].find(r => !r.deleted && r.record.card_id === card.id);
    if (existing) return existing;
    const listed = await api.conversations({ kind: "card", card_id: card.id });
    if (listed.records.length) {
      const latest = listed.records[listed.records.length - 1];
      const loaded = await api.loadConversation({ kind: "card", card_id: card.id }, latest.id);
      return remember(loaded);
    }
    const created = await api.createConversation(card.id, `调整 ${card.name}`);
    return remember(created);
  }

  async function createNewCardSession(card: CardCurrent): Promise<CardDockRuntime> {
    const created = await api.createConversation(card.id, `调整 ${card.name}`);
    return remember(created);
  }

  async function beginPendingSession(slot: CardCurrent["slot_type"]): Promise<CardDockRuntime> {
    const created = await api.begin(slot, `新建${slot === "posture" ? "说法卡" : "做法卡"}`);
    return remember(created);
  }

  async function loadSession(owner: CardConversationOwner, id: string): Promise<CardDockRuntime> {
    const cached = sessions.get(id);
    if (cached && !cached.deleted) return cached;
    const loaded = await api.loadConversation(owner, id);
    return remember(loaded);
  }

  async function deleteSession(owner: CardConversationOwner, id: string): Promise<void> {
    const r = sessions.get(id);
    if (r?.busy) throw new Error("请先等待或取消生成，再删除会话。");
    await api.deleteConversation(owner, id);
    sessions.delete(id);
    if (r?.driver) void api.end(r.driver).catch(() => {});
    if (mounted?.runtime.record.id === id) unmountDock();
  }

  async function syncDraftToRuntime(r: CardDockRuntime, draft: CardDraft | null): Promise<void> {
    r.draft = draft ? structuredClone(draft) : null;
    await persist(r);
  }

  async function finishAfterCardSave(r: CardDockRuntime, saved: CardCurrent): Promise<void> {
    r.owner = { kind: "card", card_id: saved.id };
    r.record.card_id = saved.id;
    r.baseline = structuredClone(saved);
    r.draft = null;
    try { await persist(r); } catch { /* ignore */ }
    const driver = r.driver;
    r.driver = null;
    if (driver) void api.end(driver).catch(() => {});
  }

  return {
    mountDock,
    unmountDock,
    paintDock,
    ensureCardRuntime,
    createNewCardSession,
    beginPendingSession,
    loadSession,
    deleteSession,
    syncDraftToRuntime,
    finishAfterCardSave,
    getRuntime: (id: string) => sessions.get(id) ?? null,
    isBusy: () => mounted?.runtime.busy ?? false,
  };
}
