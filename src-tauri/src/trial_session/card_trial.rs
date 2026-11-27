//! One temporary, tool-free driver session per card trial.
use super::*;
use crate::chain_library::{
    card_store::{CardContent, CardSlotType},
    engine::storage::ipc::Owner,
    RequirementCard,
};
use crate::project::{extract_plain_text, read_material, MaterialSnapshot, ReadMaterialRequest};
use serde::Deserialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    LazyLock,
};

#[derive(Deserialize)]
pub(crate) struct TrialFocus {
    project_path: String,
    document_id: String,
    document_version: Option<String>,
    snapshot: Option<String>,
}

fn focus_text(locks: &ProjectLocks, focus: TrialFocus) -> Result<String, String> {
    let root = Path::new(&focus.project_path);
    let _guard = locks.acquire(root).map_err(|_| "无法锁定当前项目")?;
    let work_id = root
        .canonicalize()
        .map_err(|_| "当前项目不可用")?
        .to_string_lossy()
        .to_string();
    let snapshot = focus.snapshot.map(|content| MaterialSnapshot {
        work_id: work_id.clone(),
        document_id: focus.document_id.clone(),
        version: focus.document_version.clone().unwrap_or_default(),
        content,
    });
    let material = read_material(
        root,
        &ReadMaterialRequest {
            work_id,
            document_id: focus.document_id,
            expected_version: focus.document_version,
            snapshot,
            range: None,
        },
    )
    .map_err(|_| "当前关注文档无法读取，请检查可见性和版本")?;
    let value = serde_json::from_str(&material.content).map_err(|_| "关注文档格式无效")?;
    Ok(extract_plain_text(&value))
}

fn slots(card: CardContent) -> (Option<String>, Option<String>) {
    let posture = card.slot_type == CardSlotType::Posture;
    let mut trigger_desc = card.use_when.clone().unwrap_or_default();
    if let Some(avoid) = card.avoid_when.as_deref().filter(|s| !s.is_empty()) {
        trigger_desc.push_str("\n什么情况下不用：");
        trigger_desc.push_str(avoid);
    }
    let c = RequirementCard {
        id: String::new(),
        title: card.name,
        body: card.body,
        slot_type: if posture { "posture" } else { "requirement" }.into(),
        trigger_desc,
        use_when: card.use_when,
        avoid_when: card.avoid_when,
    };
    if posture {
        (
            None,
            Some(crate::llm_config::generate::assemble_posture(&[c])),
        )
    } else {
        (
            Some(crate::llm_config::generate::assemble_chain_cards(&[c])),
            None,
        )
    }
}

#[derive(Clone)]
struct Active {
    driver: String,
    request: String,
    cancel: Arc<AtomicBool>,
}
static ACTIVE: LazyLock<Mutex<HashMap<String, Active>>> = LazyLock::new(Default::default);
fn active() -> std::sync::MutexGuard<'static, HashMap<String, Active>> {
    ACTIVE.lock().unwrap_or_else(|p| p.into_inner())
}
pub(super) fn route(driver: &str) -> Option<(String, String)> {
    if !driver.starts_with("trial-card-") {
        return None;
    }
    active()
        .iter()
        .find(|(_, a)| a.driver == driver)
        .map(|(id, a)| (id.clone(), a.request.clone()))
}

