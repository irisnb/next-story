//! 阶段三卡会话存储与确认操作。Session 是 IPC 视图，不暴露暂存确认意图。
use super::*;
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Owner {
    Pending,
    Card { card_id: String },
}

#[derive(Serialize)]
pub struct Summary {
    pub id: String,
    pub card_id: Option<String>,
    pub slot_type: CardSlotType,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
#[derive(Serialize)]
pub struct Session {
    #[serde(flatten)]
    pub summary: Summary,
    pub turns: Vec<MakingTurn>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate: Option<Candidate>,
}
#[derive(Serialize, Default)]
pub struct SessionList {
    pub records: Vec<Summary>,
    pub warnings: Vec<String>,
}
#[derive(Serialize)]
pub struct TrialRecordView {
    conversation_id: String,
    turn_index: usize,
    question: String,
    answer: String,
}
#[derive(Serialize, Default)]
pub struct TrialRecordList {
    records: Vec<TrialRecordView>,
    warnings: Vec<String>,
}
#[derive(Serialize)]
pub struct SaveState {
    state: &'static str,
}
#[derive(Deserialize)]
pub struct Impact {
    pub preset_ids: Vec<String>,
    pub active_preset_id: Option<String>,
}
impl Impact {
    pub(crate) fn check(&self, dir: &Path, id: &str) -> Result<()> {
        let mut actual: Vec<_> = read_all_presets(dir)?
            .into_iter()
            .filter(|p| p.card_ids.iter().any(|c| c == id))
            .map(|p| p.id)
            .collect();
        let mut expected = self.preset_ids.clone();
        actual.sort();
        expected.sort();
        if actual != expected || read_active_preset_id(dir)? != self.active_preset_id {
            return Err(error("受影响的预设或在用状态已变化，请保留候选并重新确认"));
        }
        Ok(())
    }
}
impl Owner {
    fn root(&self, dir: &Path) -> Result<PathBuf> {
        match self {
            Self::Pending => Ok(dir.join(PENDING)),
            Self::Card { card_id } => {
                guard_card(dir, card_id)?;
                Ok(
                    card_store::resolve_card_dir(&dir.join(CARDS_DIR_NAME), card_id)
                        .map_err(map_card_error)?
                        .join("conversations"),
                )
            }
        }
    }
    fn get(&self, path: &Path, id: &str) -> Result<CreationConversation> {
        let conversation = match self {
            Self::Pending => read(path)?,
            Self::Card { card_id } => {
                let b: BoundConversation = read(path)?;
                if b.card_id != *card_id {
                    return Err(error("卡会话归属不符"));
                }
                b.conversation
            }
        };
        if conversation.id != id {
            return Err(error("会话编号与文件名不符"));
        }
        Ok(conversation)
    }
    fn view(&self, p: CreationConversation) -> Session {
        Session {
            summary: Summary {
                id: p.id,
                card_id: match self {
                    Self::Pending => None,
                    Self::Card { card_id } => Some(card_id.clone()),
                },
                slot_type: p.slot_type,
                title: p.title,
                created_at: p.created_at,
                updated_at: p.updated_at,
            },
            turns: p.turns,
            candidate: p.candidate,
        }
    }
    fn write(&self, root: &Path, p: CreationConversation) -> Result<()> {
        let name = filename(&p.id)?;
        match self {
            Self::Pending => write(root, &name, &p),
            Self::Card { card_id } => write(
                root,
                &name,
                &BoundConversation {
                    card_id: card_id.clone(),
                    conversation: p,
                },
            ),
        }
    }
}
impl ChainLibraryStore {
    /// Narrow terminal write. `false` means a deleted owner discarded a late reply.
    pub fn append_card_trial(
        &self,
        owner: &Owner,
        conversation_id: &str,
        request_id: &str,
        question: &str,
        answer: &str,
    ) -> Result<bool> {
        self.with_library(|dir| {
            if let Owner::Card { card_id } = owner {
                if index::<DeletedCard>(dir, DELETED_CARDS)?
                    .iter()
                    .any(|d| &d.id == card_id)
                {
                    return Ok(false);
                }
            }
            if request_id.trim().is_empty()
                || question.trim().is_empty()
                || answer.trim().is_empty()
            {
                return Err(error("试问请求编号、问题与回答均须完整"));
            }
            let mut target = owner.clone();
            let name = filename(conversation_id)?;
            // A pending session may have completed its first save during generation.
            if matches!(owner, Owner::Pending) && !exists(&dir.join(PENDING).join(&name), false)? {
                for c in
                    card_store::list_cards(&dir.join(CARDS_DIR_NAME)).map_err(map_card_error)?
                {
                    let bound = Owner::Card { card_id: c.id };
                    if exists(&bound.root(dir)?.join(&name), false)? {
                        target = bound;
                        break;
                    }
                }
            }
            let root = target.root(dir)?;
            let mut p = target.get(&root.join(&name), conversation_id)?;
            if p.confirmed.is_some() {
                return Err(error("首存进行中，请先完成会话归属"));
            }
            if let Some(i) = p.trial_requests.iter().position(|r| r == request_id) {
                let mut trials = p
                    .turns
                    .iter()
                    .filter(|t| t.kind.as_deref() == Some("trial"))
                    .rev();
                let offset = (p.trial_requests.len() - 1 - i) * 2;
                if trials.nth(offset).is_some_and(|t| t.text == answer)
                    && trials.next().is_some_and(|t| t.text == question)
                {
                    return Ok(true);
                }
                return Err(error("同一试问请求已有不同的问答"));
            }
            p.trial_requests.push(request_id.into());
            for (role, text) in [("user", question), ("assistant", answer)] {
                p.turns.push(MakingTurn {
                    kind: Some("trial".into()),
                    role: role.into(),
                    status: "success".into(),
                    text: text.into(),
                });
            }
            p.updated_at = Utc::now();
            target.write(&root, p)?;
            Ok(true)
        })
    }
    pub fn load_card_session(&self, owner: &Owner, id: &str) -> Result<Session> {
        self.with_library(|dir| {
            let path = owner.root(dir)?.join(filename(id)?);
            let mut session = owner.get(&path, id)?;
            // 卡原文和会话独立原子落盘。确认已写入、会话尚未清理即退出时，
            // 重开按实际原文失效；其他不一致的候选仍保留其起草基线供重新确认。
            if let (Owner::Card { card_id }, Some(c)) = (owner, &session.candidate) {
                let current = card_store::load_current(&dir.join(CARDS_DIR_NAME), card_id)
                    .map_err(map_card_error)?;
                if current.content() == c.draft {
                    session.candidate = None;
                    owner.write(&owner.root(dir)?, session.clone())?;
                }
            }
            Ok(owner.view(session))
        })
    }
    pub fn create_card_session(&self, card_id: String, title: String) -> Result<Session> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            let owner = Owner::Card {
                card_id: card_id.clone(),
            };
            let root = owner.root(dir)?;
            let card = card_store::load_current(&dir.join(CARDS_DIR_NAME), &card_id)
                .map_err(map_card_error)?;
            let now = Utc::now();
            let p = CreationConversation {
                id: crate::chain_library::new_id("making"),
                slot_type: card.slot_type,
                title,
                turns: vec![],
                trial_requests: vec![],
                candidate: None,
                created_at: now,
                updated_at: now,
                confirmed: None,
            };
            owner.write(&root, p.clone())?;
            Ok(owner.view(p))
        })
    }
    pub fn list_card_sessions(&self, owner: &Owner) -> Result<SessionList> {
        self.with_library(|dir| {
            let mut result = SessionList::default();
            result.warnings =
                visit_sessions(dir, owner, |p| result.records.push(owner.view(p).summary))?;
            result
                .records
                .sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
            result.warnings.sort();
            Ok(result)
        })
    }
    pub fn list_card_trials(&self, card_id: String) -> Result<TrialRecordList> {
        self.with_library(|dir| {
            let mut result = TrialRecordList::default();
            result.warnings = visit_sessions(dir, &Owner::Card { card_id }, |p| {
                for (turn_index, pair) in p.turns.windows(2).enumerate() {
                    let (q, a) = (&pair[0], &pair[1]);
                    if q.kind.as_deref() == Some("trial")
                        && a.kind.as_deref() == Some("trial")
                        && q.role == "user"
                        && a.role == "assistant"
                    {
                        result.records.push(TrialRecordView {
                            conversation_id: p.id.clone(),
                            turn_index,
                            question: q.text.clone(),
                            answer: a.text.clone(),
                        });
                    }
                }
            })?;
            result.records.sort_by(|a, b| {
                a.conversation_id
                    .cmp(&b.conversation_id)
                    .then(a.turn_index.cmp(&b.turn_index))
            });
            Ok(result)
        })
    }
    pub fn save_card_session(
        &self,
        owner: &Owner,
        id: &str,
        title: String,
        turns: Vec<MakingTurn>,
        candidate: Option<Candidate>,
    ) -> Result<SaveState> {
        self.with_library(|dir| {
            if let Owner::Card { card_id } = owner {
                if index::<DeletedCard>(dir, DELETED_CARDS)?
                    .iter()
                    .any(|c| &c.id == card_id)
                {
                    return Ok(SaveState {
                        state: "discarded_deleted",
                    });
                }
            }
            let root = owner.root(dir)?;
            let mut p = owner.get(&root.join(filename(id)?), id)?;
            if p.confirmed.is_some() {
                return Err(error("首存已确认，请重新读取会话"));
            }
            for turn in &turns {
                if !matches!(turn.role.as_str(), "user" | "assistant")
                    || !matches!(
                        turn.status.as_str(),
                        "pending" | "success" | "failed" | "cancelled"
                    )
                {
                    return Err(error("会话轮次角色或状态无效"));
                }
            }
            p.title = title;
            if let Some(c) = &candidate {
                let valid_owner = match (owner, &c.baseline) {
                    (Owner::Pending, None) => true,
                    (Owner::Card { card_id }, Some(b)) => {
                        &b.id == card_id && b.slot_type == p.slot_type
                    }
                    _ => false,
                };
                if !valid_owner || c.draft.slot_type != p.slot_type {
                    return Err(error("候选的起草基线或类别与会话不符"));
                }
            }
            p.candidate = candidate;
            p.merge_chat_turns(turns);
            p.updated_at = Utc::now();
            owner.write(&root, p)?;
            Ok(SaveState { state: "saved" })
        })
    }
    pub fn delete_card_session(&self, owner: &Owner, id: &str) -> Result<()> {
        self.with_library(|dir| {
            let path = owner.root(dir)?.join(filename(id)?);
            owner.get(&path, id)?;
            fs::remove_file(path).map_err(io)
        })
    }
    pub fn copy_card(&self, id: &str, baseline: &CardCurrent) -> Result<CardCurrent> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            guard_card(dir, id)?;
            let root = dir.join(CARDS_DIR_NAME);
            let current = card_store::load_current(&root, id).map_err(map_card_error)?;
            if &current != baseline {
                return Err(error("来源卡已变化，请重新确认"));
            }
            let next = reserved_id(dir)?;
            let now = Utc::now();
            let copy = CardCurrent::from_content(&next, &current.content(), now, now);
            let folder = root.join(card_store::card_folder_name(&root, &next, &copy.name));
            write(&folder, "current.json", &copy)?;
            Ok(copy)
        })
    }
}

