//! A card session replays eligible archive turns once, then retains the making-only driver session.
use super::*;
use crate::chain_library::card_store::{CardContent, CardSlotType};
use crate::chain_library::engine::storage::ipc::{making_card_conversation_load, Owner};

pub(super) const MAKING_GUARD_RULES: &str = "调整守则：只讨论当前这一张卡。普通发送只聊天，只有本轮明确选择「根据对话起草」才输出一个草稿块。\n只依据用户口述、本卡原文和用户自己转述的反馈，不读取作品，不编造缺失原文。用用户听得懂的话，术语用大白话解释，遇到关键歧义才适量澄清。每条要求都要能溯源到用户口述。\n说法卡每轮都用，没有适用情形栏。做法卡写明什么情况下用、什么情况下不用，由 AI 判断，两项都要具体。凡涉及说话方式，两类卡都先问清想换语气还是想让 AI 当裁判。用第二人称写，底线不换皮，只把裁判性诉求转成语气要求，判断权留给用户。\n草稿只是临时材料，用户明确确认保存才会写入；肯定表述不等于保存。在用预设下一轮生效由确认窗提示。组合与启停请到预设库。试问在本卡会话中发起，结果供用户查看。";

const BEGIN: &str = "【卡草稿开始】";
const END: &str = "【卡草稿结束】";

fn label(slot: CardSlotType) -> &'static str {
    match slot {
        CardSlotType::Posture => "说法卡",
        CardSlotType::Requirement => "做法卡",
    }
}

fn template(slot: CardSlotType) -> String {
    let conditions = if slot == CardSlotType::Requirement {
        "什么情况下用：…\n什么情况下不用：…\n"
    } else {
        ""
    };
    format!(
        "{BEGIN}\n类型：{}\n卡名：…\n{conditions}正文：…\n{END}",
        label(slot)
    )
}

/// Visible first user turn. Persist this returned text in the card conversation once.
pub fn making_card_opening(
    slot_type: CardSlotType,
    current: Option<CardContent>,
    requirement: String,
) -> Result<String, String> {
    let name = label(slot_type);
    let rule = match slot_type {
        CardSlotType::Posture => "每轮都用，没有适用情形栏。",
        CardSlotType::Requirement => "两项适用情形都要具体，由 AI 判断是否使用。",
    };
    let material = match current {
        None => format!("新卡·类别：{name}·还没有原文"),
        Some(c) if c.slot_type == slot_type => {
            let conditions = if slot_type == CardSlotType::Requirement {
                format!(
                    "什么情况下用：{}\n什么情况下不用：{}\n",
                    c.use_when.as_deref().unwrap_or_default(),
                    c.avoid_when.as_deref().unwrap_or_default()
                )
            } else {
                String::new()
            };
            format!(
                "类型：{name}\n卡名：{}\n{conditions}正文：{}",
                c.name, c.body
            )
        }
        Some(_) => return Err("卡片类别与会话不一致".into()),
    };
    Ok(format!("【卡片现状】\n{material}\n类别规则：{rule}\n用户需求：{requirement}\n以上材料供本卡起草时参考。"))
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CardSendMode {
    Chat,
    Draft,
}

fn message(mode: CardSendMode, slot: CardSlotType, text: &str) -> String {
    match mode {
        CardSendMode::Chat=>format!("本轮普通发送，只聊天，不出草稿块。当前类别：{}。\n\n{text}",label(slot)),
        CardSendMode::Draft=>format!("本轮明确请求根据对话起草，只输出当前卡一个完整标记块。请使用以下格式：\n{}\n\n用户补充：{text}",template(slot)),
    }
}

fn match_header<'a>(line: &'a str, labels: &[&str]) -> Option<&'a str> {
    let trimmed = line
        .trim_start()
        .trim_start_matches(['*', '-', '•', ' '])
        .trim_start();
    for label in labels {
        if let Some(rest) = trimmed.strip_prefix(label) {
            let rest = rest.trim_start_matches('*').trim_start();
            if let Some(val) = rest.strip_prefix('：').or_else(|| rest.strip_prefix(':')) {
                return Some(val.trim_start_matches('*').trim_start());
            }
        }
    }
    None
}