#[tauri::command]
pub(crate) async fn trial_card_start(
    app: tauri::AppHandle,
    owner: Owner,
    conversation_id: String,
    request_id: String,
    question: String,
    draft: Option<CardContent>,
    focus: Option<TrialFocus>,
) -> Result<serde_json::Value, String> {
    if !is_safe_id_component(&request_id) || question.trim().is_empty() {
        return Err("请先确认试问问题".into());
    }
    let focus = focus.ok_or("请先选择关注文档")?;
    let store = app.state::<ChainLibraryStore>().inner().clone();
    let locks = app.state::<ProjectLocks>().inner().clone();
    let store_read = store.clone();
    let id = conversation_id.clone();
    let who = owner.clone();
    let (card, text) = tauri::async_runtime::spawn_blocking(move || -> Result<_, String> {
        let session = store_read
            .load_card_session(&who, &id)
            .map_err(|e| e.to_string())?;
        let card = match draft.or_else(|| session.candidate.map(|c| c.draft)) {
            Some(c) => c,
            None => {
                let id = session.summary.card_id.ok_or("请先起草这张卡")?;
                store_read
                    .engine_library_read()
                    .map_err(|e| e.to_string())?
                    .cards
                    .into_iter()
                    .find(|c| c.id == id)
                    .ok_or("卡已删除")?
                    .content()
            }
        };
        if card.slot_type != session.summary.slot_type {
            return Err("草稿与会话类别不符".into());
        }
        Ok((card, focus_text(&locks, focus)?))
    })
    .await
    .map_err(|_| "试问材料读取任务失败")??;
    let user_text = compose_trial_user_text(&question, Some(&text)).map_err(|e| e.message)?;
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "应用目录不可用")?;
    let cfg = load_saved_config(&dir).await.map_err(|e| e.message)?;
    ensure_driver_started(&cfg, &dir, app.path().resource_dir().ok().as_deref())
        .await
        .map_err(|e| e.message)?;
    let run = Active {
        driver: format!("trial-card-{}", next_id()),
        request: request_id.clone(),
        cancel: Default::default(),
    };
    {
        let mut map = active();
        if map.contains_key(&conversation_id) {
            return Err("该会话已有试问进行中".into());
        }
        map.insert(conversation_id.clone(), run.clone());
    }
    let ack = serde_json::json!({"request_id":request_id});
    tauri::async_runtime::spawn_blocking(move || {
        let mgr = crate::dsh_driver::global_driver_manager();
        let (cards, posture) = slots(card);
        let generate = || -> Result<MessageOutcome, String> {
            mgr.start_session_with_kind(&run.driver, &session_system_prompt(), SessionKind::Trial)
                .map_err(|e| e.message)?;
            if run.cancel.load(Ordering::Acquire) {
                return Err("已取消试问".into());
            }
            mgr.send_message_with_cards_and_wait(
                &run.driver,
                &request_id,
                &user_text,
                cards.as_deref(),
                posture.as_deref(),
                REQUEST_TIMEOUT,
            )
            .map_err(|e| e.message)
        };
        let result = generate();
        let _ = mgr.end_session(&run.driver);
        let cancelled = active()
            .remove(&conversation_id)
            .is_some_and(|a| a.cancel.load(Ordering::Acquire));
        let result = if cancelled {
            Err("已取消试问".into())
        } else {
            result.and_then(|out| {
                if store
                    .append_card_trial(&owner, &conversation_id, &request_id, &question, &out.text)
                    .map_err(|e| e.to_string())?
                {
                    Ok(out)
                } else {
                    Err("所属卡已删除".into())
                }
            })
        };
        let event = match result {
            Ok(out) => {
                serde_json::json!({"type":"done","conversation_id":conversation_id,"request_id":request_id,"text":out.text,"sent_confirmed":out.sent_confirmed})
            }
            Err(error) => {
                serde_json::json!({"type":if cancelled{"cancelled"}else{"failed"},"conversation_id":conversation_id,"request_id":request_id,"error":error})
            }
        };
        let _ = app.emit("trial-card-message-event", event);
    });
    Ok(ack)
}

