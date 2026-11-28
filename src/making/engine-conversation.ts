import { listen as tauriListen } from "@tauri-apps/api/event";
import type { InvokeFn, ListenFn, MakingMessageEventPayload } from "../project-api.ts";
import { engineApi, type CardCurrent, type CardDraft, type CardSession, type CardConversationOwner, type CardMessageEvent, type EngineLibrary, type TrialFocus, type CardTrialEvent } from "./engine-api.ts";
import { openCardPreview } from "./engine-card-preview.ts";

const esc = (text: string) => text.replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
const errorText = (e: unknown) => e instanceof Error ? e.message : String(e);

interface Runtime {
  record: CardSession; owner: CardConversationOwner; baseline: CardCurrent | null;
  driver: string | null; request: string | null; mode: "chat" | "draft"; seq: number;
  draft: CardDraft | null; input: string; busy: boolean; cancelled: boolean; error: string;
  queue: Promise<void>; deleted: boolean;
  scrollTop?: number;
  trial?: { request: string; question: string; text: string; seq: number; cancelRequested: boolean };
  needsReload?: boolean;
}

/** Formats turn text: hides raw draft marker blocks and collapses system opening boilerplate visually while keeping textContent intact. */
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
    const note = prose ? `<p class="engine-original">${esc(prose)}</p>` : `<p class="engine-draft-synced-note">已把起草内容同步至左侧稿纸，可直接点左侧文字微调或点左下角试问。</p>`;
    return `${note}<details class="engine-raw-draft-block"><summary>已同步至左侧卡片稿纸</summary><p class="engine-original">【卡草稿开始】${esc(inside || "")}【卡草稿结束】</p></details>`;
  }
  return `<p class="engine-original">${esc(raw)}</p>`;
}