fn candidate(reply: &str, slot: CardSlotType) -> Option<CardContent> {
    if reply.matches(BEGIN).count() != 1 || reply.matches(END).count() != 1 {
        return None;
    }
    let (_, tail) = reply.split_once(BEGIN)?;
    let (block, _) = tail.split_once(END)?;
    let normalized = block.replace("\r\n", "\n");
    let mut slot_value: Option<String> = None;
    let mut name: Option<String> = None;
    let mut use_when: Option<String> = None;
    let mut avoid_when: Option<String> = None;
    let mut body: Option<String> = None;
    let mut active_field: Option<&str> = None;

    for line in normalized.lines() {
        if active_field != Some("body") {
            if let Some(val) = match_header(line, &["类型"]) {
                slot_value = Some(val.trim().to_owned());
                active_field = Some("type");
                continue;
            } else if let Some(val) = match_header(line, &["卡名"]) {
                name = Some(val.to_owned());
                active_field = Some("name");
                continue;
            } else if let Some(val) = match_header(line, &["什么情况下用", "何时用"]) {
                use_when = Some(val.to_owned());
                active_field = Some("use_when");
                continue;
            } else if let Some(val) = match_header(line, &["什么情况下不用", "何时不用"])
            {
                avoid_when = Some(val.to_owned());
                active_field = Some("avoid_when");
                continue;
            } else if let Some(val) = match_header(line, &["正文"]) {
                body = Some(val.to_owned());
                active_field = Some("body");
                continue;
            }
        }
        let append = |target: &mut Option<String>, text: &str| {
            if let Some(existing) = target {
                if existing.is_empty() {
                    *existing = text.to_owned();
                } else {
                    existing.push('\n');
                    existing.push_str(text);
                }
            }
        };
        match active_field {
            Some("name") if !line.trim().is_empty() => append(&mut name, line.trim()),
            Some("use_when") => append(&mut use_when, line),
            Some("avoid_when") => append(&mut avoid_when, line),
            Some("body") => append(&mut body, line),
            _ => {}
        }
    }

    if slot_value.as_deref()? != label(slot) {
        return None;
    }
    let clean = |opt: Option<String>| {
        opt.map(|s| s.trim_matches('\n').to_owned())
            .filter(|s| !s.trim().is_empty())
    };
    let name = clean(name)?;
    let (use_when, avoid_when) = if slot == CardSlotType::Requirement {
        (Some(clean(use_when)?), Some(clean(avoid_when)?))
    } else {
        if use_when.is_some() || avoid_when.is_some() {
            return None;
        }
        (None, None)
    };
    let body = clean(body)?;
    if body.chars().count() > 2000
        || use_when
            .iter()
            .chain(avoid_when.iter())
            .map(|s| s.chars().count())
            .sum::<usize>()
            > 400
    {
        return None;
    }
    Some(CardContent {
        slot_type: slot,
        name,
        body,
        use_when,
        avoid_when,
    })
}

#[derive(Serialize)]
pub struct CardGenerationResult {
    pub text: String,
    pub candidate: Option<CardContent>,
    pub sent_confirmed: bool,
}

fn finish(mode: CardSendMode, slot: CardSlotType, outcome: MessageOutcome) -> CardGenerationResult {
    let candidate = if mode == CardSendMode::Draft {
        candidate(&outcome.text, slot)
    } else {
        None
    };
    CardGenerationResult {
        text: outcome.text,
        candidate,
        sent_confirmed: outcome.sent_confirmed,
    }
}