#[tauri::command]
pub(crate) async fn trial_card_cancel(
    conversation_id: String,
    request_id: String,
) -> Result<(), String> {
    let run = {
        let map = active();
        let a = map
            .get(&conversation_id)
            .filter(|a| a.request == request_id)
            .ok_or("试问已结束或请求身份不符")?;
        a.cancel.store(true, Ordering::Release);
        a.clone()
    };
    tauri::async_runtime::spawn_blocking(move || {
        crate::dsh_driver::global_driver_manager()
            .cancel_message(&run.driver, &request_id)
            .map_err(|e| e.message)
    })
    .await
    .map_err(|_| "试问取消任务失败")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::story_tool_channel::tests::{notebook_with_text, setup_work_with_doc};

    #[test]
    fn completed_trial_archives_only_question_and_answer_in_the_card_session() {
        let temp = tempfile::tempdir().unwrap();
        let store = ChainLibraryStore::new(Some(temp.path().into()));
        let creation = store
            .begin_creation(CardSlotType::Requirement, "合成会话".into())
            .unwrap();
        let card = store
            .confirm_creation(
                &creation.id,
                &CardContent {
                    name: "合成卡".into(),
                    body: "CURRENT".into(),
                    slot_type: CardSlotType::Requirement,
                    use_when: Some("use".into()),
                    avoid_when: Some("avoid".into()),
                },
            )
            .unwrap();
        let mut draft = card.content();
        draft.body = "DRAFT_ONLY".into();
        let (cards, posture) = slots(draft);
        assert!(posture.is_none());
        let cards = cards.unwrap();
        assert!(
            cards.contains("DRAFT_ONLY") && cards.contains("avoid") && !cards.contains("CURRENT")
        );
        let owner = Owner::Card {
            card_id: card.id.clone(),
        };
        let question = "合成问题";
        let material = "FOCUS_SNAPSHOT_ONLY";
        assert!(compose_trial_user_text(question, Some(material))
            .unwrap()
            .contains(material));
        assert!(store
            .append_card_trial(&owner, &creation.id, "r1", question, "合成答案")
            .unwrap());
        let turns = store.load_card_session(&owner, &creation.id).unwrap().turns;
        assert_eq!(turns.len(), 2);
        assert!(turns.iter().all(|t| t.kind.as_deref() == Some("trial")));
        let module = making_module_dir_in(temp.path());
        let dir =
            crate::chain_library::card_store::resolve_card_dir(&module.join("cards"), &card.id)
                .unwrap();
        let archive = std::fs::read_to_string(
            dir.join("conversations")
                .join(format!("{}.json", creation.id)),
        )
        .unwrap();
        assert!(archive.contains(question) && archive.contains("合成答案"));
        for token in [
            material,
            "DRAFT_ONLY",
            "provenance",
            "document_id",
            "project_path",
        ] {
            assert!(!archive.contains(token));
        }
        assert!(!module.join("trials").exists());
    }

    #[test]
    fn trial_focus_reads_only_the_authorized_document_and_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let (root, doc) =
            setup_work_with_doc(&temp, "SyntheticProject", &notebook_with_text("SavedFocus"));
        let other = crate::project::create_document(&root, None).unwrap();
        crate::project::save_document(&root, &other, &notebook_with_text("UnrelatedDocument"))
            .unwrap();
        let make = || TrialFocus {
            project_path: root.to_str().unwrap().into(),
            document_id: doc.clone(),
            document_version: None,
            snapshot: None,
        };
        let locks = ProjectLocks::default();
        assert_eq!(focus_text(&locks, make()).unwrap(), "SavedFocus");
        let snap = TrialFocus {
            document_version: Some(crate::project::compute_version(&notebook_with_text(
                "UnsavedFocus",
            ))),
            snapshot: Some(notebook_with_text("UnsavedFocus")),
            ..make()
        };
        assert_eq!(focus_text(&locks, snap).unwrap(), "UnsavedFocus");
        assert!(focus_text(
            &locks,
            TrialFocus {
                document_version: Some("stale".into()),
                ..make()
            }
        )
        .is_err());
        crate::project::set_document_ai_visibility(&root, &doc, false).unwrap();
        assert!(focus_text(&locks, make()).is_err());
    }
}
