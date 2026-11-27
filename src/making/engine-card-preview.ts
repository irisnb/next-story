import { engineApi, type CardCurrent, type CardDraft, type CardImpact, type EngineLibrary } from "./engine-api.ts";
import type { InvokeFn } from "../project-api.ts";
import { keepDialogTabFocus } from "./engine-dialog-focus.ts";

/** A candidate lives outside the library until this dialog's single save action. */
export function openCardPreview(options: {
  conversationId: string;
  draft: CardDraft;
  baseline: CardCurrent | null;
  library: EngineLibrary;
  call?: InvokeFn;
  onSaved: (card: CardCurrent) => void;
  onEdited?: () => void;
  beforeSave?: () => Promise<void>;
}): HTMLDialogElement {
  const api = engineApi(options.call);
  const baseline = options.baseline ? structuredClone(options.baseline) : null;
  const affected = options.library.presets.filter(p => baseline && p.card_ids.includes(baseline.id));
  const impact: CardImpact = { preset_ids: affected.map(p => p.id), active_preset_id: options.library.active_preset_id };
  const origin = document.activeElement as HTMLElement | null;
  const dialog = document.createElement("dialog");
  dialog.className = "engine-dialog engine-card-preview";
  dialog.setAttribute("aria-label", "核对并保存这张卡");
  const header = document.createElement("header");
  const title = document.createElement("h2"); title.textContent = "核对并保存这张卡"; header.append(title);
  const body = document.createElement("div"); body.className = "engine-dialog-body";
  const description = document.createElement("p");
  description.textContent = `${options.draft.slot_type === "posture" ? "说法卡" : "做法卡"} · 类别固定 · 候选尚未保存。${baseline ? "只保存这一张，旧原文进入历史版本。" : "首次保存后，会话归属新卡。"}引用预设：${affected.map(p => p.name).join("、") || "无"}。${affected.some(p => p.id === impact.active_preset_id) ? "在用预设下一轮使用新写法，正在生成的回复不变。" : "不会自动启用预设。"}`;
  body.append(description);
  const fields = new Map<string, HTMLInputElement | HTMLTextAreaElement>();
  for (const [key, label] of [["name", "卡名"], ...(options.draft.slot_type === "requirement" ? [["use_when", "什么情况下用"], ["avoid_when", "什么情况下不用"]] : []), ["body", "正文 · 完整候选"]]) {
    const row = document.createElement("label"); row.textContent = label;
    const input = document.createElement(key === "name" ? "input" : "textarea");
    input.value = options.draft[key as keyof CardDraft] || "";
    input.dataset.draftField = key; input.required = true;
    input.addEventListener("input", () => { Object.assign(options.draft, { [key]: input.value }); options.onEdited?.(); });
    row.append(input); body.append(row); fields.set(key, input);
  }
  const error = document.createElement("p"); error.setAttribute("role", "alert"); body.append(error);
  const footer = document.createElement("footer");
  const cancel = document.createElement("button"); cancel.type = "button"; cancel.textContent = "取消，保留草稿";
  const save = document.createElement("button"); save.type = "button"; save.textContent = "确认保存"; save.dataset.confirmCard = "";
  let busy = false;
  cancel.addEventListener("click", () => { if (!busy) dialog.close(); });
  dialog.addEventListener("cancel", e => { if (busy) e.preventDefault(); });
  dialog.addEventListener("close", () => { dialog.remove(); if (origin?.isConnected) origin.focus(); });
  save.addEventListener("click", () => {
    if (busy) return;
    if ([...fields.values()].some(input => !input.value.trim())) { error.textContent = "请填写卡名、正文和该类别需要的适用情形。"; return; }
    const draft = structuredClone(options.draft);
    if ([...draft.body].length > 2000 || [...(draft.use_when || "") + (draft.avoid_when || "")].length > 400) { error.textContent = "正文最多 2000 字，适用与不适用情形合计最多 400 字。"; return; }
    busy = true; save.disabled = cancel.disabled = true;
    fields.forEach(input => { input.disabled = true; });
    void (async () => {
      try {
        await options.beforeSave?.();
        const card = baseline ? await api.saveCard(baseline.id, baseline, impact, draft) : await api.confirmCreation(options.conversationId, draft);
        dialog.close(); options.onSaved(card);
      } catch (e) { error.textContent = `未确认保存成功：${e instanceof Error ? e.message : String(e)}。候选已保留。`; }
      finally { busy = false; save.disabled = cancel.disabled = false; fields.forEach(input => { input.disabled = false; }); }
    })();
  });
  footer.append(cancel, save); dialog.append(header, body, footer); keepDialogTabFocus(dialog); document.body.append(dialog); dialog.showModal();
  return dialog;
}