fn historical_seed(turns: Vec<MakingTurn>) -> Vec<DriverReplayTurn> {
    turns
        .into_iter()
        .filter(|t| {
            matches!(t.kind.as_deref(), None | Some("chat"))
                && !t.text.trim().is_empty()
                && (t.role == "user"
                    || (t.role == "assistant"
                        && matches!(t.status.as_str(), "success" | "cancelled")))
        })
        .map(|t| DriverReplayTurn {
            role: t.role,
            text: t.text,
        })
        .collect()
}

struct LiveCard {
    slot: CardSlotType,
    busy: Option<String>,
}
static LIVE: LazyLock<Mutex<HashMap<String, LiveCard>>> = LazyLock::new(Default::default);

#[tauri::command]
pub async fn making_card_session_start(
    app: tauri::AppHandle,
    owner: Owner,
    conversation_id: String,
    requirement: Option<String>,
) -> Result<serde_json::Value, String> {
    let archive =
        making_card_conversation_load(app.clone(), owner.clone(), conversation_id.clone()).await?;
    let turns = historical_seed(archive.turns);
    let fresh = turns.is_empty();
    let current = if fresh {
        match owner {
            Owner::Pending => None,
            Owner::Card { card_id } => Some(
                crate::chain_library::engine::engine_library_read(app.clone())
                    .await?
                    .cards
                    .into_iter()
                    .find(|c| c.id == card_id)
                    .ok_or("卡已删除")?
                    .content(),
            ),
        }
    } else {
        None
    };
    let slot = archive.summary.slot_type;
    let opening = opening_for_history(&turns, slot, current, requirement)?;
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "应用数据目录不可用")?;
    let cfg = load_saved_config(&dir).await.map_err(|e| e.message)?;
    ensure_driver_started(&cfg, &dir, app.path().resource_dir().ok().as_deref())
        .await
        .map_err(|e| e.message)?;
    tauri::async_runtime::spawn_blocking(move || {
        let manager = crate::dsh_driver::global_driver_manager();
        let token = format!("card-{}", next_id());
        let driver = format!("making-{token}-0");
        manager
            .start_session_with_kind(
                &driver,
                &making_session_system_prompt(),
                SessionKind::Making,
            )
            .map_err(|e| e.message)?;
        if !fresh {
            if let Err(e) = manager
                .replay_history(&driver, turns)
                .and_then(|_| manager.replay_done(&driver))
            {
                let _ = manager.end_session(&driver);
                return Err(e.message);
            }
        }
        // Return the visible opening exchange for archival. A failed introduction leaves
        // the session available for a normal chat and must not masquerade as a reply.
        let (opening_reply, opening_error) = send_opening(manager, &driver, slot, opening.as_deref());
        lock_recover(&LIVE).insert(token.clone(), LiveCard { slot, busy: None });
        Ok(serde_json::json!({"session_id":token,"opening":opening,"opening_reply":opening_reply,"opening_error":opening_error}))
    })
    .await
    .map_err(|_| "启动卡片会话失败".to_string())?
}

fn opening_for_history(
    history: &[DriverReplayTurn],
    slot: CardSlotType,
    current: Option<CardContent>,
    requirement: Option<String>,
) -> Result<Option<String>, String> {
    if !history.is_empty() {
        return Ok(None);
    }
    let need = requirement
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "待用户在会话中说明".into());
    making_card_opening(slot, current, need).map(Some)
}

pub(super) fn send_opening(
    manager: &DshDriverManager,
    driver: &str,
    slot: CardSlotType,
    note: Option<&str>,
) -> (Option<String>, Option<String>) {
    let Some(note) = note else {
        return (None, None);
    };
    match manager.send_message_with_cards_and_wait(
        driver,
        &format!("opening-{}", next_id()),
        &message(CardSendMode::Chat, slot, note),
        None,
        None,
        REQUEST_TIMEOUT,
    ) {
        Ok(reply) => (Some(reply.text), None),
        Err(error) => (None, Some(error.message)),
    }
}