// Each wrapper resolves the managed store; blocking filesystem operations stay off the UI thread.
fn visit_sessions(
    dir: &Path,
    owner: &Owner,
    mut visit: impl FnMut(CreationConversation),
) -> Result<Vec<String>> {
    let root = owner.root(dir)?;
    let mut warnings = vec![];
    if exists(&root, true)? {
        for entry in fs::read_dir(root).map_err(io)? {
            let path = entry.map_err(io)?.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let item = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or_else(|| error("会话文件名无效"))
                .and_then(|id| owner.get(&path, id));
            match item {
                Ok(p) => visit(p),
                Err(e) => warnings.push(format!("{}：{e}", path.display())),
            }
        }
    }
    warnings.sort();
    Ok(warnings)
}

#[tauri::command]
pub async fn trial_card_list(
    app: tauri::AppHandle,
    card_id: String,
) -> std::result::Result<TrialRecordList, String> {
    run(app, move |s| s.list_card_trials(card_id)).await
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_reopen_with_original_baseline_and_confirm_without_entering_turns() {
        let base = tempfile::tempdir().unwrap();
        let reopen = || ChainLibraryStore::new(Some(base.path().into()));
        let store = reopen();
        let p = store
            .begin_creation(CardSlotType::Posture, "会话".into())
            .unwrap();
        let draft = CardContent {
            slot_type: CardSlotType::Posture,
            name: "卡".into(),
            body: "候选独有文本".into(),
            use_when: None,
            avoid_when: None,
        };
        let save = |owner: &Owner, candidate: Candidate| {
            store
                .save_card_session(owner, &p.id, "会话".into(), vec![], Some(candidate))
                .unwrap()
        };
        let pending = Candidate {
            draft: draft.clone(),
            baseline: None,
        };
        save(&Owner::Pending, pending.clone());
        let session = reopen().load_card_session(&Owner::Pending, &p.id).unwrap();
        assert_eq!(session.candidate, Some(pending));
        assert!(session.turns.is_empty());
        let card = store.confirm_creation(&p.id, &draft).unwrap();
        assert_eq!(store.confirm_creation(&p.id, &draft).unwrap(), card);
        let owner = Owner::Card {
            card_id: card.id.clone(),
        };
        assert!(reopen()
            .load_card_session(&owner, &p.id)
            .unwrap()
            .candidate
            .is_none());
        let next = CardContent {
            body: "新的写法".into(),
            ..draft
        };
        let candidate = Candidate {
            draft: next.clone(),
            baseline: Some(card.clone()),
        };
        save(&owner, candidate.clone());
        let serialized =
            serde_json::to_value(reopen().load_card_session(&owner, &p.id).unwrap()).unwrap();
        assert_eq!(
            serialized["candidate"],
            serde_json::to_value(candidate).unwrap()
        );
        assert_eq!(serialized["turns"], serde_json::json!([]));
        store.save_card_draft(&card.id, &card, &next).unwrap();
        assert!(reopen()
            .load_card_session(&owner, &p.id)
            .unwrap()
            .candidate
            .is_none());
    }

    #[test]
    fn serde_accepts_legacy_and_tagged_turns_with_card_owner() {
        let owner: Owner = serde_json::from_str(r#"{"kind":"card","card_id":"card-1"}"#).unwrap();
        assert!(matches!(owner, Owner::Card { card_id } if card_id == "card-1"));
        assert!(serde_json::from_str::<Owner>(r#"{"kind":"card","cardId":"card-1"}"#).is_err());
        let turns: Vec<MakingTurn> = serde_json::from_str(
            r#"[
            {"role":"user","text":"旧轮","status":"success"},
            {"role":"assistant","text":"试问","status":"success","kind":"trial"}
        ]"#,
        )
        .unwrap();
        assert_eq!(turns[0].kind, None);
        assert_eq!(turns[1].kind.as_deref(), Some("trial"));
    }

    #[test]
    fn card_sessions_reopen_independently_and_copy_has_no_archives() {
        let base = tempfile::tempdir().unwrap();
        let reopen = || ChainLibraryStore::new(Some(base.path().into()));
        let store = reopen();
        let creation = store
            .begin_creation(CardSlotType::Posture, "初始".into())
            .unwrap();
        let draft = CardContent {
            slot_type: CardSlotType::Posture,
            name: "卡".into(),
            body: "原文".into(),
            use_when: None,
            avoid_when: None,
        };
        let card = store.confirm_creation(&creation.id, &draft).unwrap();
        let owner = Owner::Card {
            card_id: card.id.clone(),
        };
        let another = store
            .create_card_session(card.id.clone(), "另开".into())
            .unwrap();
        let turns = vec![MakingTurn {
            kind: Some("chat".into()),
            role: "user".into(),
            status: "success".into(),
            text: "独立的历史".into(),
        }];
        store
            .save_card_session(
                &owner,
                &another.summary.id,
                "更新".into(),
                turns.clone(),
                None,
            )
            .unwrap();
        let reopened = reopen();
        assert_eq!(
            reopened.list_card_sessions(&owner).unwrap().records.len(),
            2
        );
        assert_eq!(
            reopened
                .load_card_session(&owner, &another.summary.id)
                .unwrap()
                .turns,
            turns
        );
        assert!(reopened
            .load_card_session(&owner, &creation.id)
            .unwrap()
            .turns
            .is_empty());
        let copy = reopened.copy_card(&card.id, &card).unwrap();
        let other = Owner::Card {
            card_id: copy.id.clone(),
        };
        assert_eq!(copy.content(), card.content());
        assert_ne!(copy.id, card.id);
        assert!(reopened
            .list_card_sessions(&other)
            .unwrap()
            .records
            .is_empty());
        assert!(reopened.engine_card_history(&copy.id).unwrap().is_empty());
        assert!(reopened.load_card_session(&other, &creation.id).is_err());
        let impact = Impact {
            preset_ids: vec!["过时".into()],
            active_preset_id: None,
        };
        assert!(reopened
            .save_card_with_impact(&card.id, &card, &draft, Some(&impact))
            .is_err());
        reopened.delete_card_session(&owner, &creation.id).unwrap();
        assert!(reopened
            .save_card_session(&owner, &creation.id, "迟到".into(), vec![], None)
            .is_err());
        assert_eq!(
            reopened.list_card_sessions(&owner).unwrap().records.len(),
            1
        );
    }
}

pub(super) async fn run<T: Send + 'static>(
    app: tauri::AppHandle,
    op: impl FnOnce(ChainLibraryStore) -> Result<T> + Send + 'static,
) -> std::result::Result<T, String> {
    let store = crate::chain_library::store_from_app(&app);
    tauri::async_runtime::spawn_blocking(move || op(store))
        .await
        .map_err(|e| format!("存储任务失败：{e}"))?
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn making_creation_begin(
    app: tauri::AppHandle,
    slot_type: CardSlotType,
    title: String,
) -> std::result::Result<Session, String> {
    run(app, move |s| {
        s.begin_creation(slot_type, title)
            .map(|p| Owner::Pending.view(p))
    })
    .await
}
#[tauri::command]
pub async fn making_card_conversation_create(
    app: tauri::AppHandle,
    card_id: String,
    title: String,
) -> std::result::Result<Session, String> {
    run(app, move |s| s.create_card_session(card_id, title)).await
}
#[tauri::command]
pub async fn making_card_conversation_list(
    app: tauri::AppHandle,
    owner: Owner,
) -> std::result::Result<SessionList, String> {
    run(app, move |s| s.list_card_sessions(&owner)).await
}
#[tauri::command]
pub async fn making_card_conversation_load(
    app: tauri::AppHandle,
    owner: Owner,
    conversation_id: String,
) -> std::result::Result<Session, String> {
    run(app, move |s| s.load_card_session(&owner, &conversation_id)).await
}
#[tauri::command]
pub async fn making_card_conversation_save(
    app: tauri::AppHandle,
    owner: Owner,
    conversation_id: String,
    title: String,
    turns: Vec<MakingTurn>,
    candidate: Option<Candidate>,
) -> std::result::Result<SaveState, String> {
    run(app, move |s| {
        s.save_card_session(&owner, &conversation_id, title, turns, candidate)
    })
    .await
}
#[tauri::command]
pub async fn making_card_conversation_delete(
    app: tauri::AppHandle,
    owner: Owner,
    conversation_id: String,
) -> std::result::Result<(), String> {
    run(app, move |s| {
        s.delete_card_session(&owner, &conversation_id)
    })
    .await
}
#[tauri::command]
pub async fn card_create(
    app: tauri::AppHandle,
    draft: CardContent,
) -> std::result::Result<CardCurrent, String> {
    run(app, move |s| s.create_card_direct(&draft)).await
}
#[tauri::command]
pub async fn card_confirm_creation(
    app: tauri::AppHandle,
    conversation_id: String,
    draft: CardContent,
) -> std::result::Result<CardCurrent, String> {
    run(app, move |s| s.confirm_creation(&conversation_id, &draft)).await
}
#[tauri::command]
pub async fn card_save(
    app: tauri::AppHandle,
    card_id: String,
    baseline: CardCurrent,
    impact: Impact,
    draft: CardContent,
) -> std::result::Result<CardCurrent, String> {
    run(app, move |s| {
        s.save_card_with_impact(&card_id, &baseline, &draft, Some(&impact))
    })
    .await
}
#[tauri::command]
pub async fn card_copy(
    app: tauri::AppHandle,
    card_id: String,
    baseline: CardCurrent,
) -> std::result::Result<CardCurrent, String> {
    run(app, move |s| s.copy_card(&card_id, &baseline)).await
}
#[tauri::command]
pub async fn card_delete(
    app: tauri::AppHandle,
    card_id: String,
    baseline: CardCurrent,
    impact: Impact,
) -> std::result::Result<(), String> {
    run(app, move |s| {
        if card_id != baseline.id {
            return Err(error("删除基线与目标卡不符"));
        }
        s.delete_card_confirmed(
            &baseline,
            &impact.preset_ids,
            impact.active_preset_id.as_deref(),
        )
    })
    .await
}