export function setupCardConversations(services: {
  call?: InvokeFn; listen?: ListenFn;
  trialFocus?: () => TrialFocus | null;
  trialFocusTitle?: () => string | null;
  dialog: (title: string, body: string) => HTMLDialogElement;
  confirm: (text: string) => Promise<boolean>;
  library: () => EngineLibrary | null;
  saved: (card: CardCurrent) => Promise<void>;
}) {
  const api = engineApi(services.call);
  const listen = services.listen ?? tauriListen as ListenFn;
  const sessions = new Map<string, Runtime>();
  let visible: { runtime: Runtime; dialog: HTMLDialogElement } | null = null;
  let subscriptions: Promise<unknown> | null = null;
  let driverEpoch = 0;
  let lostSubscription: Promise<unknown> | null = null;

  function subscribeLost(): Promise<unknown> {
    return lostSubscription ??= listen<null>('ai-driver-lost', () => {
      driverEpoch++;
      for (const r of sessions.values()) {
        const affected = !!r.driver || r.busy;
        r.driver = null; r.request = null;
        if (!affected) continue;
        r.record.turns.forEach(t => { if (t.status === 'pending') t.status = 'failed'; });
        if (r.trial) { r.trial = undefined; r.needsReload = true; }
        r.busy = false; r.cancelled = false;
        r.error = 'AI 连接已中断，已保留输入、候选和现有内容。下次发送时重新连接，不会自动重发。';
        const epoch = driverEpoch;
        void persist(r).catch(e => { if (epoch === driverEpoch) { r.error = `中断记录保存失败：${errorText(e)}`; paint(r); } });
        paint(r);
      }
    }).catch(e => { lostSubscription = null; throw e; });
  }

  function renderManuscriptSheet(r: Runtime): string {
    const activeDoc = services.trialFocusTitle?.() ?? (services.trialFocus?.() ? "当前关注文档" : null);
    const source = r.draft ?? (r.baseline ? {
      slot_type: r.baseline.slot_type,
      name: r.baseline.name,
      body: r.baseline.body,
      use_when: r.baseline.use_when ?? "",
      avoid_when: r.baseline.avoid_when ?? "",
    } : null);
    const isReq = r.record.slot_type === "requirement";
    const statusHtml = r.draft
      ? `<span class="engine-studio-status"><span class="ns-dot ns-dot-amber-glow"></span>草稿未保存</span>`
      : `<span class="engine-studio-status">${r.baseline ? "当前已保存原文" : "尚无草稿（在右侧聊天后点起草）"}</span>`;
    const typeDot = isReq ? "ns-dot-green" : "ns-dot-blue";
    const typeLabel = isReq ? "做法卡" : "说法卡";
    return `
      <div class="engine-studio-left-top">
        <span class="engine-type-pill"><span class="ns-dot ${typeDot}"></span>${typeLabel}</span>
        ${statusHtml}
      </div>
      <div class="engine-studio-sheet">
        <h3 class="engine-studio-card-title">${esc(source?.name || (r.record.card_id ? "未命名卡片" : `新建${typeLabel}`))}</h3>
        ${isReq ? `
          <div class="engine-when-box">
            <div class="engine-when-col">
              <small><span class="ns-dot ns-dot-green"></span>何时用</small>
              <p class="engine-original">${esc(source?.use_when || "（待起草适用情形）")}</p>
            </div>
            <div class="engine-when-col">
              <small><span class="ns-dot ns-dot-amber"></span>何时不用</small>
              <p class="engine-original">${esc(source?.avoid_when || "（待起草不适用情形）")}</p>
            </div>
          </div>
        ` : ""}
        <div class="engine-studio-prose">
          <p class="engine-original">${esc(source?.body || "在右侧告诉提示词助手你的想法，点击「根据对话起草」后，草稿会实时呈现在这张稿纸上。")}</p>
        </div>
      </div>
      <div class="engine-studio-left-foot">
        <span class="engine-trial-focus-hint">${activeDoc ? `试问文档：${esc(activeDoc)}` : "未打开试问关注文档"}</span>
      </div>
    `;
  }

  function paint(r: Runtime): void {
    if (visible?.runtime !== r || !visible.dialog.isConnected) return;
    const host = visible.dialog.querySelector('.engine-dialog-body')!;
    const manuscript = host.querySelector('[data-studio-manuscript]');
    if (manuscript) manuscript.innerHTML = renderManuscriptSheet(r);
    // Keep the composer node stable while streaming so typing/focus is never lost.
    host.querySelector('[data-turns]')!.innerHTML = r.record.turns.map(t => `<article class="engine-turn engine-turn-${t.role}"><strong>${t.role === "user" ? "你" : t.kind === "trial" ? "AI" : "提示词助手"}${t.kind === "trial" ? " · 试问" : ""}</strong>${renderTurnContent(t)}<small>${({ pending: "生成中…", failed: "未完成", cancelled: "已取消", success: "" })[t.status]}</small></article>`).join("") || '<p class="engine-chat-empty">说说你希望这张卡怎样帮助你。</p>';
    if (r.trial) host.querySelector('[data-turns]')!.insertAdjacentHTML('beforeend', `<article class="engine-turn engine-turn-trial"><strong>试问 · 生成中</strong><p class="engine-original">${esc(r.trial.question)}</p><p class="engine-original">${esc(r.trial.text)}</p></article>`);
    host.querySelector('[data-session-error]')!.textContent = r.error;
    host.querySelector<HTMLButtonElement>('[data-preview]')!.hidden = !r.draft;
    host.querySelectorAll<HTMLButtonElement>('[data-chat], [data-draft], [data-preview]').forEach(b => { b.disabled = r.busy || r.deleted; });
    host.querySelector<HTMLButtonElement>('[data-cancel]')!.hidden = !r.request || r.cancelled;
    host.querySelector<HTMLButtonElement>('[data-trial]')!.disabled = r.busy || r.deleted;
    host.querySelector<HTMLButtonElement>('[data-trial-cancel]')!.hidden = !r.trial;
    host.querySelector<HTMLButtonElement>('[data-trial-cancel]')!.disabled = !!r.trial?.cancelRequested;
  }

  async function reloadTrial(r: Runtime): Promise<void> {
    const epoch = driverEpoch;
    const saved = await api.loadConversation(r.owner, r.record.id);
    if (epoch !== driverEpoch) throw new Error('驱动状态已变化，请重试读取');
    r.record.turns = saved.turns; r.needsReload = false;
  }

  function persist(r: Runtime): Promise<void> {
    if (r.needsReload) return reloadTrial(r).then(() => persist(r));
    const owner = structuredClone(r.owner), turns = structuredClone(r.record.turns);
    const candidate = r.draft ? structuredClone({ draft: r.draft, baseline: r.baseline }) : null;
    const job = r.queue.catch(() => {}).then(async () => {
      const result = await api.saveConversation(owner, r.record.id, r.record.title, turns, candidate);
      if (result.state === "discarded_deleted") { r.deleted = true; r.draft = null; r.error = "卡片已删除，会话不再保存。"; }
    });
    r.queue = job; return job;
  }

  async function terminal(r: Runtime, event: CardMessageEvent): Promise<void> {
    const epoch = driverEpoch;
    r.request = null;
    const turn = r.record.turns[r.record.turns.length - 1];
    if (r.cancelled) turn.status = "cancelled";
    else if (event.type === "done") {
      turn.text = event.text; turn.status = "success";
      if (r.mode === "draft") {
        if (event.candidate?.slot_type === r.record.slot_type) r.draft = structuredClone(event.candidate);
        else r.error = "这次未得到有效的同类别候选，原候选已保留。";
      }
    } else { turn.status = "failed"; r.error = event.error; }
    paint(r);
    try { await persist(r); } catch (e) { if (epoch === driverEpoch) r.error = `会话保存失败：${errorText(e)}`; }
    finally { if (epoch === driverEpoch) { r.busy = false; paint(r); } }
  }

  function subscribe(): Promise<unknown> {
    if (!subscriptions) subscriptions = (async () => {
      await subscribeLost();
      const off = await listen<CardMessageEvent>('making-card-message-event', ({ payload }) => {
        const r = [...sessions.values()].find(x => x.driver === payload.session_id && x.request === payload.request_id);
        if (r) void terminal(r, payload);
      });
      try {
        await listen<MakingMessageEventPayload>('making-message-event', ({ payload }) => {
          const r = [...sessions.values()].find(x => x.driver === payload.session_id && x.request === payload.message_id);
          if (!r || r.cancelled || payload.seq <= r.seq) return;
          r.seq = payload.seq; r.record.turns[r.record.turns.length - 1].text += payload.text; paint(r);
        });
      } catch (e) { off(); throw e; }
    })().catch(e => { subscriptions = null; throw e; });
    return subscriptions;
  }

  async function send(r: Runtime, mode: "chat" | "draft"): Promise<void> {
    if (r.busy || r.deleted || (mode === "chat" && !r.input.trim())) return;
    const submitted = r.input;
    const epoch = driverEpoch;
    const stale = () => epoch !== driverEpoch;
    let consumedByOpening = false;
    const clearSubmitted = (): void => {
      if (r.input !== submitted) return;
      r.input = "";
      if (visible?.runtime === r) visible.dialog.querySelector<HTMLTextAreaElement>('textarea')!.value = "";
    };
    r.busy = true; r.error = ""; paint(r);
    try {
      await subscribe();
      if (stale()) return;
      await persist(r);
      if (stale()) return;
      if (r.deleted) { r.busy = false; paint(r); return; }
      if (mode === "draft" && r.record.card_id) {
        const latest = await api.read();
        if (stale()) return;
        const card = latest.cards.find(c => c.id === r.record.card_id);
        if (!card) throw new Error("卡片已删除，不能继续起草。");
        if (r.baseline && JSON.stringify(card) !== JSON.stringify(r.baseline)) throw new Error("卡片原文已变化，请重新打开新的修改会话；现有候选保留。");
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
          if (consumedByOpening && (mode === "chat" || start.opening_error)) { r.busy = false; paint(r); return; }
        }
      }
      const text = consumedByOpening ? "" : submitted; clearSubmitted();
      r.record.turns.push({ role: "user", text: text || "根据对话起草", status: "success", kind: "chat" });
      await persist(r);
      if (stale()) return;
      r.record.turns.push({ role: "assistant", text: "", status: "pending", kind: "chat" });
      r.mode = mode; r.seq = -1; r.cancelled = false; r.request = crypto.randomUUID();
      paint(r);
      const request = r.request;
      try { await api.send(r.driver, request, text, mode); }
      catch (e) { if (r.request === request) await terminal(r, { type: "failed", error: errorText(e), session_id: r.driver, request_id: request }); }
    } catch (e) { if (!stale()) { r.error = errorText(e); r.busy = false; paint(r); } }
  }

  function show(r: Runtime): void {
    visible?.dialog.close();
    const d = services.dialog(
      `${r.record.card_id ? "助手陪改" : "创建卡片"} · ${r.record.slot_type === "posture" ? "说法卡" : "做法卡"}`,
      `<div class="engine-studio-grid">
        <section class="engine-studio-manuscript" data-studio-manuscript aria-label="实时卡片稿纸"></section>
        <section class="engine-studio-chat" aria-label="提示词助手对话">
          <div data-turns tabindex="0"></div>
          <p data-session-error role="alert"></p>
          <div class="engine-composer">
            <label class="engine-composer-label"><span class="sr-only">会话</span><textarea aria-label="会话输入" rows="3" placeholder="继续告诉助手怎么改…（普通发送只聊天）"></textarea></label>
            <div class="engine-composer-actions">
              <button type="button" data-draft>根据对话起草</button>
              <button type="button" data-preview class="btn-primary">核对候选</button>
              <button type="button" data-cancel>取消生成</button>
              <button type="button" data-chat class="btn-primary">发送</button>
            </div>
          </div>
        </section>
      </div>`,
    );
    d.classList.add('engine-conversation'); visible = { runtime: r, dialog: d };
    d.querySelector('.engine-composer-actions')!.insertAdjacentHTML('beforeend', '<button type="button" data-trial>试问</button><button type="button" data-trial-cancel hidden>取消试问</button>');
    d.querySelector('[data-trial]')!.addEventListener('click', () => trialForm(r));
    d.querySelector('[data-trial-cancel]')!.addEventListener('click', () => {
      const trial = r.trial; if (!trial || trial.cancelRequested) return;
      trial.cancelRequested = true; paint(r);
      void api.cancelTrial(r.record.id, trial.request).catch(e => { if (r.trial === trial) { trial.cancelRequested = false; r.error = errorText(e); paint(r); } });
    });
    const turns = d.querySelector<HTMLElement>('[data-turns]')!;
    turns.addEventListener('scroll', () => { r.scrollTop = turns.scrollTop; });
    d.addEventListener('close', () => { if (visible?.dialog === d) visible = null; });
    const input = d.querySelector('textarea')!; input.value = r.input; input.addEventListener('input', () => { r.input = input.value; });
    d.querySelector('[data-chat]')!.addEventListener('click', () => { void send(r, "chat"); });
    d.querySelector('[data-draft]')!.addEventListener('click', () => { void send(r, "draft"); });
    d.querySelector('[data-cancel]')!.addEventListener('click', () => {
      if (!r.driver || !r.request || r.cancelled) return;
      const request = r.request; r.cancelled = true; paint(r);
      void api.cancel(r.driver, request).catch(e => { if (r.request === request) { r.cancelled = false; r.error = errorText(e); paint(r); } });
    });
    d.querySelector('[data-preview]')!.addEventListener('click', () => { void preview(r); });
    paint(r); turns.scrollTop = r.scrollTop || 0; input.focus({ preventScroll: true });
  }

  let trialSubscription: Promise<unknown> | null = null;
  function subscribeTrial(): Promise<unknown> {
    return trialSubscription ??= subscribeLost().then(() => listen<CardTrialEvent>('trial-card-message-event', ({ payload }) => {
      const r = sessions.get(payload.conversation_id), trial = r?.trial;
      if (!r || !trial || trial.request !== payload.request_id) return;
      if (payload.type === 'delta') {
        if (payload.seq > trial.seq) { trial.seq = payload.seq; trial.text += payload.text; paint(r); }
        return;
      }
      r.trial = undefined;
      r.needsReload = true;
      const epoch = driverEpoch;
      if (payload.type !== 'done') r.error = payload.error;
      void reloadTrial(r).catch(e => { if (epoch === driverEpoch) r.error = `试问结束，但记录读取失败：${errorText(e)}。再次操作时会重试读取。`; }).finally(() => { if (epoch === driverEpoch) { r.busy = false; paint(r); } });
    })).catch(e => { trialSubscription = null; throw e; });
  }

  function trialForm(r: Runtime): void {
    if (r.busy || r.deleted) return;
    const focusNow = services.trialFocus?.();
    const focusHint = focusNow ? "当前已绑定写作页关注文档。" : "当前没有关注文档，请先在写作页打开要试问的文档。";
    const d = services.dialog('试问 · 先核对问题', `<p>只试这张卡与当前正在写的文档。有候选时优先试候选。问答仅供回看，不进入调整会话的 AI 历史。</p><p class="engine-trial-focus-status">${esc(focusHint)}</p><label>试问问题<textarea data-trial-question rows="4"></textarea></label><p data-trial-error role="alert"></p><button type="button" data-trial-start class="btn-primary">开始试问</button>`);
    const question = d.querySelector<HTMLTextAreaElement>('[data-trial-question]')!;
    const start = d.querySelector<HTMLButtonElement>('[data-trial-start]')!;
    let preparing = false;
    start.addEventListener('click', () => { void (async () => {
      if (preparing || r.busy) return;
      const text = question.value.trim();
      const error = d.querySelector('[data-trial-error]')!;
      if (!text) { error.textContent = '请先填写并核对试问问题。'; question.focus(); return; }
      if (!r.draft && !r.record.card_id) { error.textContent = '请先起草这张卡，再试问。'; return; }
      preparing = true; start.disabled = true; r.busy = true; paint(r);
      const epoch = driverEpoch;
      try {
        await subscribeTrial(); if (epoch !== driverEpoch) return; await persist(r);
        if (epoch !== driverEpoch) return;
        if (!d.isConnected || !d.open) { r.busy = false; paint(r); return; }
        if (r.deleted) throw new Error('卡片已删除');
        const focus = services.trialFocus?.();
        if (!focus) throw new Error('当前没有关注文档，请先在写作页打开要试问的文档。');
        const request = crypto.randomUUID();
        r.trial = { request, question: text, text: '', seq: -1, cancelRequested: false }; paint(r);
        try { await api.startTrial(r.owner, r.record.id, request, text, r.draft ? structuredClone(r.draft) : null, focus); }
        catch (e) { if (r.trial?.request === request) { r.trial = undefined; throw e; } }
        if (epoch !== driverEpoch) return;
        d.close();
      } catch (e) { if (epoch === driverEpoch) { error.textContent = errorText(e); r.error = errorText(e); r.busy = false; paint(r); } }
      finally { preparing = false; start.disabled = false; }
    })(); });
    question.focus();
  }

  async function preview(r: Runtime): Promise<void> {
    if (!r.draft || r.busy || r.deleted) return;
    r.busy = true; paint(r);
    try {
      await persist(r); const library = await api.read();
      if (r.deleted) { r.busy = false; paint(r); return; }
      const previewDialog = openCardPreview({ conversationId: r.record.id, draft: r.draft, baseline: r.baseline, library, call: services.call,
        onEdited() { paint(r); void persist(r).catch(e => { r.error = `候选保存失败：${errorText(e)}`; paint(r); }); },
        beforeSave: async () => { await persist(r); if (r.deleted) throw new Error("卡片已删除"); },
        onSaved(card) {
          r.owner = { kind: "card", card_id: card.id }; r.record.card_id = card.id; r.baseline = structuredClone(card); r.draft = null;
          void persist(r).catch(e => { r.error = `卡片已保存，但会话候选清除失败：${errorText(e)}`; show(r); });
          const driver = r.driver; r.driver = null;
          if (driver) void api.end(driver).catch(e => { r.error = errorText(e); paint(r); });
          if (visible?.runtime === r) visible.dialog.close();
          void services.saved(card).catch(e => { r.error = errorText(e); paint(r); });
        } });
      previewDialog.addEventListener('close', () => {
        r.busy = false; paint(r);
        if (visible?.runtime === r && visible.dialog.open && r.draft) visible.dialog.querySelector<HTMLButtonElement>('[data-preview]')?.focus({ preventScroll: true });
      });
    } catch (e) { r.error = errorText(e); r.busy = false; paint(r); }
  }

  function remember(record: CardSession): Runtime {
    const prior = sessions.get(record.id); if (prior) return prior;
    const interrupted = record.turns.some(t => t.status === "pending");
    record.turns.forEach(t => { if (t.status === "pending") t.status = "failed"; });
    const baseline = record.candidate ? record.candidate.baseline : record.card_id ? services.library()?.cards.find(c => c.id === record.card_id) : null;
    const r: Runtime = { record, owner: record.card_id ? { kind: "card", card_id: record.card_id } : { kind: "pending" }, baseline: baseline ? structuredClone(baseline) : null, driver: null, request: null, mode: "chat", seq: -1, draft: null, input: "", busy: false, cancelled: false, error: "", queue: Promise.resolve(), deleted: false };
    if (interrupted) r.error = "上次生成未完成，已保留现有内容，可继续提问。";
    if (record.candidate) r.draft = structuredClone(record.candidate.draft);
    sessions.set(record.id, r); return r;
  }

  async function create(slot: CardCurrent["slot_type"], card?: CardCurrent): Promise<void> {
    const record = card ? await api.createConversation(card.id, `修改${card.name}`) : await api.begin(slot, `创建${slot === "posture" ? "说法卡" : "做法卡"}`);
    show(remember(record));
  }

  async function browse(owner: CardConversationOwner): Promise<void> {
    const d = services.dialog(owner.kind === "pending" ? "尚未保存的创建会话" : "卡片会话", '<p>正在读取…</p>');
    try {
      const result = await api.conversations(owner); if (!d.isConnected) return;
      const body = d.querySelector('.engine-dialog-body')!;
      body.innerHTML = `<p role="alert">${result.warnings.map(esc).join("\n")}</p>${result.records.length ? "" : "<p>尚无会话。</p>"}`;
      for (const item of result.records) {
        const row = document.createElement('div'); row.className = 'engine-session-row';
        const open = document.createElement('button'); open.textContent = item.title || '未命名会话';
        open.addEventListener('click', () => { open.disabled = true; void (async () => {
          try { const r = sessions.get(item.id) ?? remember(await api.loadConversation(owner, item.id)); if (d.isConnected) { d.close(); show(r); } }
          catch (e) { open.disabled = false; body.querySelector('[role=alert]')!.textContent = errorText(e); }
        })(); });
        const remove = document.createElement('button'); remove.textContent = '删除会话';
        remove.addEventListener('click', () => { void (async () => {
          const r = sessions.get(item.id);
          if (r?.busy) { body.querySelector('[role=alert]')!.textContent = '请先等待或取消生成，再删除会话。'; return; }
          if (!await services.confirm('删除这场会话？其记录将删除，卡片原文保留。')) return;
          try { await api.deleteConversation(owner, item.id); sessions.delete(item.id); if (r?.driver) await api.end(r.driver); row.remove(); }
          catch (e) { body.querySelector('[role=alert]')!.textContent = errorText(e); }
        })(); });
        row.append(open, remove); body.append(row);
      }
    } catch (e) { if (d.isConnected) d.querySelector('.engine-dialog-body')!.textContent = errorText(e); }
  }

  return { create, browse };
}