#[tauri::command]
pub async fn making_card_message_send(
    app: tauri::AppHandle,
    session_id: String,
    request_id: String,
    text: String,
    mode: CardSendMode,
) -> Result<serde_json::Value, String> {
    if request_id.is_empty() || (mode == CardSendMode::Chat && text.trim().is_empty()) {
        return Err("消息或请求编号为空".into());
    }
    let slot = {
        let mut sessions = lock_recover(&LIVE);
        let session = sessions.get_mut(&session_id).ok_or("请重新打开卡片会话")?;
        if session.busy.is_some() {
            return Err("当前会话正在生成".into());
        }
        session.busy = Some(request_id.clone());
        session.slot
    };
    let ack = serde_json::json!({"request_id":request_id});
    tauri::async_runtime::spawn_blocking(move || {
        let manager = crate::dsh_driver::global_driver_manager();
        let driver = format!("making-{session_id}-0");
        let result = manager.send_message_with_cards_and_wait(
            &driver,
            &request_id,
            &message(mode, slot, &text),
            None,
            None,
            REQUEST_TIMEOUT,
        );
        let mut sessions = lock_recover(&LIVE);
        let Some(session) = sessions.get_mut(&session_id) else {
            return;
        };
        if session.busy.as_deref() != Some(&request_id) {
            return;
        }
        session.busy = None;
        let event = match result {
            Ok(out) => {
                let r = finish(mode, slot, out);
                serde_json::json!({"session_id":session_id,"request_id":request_id,"type":"done","text":r.text,"candidate":r.candidate,"sent_confirmed":r.sent_confirmed})
            }
            Err(e) => {
                serde_json::json!({"session_id":session_id,"request_id":request_id,"type":"failed","error":e.message})
            }
        };
        let _ = app.emit("making-card-message-event", event);
    });
    Ok(ack)
}

