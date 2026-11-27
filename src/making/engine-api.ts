import { invoke } from "@tauri-apps/api/core";
import type { InvokeFn } from "../project-api.ts";

/** Matches card_store.rs; optional fields are omitted for posture cards. */
export interface CardCurrent {
  id: string; slot_type: "posture" | "requirement"; name: string; body: string;
  use_when?: string | null; avoid_when?: string | null; created_at: string; updated_at: string;
}
export interface CardHistoryEntry {
  seq: number; saved_at: string; action: "save" | "restore" | "migrate";
  slot_type: CardCurrent["slot_type"]; name: string; body: string;
  use_when?: string | null; avoid_when?: string | null;
}
export interface EnginePreset { id: string; name: string; card_ids: string[] }
export interface EngineLibrary { cards: CardCurrent[]; presets: EnginePreset[]; active_preset_id: string | null; warnings: string[] }
export interface EngineLegacyRecord {
  id: string; kind: "conversation" | "trial"; preset_id: string | null; title: string;
}
export interface EngineLegacyIndex { records: EngineLegacyRecord[]; warnings: string[] }
export interface CardDraft {
  slot_type: CardCurrent["slot_type"]; name: string; body: string;
  use_when?: string | null; avoid_when?: string | null;
}
export interface CardImpact { preset_ids: string[]; active_preset_id: string | null }
export type CardConversationOwner = { kind: "pending" } | { kind: "card"; card_id: string };
export interface CardTurn { role: "user" | "assistant"; text: string; status: "pending" | "success" | "failed" | "cancelled"; kind?: string | null }
export interface CardSessionSummary { id: string; card_id: string | null; slot_type: CardCurrent["slot_type"]; title: string; created_at: string; updated_at: string }
export interface CardCandidate { draft: CardDraft; baseline: CardCurrent | null }
export interface TrialFocus { project_path: string; document_id: string; document_version: string | null; snapshot: string | null }
export type CardTrialEvent = { conversation_id: string; request_id: string } & ({ type: 'delta'; seq: number; text: string } | { type: 'done'; text: string; sent_confirmed: boolean } | { type: 'failed' | 'cancelled'; error: string });
export interface CardSession extends CardSessionSummary { turns: CardTurn[]; candidate?: CardCandidate | null }
export interface CardSessionStart { session_id: string; opening: string | null; opening_reply: string | null; opening_error: string | null }
export type CardMessageEvent = { session_id: string; request_id: string } & ({ type: "done"; text: string; candidate: CardDraft | null; sent_confirmed: boolean } | { type: "failed"; error: string });
export function engineApi(call: InvokeFn = invoke) {
  return {
    startTrial: (owner: CardConversationOwner, conversationId: string, requestId: string, question: string, draft: CardDraft | null, focus: TrialFocus) => call<{ request_id: string }>('trial_card_start', { owner, conversationId, requestId, question, draft, focus }),
    createPreset: (name: string, cardIds: string[]) => call<EnginePreset>("preset_create", { name, cardIds }),
    setPresetCards: (presetId: string, baselineCardIds: string[], cardIds: string[]) => call<EnginePreset>("preset_set_cards", { presetId, baselineCardIds, cardIds }),
    deletePreset: (presetId: string) => call<void>("preset_delete", { presetId }),
    deletedPresets: () => call<{ records: { preset_id: string; name: string; deleted_at: string }[] }>("preset_deleted_list", {}),
    trialRecords: (cardId: string) => call<{ records: { conversation_id: string; turn_index: number; question: string; answer: string }[]; warnings: string[] }>("trial_card_list", { cardId }),
    cancelTrial: (conversationId: string, requestId: string) => call<void>("trial_card_cancel", { conversationId, requestId }),
    begin: (slotType: CardCurrent["slot_type"], title: string) => call<CardSession>("making_creation_begin", { slotType, title }),
    createConversation: (cardId: string, title: string) => call<CardSession>("making_card_conversation_create", { cardId, title }),
    conversations: (owner: CardConversationOwner) => call<{ records: CardSessionSummary[]; warnings: string[] }>("making_card_conversation_list", { owner }),
    loadConversation: (owner: CardConversationOwner, conversationId: string) => call<CardSession>("making_card_conversation_load", { owner, conversationId }),
    saveConversation: (owner: CardConversationOwner, conversationId: string, title: string, turns: CardTurn[], candidate: CardCandidate | null = null) => call<{ state: "saved" | "discarded_deleted" }>("making_card_conversation_save", { owner, conversationId, title, turns, candidate }),
    deleteConversation: (owner: CardConversationOwner, conversationId: string) => call<void>("making_card_conversation_delete", { owner, conversationId }),
    start: (owner: CardConversationOwner, conversationId: string, requirement?: string) => call<CardSessionStart>("making_card_session_start", { owner, conversationId, ...(requirement === undefined ? {} : { requirement }) }),
    send: (sessionId: string, requestId: string, text: string, mode: "chat" | "draft") => call<{ request_id: string }>("making_card_message_send", { sessionId, requestId, text, mode }),
    cancel: (sessionId: string, requestId: string) => call<void>("making_card_message_cancel", { sessionId, requestId }),
    end: (sessionId: string) => call<void>("making_card_session_end", { sessionId }),
    read: () => call<EngineLibrary>("engine_library_read"),
    legacyIndex: () => call<EngineLegacyIndex>("engine_legacy_index"),
    activate: (presetId: string) => call<void>("engine_preset_activate", { presetId }),
    deactivate: () => call<void>("engine_preset_deactivate"),
    rename: (presetId: string, name: string) => call<void>("engine_preset_rename", { presetId, name }),
    history: (cardId: string) => call<CardHistoryEntry[]>("engine_card_history", { cardId }),
    restore: (cardId: string, seq: number, baseline: CardCurrent, impact: CardImpact) =>
      call<CardCurrent>("engine_card_restore", { cardId, seq, baseline, impact }),
    confirmCreation: (conversationId: string, draft: CardDraft) =>
      call<CardCurrent>("card_confirm_creation", { conversationId, draft }),
    saveCard: (cardId: string, baseline: CardCurrent, impact: CardImpact, draft: CardDraft) =>
      call<CardCurrent>("card_save", { cardId, baseline, impact, draft }),
    copyCard: (cardId: string, baseline: CardCurrent) =>
      call<CardCurrent>("card_copy", { cardId, baseline }),
    deleteCard: (cardId: string, baseline: CardCurrent, impact: CardImpact) =>
      call<void>("card_delete", { cardId, baseline, impact }),
  };
}