#[tauri::command]
pub async fn making_card_message_cancel(
    session_id: String,
    request_id: String,
) -> Result<(), String> {
    if lock_recover(&LIVE)
        .get(&session_id)
        .is_none_or(|s| s.busy.as_ref() != Some(&request_id))
    {
        return Err("请求已结束或不属于当前会话".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        crate::dsh_driver::global_driver_manager()
            .cancel_message(&format!("making-{session_id}-0"), &request_id)
            .map_err(|e| e.message)
    })
    .await
    .map_err(|_| "取消任务失败".to_string())?
}
#[tauri::command]
pub async fn making_card_session_end(session_id: String) -> Result<(), String> {
    if lock_recover(&LIVE).remove(&session_id).is_none() {
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(move || {
        crate::dsh_driver::global_driver_manager()
            .end_session(&format!("making-{session_id}-0"))
            .map_err(|e| e.message)
    })
    .await
    .map_err(|_| "结束会话失败".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draft_wire_shapes_match_visible_fields() {
        let posture = "【卡草稿开始】\n类型：说法卡\n卡名：…\n正文：…\n【卡草稿结束】";
        let requirement = "【卡草稿开始】\n类型：做法卡\n卡名：…\n什么情况下用：…\n什么情况下不用：…\n正文：…\n【卡草稿结束】";
        for (slot, block) in [
            (CardSlotType::Posture, posture),
            (CardSlotType::Requirement, requirement),
        ] {
            assert_eq!(template(slot), block);
            assert!(message(CardSendMode::Draft, slot, "").contains(block));
            let card = candidate(block, slot).unwrap();
            let note = making_card_opening(slot, Some(card), "检查线索".into()).unwrap();
            assert!(note.contains("用户需求：检查线索"));
            assert_eq!(
                note.contains("什么情况下用：…\n什么情况下不用：…\n正文：…"),
                slot == CardSlotType::Requirement
            );
        }
        assert!(candidate(
            &requirement.replace("什么情况下不用：…\n", ""),
            CardSlotType::Requirement
        )
        .is_none());
    }
    #[test]
    fn mode_and_fixed_type_gate_even_an_unsolicited_valid_block() {
        for slot in [CardSlotType::Requirement, CardSlotType::Posture] {
            let reply = template(slot).replace("正文：…", "正文：原文\n第二行");
            let out = || MessageOutcome {
                text: reply.clone(),
                sent_confirmed: true,
            };
            assert!(finish(CardSendMode::Chat, slot, out()).candidate.is_none());
            let c = finish(CardSendMode::Draft, slot, out()).candidate.unwrap();
            assert_eq!(c.body, "原文\n第二行");
            assert_eq!(c.avoid_when.is_some(), slot == CardSlotType::Requirement);
            let other = if slot == CardSlotType::Requirement {
                CardSlotType::Posture
            } else {
                CardSlotType::Requirement
            };
            assert!(candidate(&reply, other).is_none());
            assert!(candidate(&reply.repeat(2), slot).is_none());
            let opening = making_card_opening(slot, Some(c), "合成需求".into()).unwrap();
            assert!(opening.contains("原文\n第二行"));
            assert!(opening.contains("合成需求"));
            assert!(making_card_opening(slot, None, String::new())
                .unwrap()
                .contains("还没有原文"));
        }
    }
    #[test]
    fn trial_only_archive_opens_first_chat_with_current_card_and_requirement() {
        let history = historical_seed(
            ["user", "assistant"]
                .map(|role| MakingTurn {
                    kind: Some("trial".into()),
                    role: role.into(),
                    text: "试问专属文本".into(),
                    status: "success".into(),
                })
                .into(),
        );
        let slot = CardSlotType::Requirement;
        let card = candidate(
            &template(slot).replace("正文：…", "正文：旧桥边的线索"),
            slot,
        )
        .unwrap();
        let opening = opening_for_history(&history, slot, Some(card), Some("核对线索".into()))
            .unwrap()
            .unwrap();
        assert!(history.is_empty());
        for part in [
            "类型：做法卡",
            "类别规则：两项适用情形都要具体",
            "正文：旧桥边的线索",
            "用户需求：核对线索",
        ] {
            assert!(opening.contains(part));
        }
        assert!(!opening.contains("试问专属文本"));
    }
    #[test]
    fn replay_omits_both_trial_roles_before_driver_or_compression() {
        let turn = |kind: Option<&str>, role: &str| MakingTurn {
            kind: kind.map(str::to_owned),
            role: role.into(),
            text: "内容".into(),
            status: "success".into(),
        };
        let result = historical_seed(vec![
            turn(None, "user"),
            turn(Some("trial"), "user"),
            turn(Some("trial"), "assistant"),
            turn(Some("chat"), "assistant"),
        ]);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].role, "user");
        assert_eq!(result[1].role, "assistant");
    }
    #[test]
    fn candidate_accepts_multiline_conditions_blank_lines_and_ascii_colons() {
        let reply = "好的，我按你的意思整理了草稿：\n\n【卡草稿开始】\n\n**类型**: 做法卡\n**卡名**：台词潜台词观察\n\n**何时用**：\n1. 讨论人物对话、争执场面时；\n2. 人物言行不一或突然岔开话题时。\n\n**什么情况下不用**:\n只核对设定事实、场次时间线时。\n\n**正文**：\n第一段：观察嘴上说的与实际行动的错位。\n\n第二段：列出二至三种可能的潜台词方向。\n\n【卡草稿结束】";
        let card =
            candidate(reply, CardSlotType::Requirement).expect("multiline draft should parse");
        assert_eq!(card.name, "台词潜台词观察");
        assert_eq!(
            card.use_when.as_deref(),
            Some("1. 讨论人物对话、争执场面时；\n2. 人物言行不一或突然岔开话题时。")
        );
        assert_eq!(
            card.avoid_when.as_deref(),
            Some("只核对设定事实、场次时间线时。")
        );
        assert_eq!(
            card.body,
            "第一段：观察嘴上说的与实际行动的错位。\n\n第二段：列出二至三种可能的潜台词方向。"
        );
        // Posture card rejects condition fields even with multiline parser
        assert!(candidate(reply, CardSlotType::Posture).is_none());
    }
}
