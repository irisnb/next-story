//! 库锁内的删除记录、起草基线和创建会话首存协议。
use super::*;
pub mod ipc;
pub mod presets;
use crate::making_session::MakingTurn;
use card_store::CardContent;
use serde::de::DeserializeOwned;

const DELETED_CARDS: &str = "deleted-cards.json";
const DELETED_PRESETS: &str = "deleted-presets.json";
const PENDING: &str = "pending-creation";
type Result<T> = std::result::Result<T, ChainLibraryError>;
fn error(s: impl Into<String>) -> ChainLibraryError {
    ChainLibraryError::Engine(s.into())
}
fn io(e: std::io::Error) -> ChainLibraryError {
    error(e.to_string())
}
fn exists(p: &Path, dir: bool) -> Result<bool> {
    card_store::storage_path_exists(p, dir).map_err(io)
}
fn read<T: DeserializeOwned>(p: &Path) -> Result<T> {
    if !exists(p, false)? {
        return Err(error(format!("文件不存在：{}", p.display())));
    }
    serde_json::from_str(&read_engine_file_bounded(p)?)
        .map_err(|_| error(format!("文件损坏：{}", p.display())))
}
fn write<T: Serialize>(dir: &Path, name: &str, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| error(e.to_string()))?;
    if bytes.len() as u64 > MAX_ENGINE_FILE_BYTES {
        return Err(ChainLibraryError::TooLarge {
            actual_bytes: bytes.len() as u64,
        });
    }
    if !exists(dir, true)? {
        fs::create_dir_all(dir).map_err(io)?;
    }
    write_engine_file_atomic(dir, name, &bytes)
}
#[derive(Serialize, Deserialize)]
struct DeletedCard {
    id: String,
    deleted_at: DateTime<Utc>,
}
#[derive(Serialize, Deserialize)]
pub struct DeletedPreset {
    preset_id: String,
    name: String,
    deleted_at: DateTime<Utc>,
}
fn index<T: DeserializeOwned>(dir: &Path, name: &str) -> Result<Vec<T>> {
    let path = dir.join(name);
    if exists(&path, false)? {
        read(&path)
    } else {
        Ok(vec![])
    }
}
pub(super) fn guard_card(dir: &Path, id: &str) -> Result<()> {
    if index::<DeletedCard>(dir, DELETED_CARDS)?
        .iter()
        .any(|d| d.id == id)
    {
        return Err(error(format!("这张卡已删除：{id}")));
    }
    Ok(())
}
pub(super) fn guard_preset(dir: &Path, id: &str) -> Result<()> {
    if index::<DeletedPreset>(dir, DELETED_PRESETS)?
        .iter()
        .any(|d| d.preset_id == id)
    {
        return Err(error(format!("预设已删除：{id}")));
    }
    Ok(())
}
#[derive(Clone, Serialize, Deserialize)]
struct Intent {
    card_id: String,
    draft: CardContent,
    confirmed_at: DateTime<Utc>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub draft: CardContent,
    pub baseline: Option<CardCurrent>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct CreationConversation {
    pub id: String,
    pub slot_type: CardSlotType,
    pub title: String,
    pub turns: Vec<MakingTurn>,
    // 请求编号只用于本会话的重复终态去重。按追加顺序与试问问答对一一对应。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    trial_requests: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<Candidate>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    confirmed: Option<Intent>,
}
#[derive(Serialize, Deserialize)]
struct BoundConversation {
    card_id: String,
    #[serde(flatten)]
    conversation: CreationConversation,
}

impl CreationConversation {
    // Keep the archived trial turns at their original chat boundaries, even when
    // the sender's snapshot predates a completed trial. Only the append path owns them.
    fn merge_chat_turns(&mut self, incoming: Vec<MakingTurn>) {
        let mut chat = incoming
            .into_iter()
            .filter(|t| t.kind.as_deref() != Some("trial"));
        let mut merged = Vec::new();
        for old in self.turns.drain(..) {
            if old.kind.as_deref() == Some("trial") {
                merged.push(old);
            } else if let Some(next) = chat.next() {
                merged.push(next);
            }
        }
        merged.extend(chat);
        self.turns = merged;
    }
}
fn validate(d: &CardContent, slot: CardSlotType) -> Result<()> {
    if slot != d.slot_type
        || d.name.trim().is_empty()
        || d.body.trim().is_empty()
        || d.body.chars().count() > 2000
    {
        return Err(error(
            "卡类别必须保持一致，卡名和正文必填，正文最多 2000 字",
        ));
    }
    match (&d.slot_type, &d.use_when, &d.avoid_when) {
        (CardSlotType::Posture, None, None) => Ok(()),
        (CardSlotType::Requirement, Some(a), Some(b))
            if !a.trim().is_empty()
                && !b.trim().is_empty()
                && a.chars().count() + b.chars().count() <= 400 =>
        {
            Ok(())
        }
        _ => Err(error(
            "说法卡不含适用情形，做法卡两项适用情形必填且合计最多 400 字",
        )),
    }
}
fn filename(id: &str) -> Result<String> {
    if !is_safe_id_component(id) {
        return Err(error("无效的会话编号"));
    }
    Ok(format!("{id}.json"))
}
fn pending(dir: &Path, id: &str) -> Result<CreationConversation> {
    let p: CreationConversation = read(&dir.join(PENDING).join(filename(id)?))?;
    if p.id != id {
        return Err(error("暂存会话编号与文件名不符"));
    }
    Ok(p)
}
fn pending_list(dir: &Path) -> Result<Vec<CreationConversation>> {
    let root = dir.join(PENDING);
    let mut all = Vec::new();
    if exists(&root, true)? {
        for entry in fs::read_dir(root).map_err(io)? {
            let path = entry.map_err(io)?.path();
            if path.extension().is_some_and(|s| s == "json") {
                all.push(pending(
                    dir,
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .ok_or_else(|| error("暂存文件名无效"))?,
                )?);
            }
        }
    }
    Ok(all)
}
fn ensure_native(dir: &Path) -> Result<()> {
    ensure_engine_layout(dir)?;
    if !exists(&dir.join("chains.json"), false)? {
        fs::create_dir_all(dir).map_err(io)?;
        migration_v3::write_tombstone(dir, Utc::now()).map_err(map_migration_error)?;
    }
    Ok(())
}

// 已归属档案也是确认完成的凭据。重复确认复用它；迟到的暂存保存只更新仍存在的暂存档案。
fn finish(dir: &Path, p: &CreationConversation, intent: &Intent) -> Result<CardCurrent> {
    let id = &intent.card_id;
    guard_card(dir, id)?;
    if !card_store::is_valid_card_id(id) {
        return Err(error("确认意图的卡编号无效"));
    }
    validate(&intent.draft, p.slot_type)?;
    let root = dir.join(CARDS_DIR_NAME);
    let target = root.join(card_store::card_folder_name(&root, id, &intent.draft.name));
    let folder = match card_store::resolve_card_dir(&root, id) {
        Ok(folder) => folder,
        Err(card_store::CardStoreError::CardNotFound { .. }) => {
            // 意图落盘后才写 current，恢复时允许同一路径上的空壳。
            let current = CardCurrent::from_content(
                id,
                &intent.draft,
                intent.confirmed_at,
                intent.confirmed_at,
            );
            write(&target, "current.json", &current)?;
            target
        }
        Err(e) => return Err(map_card_error(e)),
    };
    let current: CardCurrent = read(&folder.join("current.json"))?;
    if current.created_at != intent.confirmed_at {
        return Err(error("目标卡编号已被其他卡占用，保留暂存会话"));
    }
    let name = filename(&p.id)?;
    let archive = folder.join("conversations");
    if exists(&archive, true)? && exists(&archive.join(&name), false)? {
        let bound: BoundConversation = read(&archive.join(&name))?;
        if bound.card_id != *id || bound.conversation.id != p.id {
            return Err(error("会话归属冲突，保留暂存会话"));
        }
    } else {
        let mut conversation = p.clone();
        conversation.confirmed = None;
        conversation.candidate = None;
        write(
            &archive,
            &name,
            &BoundConversation {
                card_id: id.clone(),
                conversation,
            },
        )?;
    }
    fs::remove_file(dir.join(PENDING).join(name)).map_err(io)?;
    Ok(current)
}

pub(super) fn recover(
    dir: &Path,
    cards: &mut Vec<CardCurrent>,
    presets: &mut Vec<PresetFile>,
) -> Result<Vec<String>> {
    let dead_cards = index::<DeletedCard>(dir, DELETED_CARDS)?;
    let dead_presets = index::<DeletedPreset>(dir, DELETED_PRESETS)?;
    let sessions = pending_list(dir)?;
    let mut warnings = Vec::new();
    let root = dir.join(CARDS_DIR_NAME);
    for dead in dead_cards.iter() {
        if cards.iter().any(|c| c.id == dead.id) {
            let folder = card_store::resolve_card_dir(&root, &dead.id).map_err(map_card_error)?;
            fs::remove_dir_all(folder).map_err(io)?;
            cards.retain(|c| c.id != dead.id);
            warnings.push(format!("已完成卡 {} 的删除", dead.id));
        }
    }
    for dead in dead_presets {
        if presets.iter().any(|p| p.id == dead.preset_id) {
            fs::remove_dir_all(dir.join(PRESETS_DIR_NAME).join(&dead.preset_id)).map_err(io)?;
            presets.retain(|p| p.id != dead.preset_id);
            warnings.push(format!("已完成预设「{}」的删除", dead.name));
        }
    }
    for p in sessions {
        if let Some(i) = &p.confirmed {
            if dead_cards.iter().any(|d| d.id == i.card_id) {
                warnings.push(format!("会话 {} 的目标卡已删除，暂存会话已保留", p.id));
                continue;
            }
            let current = finish(dir, &p, i)?;
            if !cards.iter().any(|c| c.id == current.id) {
                cards.push(current);
            }
            warnings.push(format!("已完成会话 {} 的首存", p.id));
        }
    }
    cards.sort_by_key(|c| {
        c.id.strip_prefix("card-")
            .and_then(|n| n.parse::<u64>().ok())
    });
    Ok(warnings)
}

impl ChainLibraryStore {
    pub fn load_pending_creation(&self, id: &str) -> Result<CreationConversation> {
        self.with_library(|dir| pending(dir, id))
    }
    /// 按稳定卡编号更新已归属会话。删除先取得同一把锁时，迟到保存直接返回丢弃状态。
    pub fn save_bound_turns(
        &self,
        card_id: &str,
        id: &str,
        turns: Vec<MakingTurn>,
    ) -> Result<bool> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            if index::<DeletedCard>(dir, DELETED_CARDS)?
                .iter()
                .any(|d| d.id == card_id)
            {
                return Ok(false);
            }
            let folder = card_store::resolve_card_dir(&dir.join(CARDS_DIR_NAME), card_id)
                .map_err(map_card_error)?;
            let archive = folder.join("conversations");
            let name = filename(id)?;
            let mut bound: BoundConversation = read(&archive.join(&name))?;
            if bound.card_id != card_id || bound.conversation.id != id {
                return Err(error("会话归属不符"));
            }
            bound.conversation.merge_chat_turns(turns);
            bound.conversation.updated_at = Utc::now();
            write(&archive, &name, &bound)?;
            Ok(true)
        })
    }
    pub fn begin_creation(
        &self,
        slot_type: CardSlotType,
        title: String,
    ) -> Result<CreationConversation> {
        self.with_library(|dir| {
            ensure_native(dir)?;
            let now = Utc::now();
            let p = CreationConversation {
                id: super::super::new_id("making"),
                slot_type,
                title,
                turns: vec![],
                trial_requests: vec![],
                candidate: None,
                created_at: now,
                updated_at: now,
                confirmed: None,
            };
            write(&dir.join(PENDING), &filename(&p.id)?, &p)?;
            Ok(p)
        })
    }
    pub fn save_pending_turns(&self, id: &str, turns: Vec<MakingTurn>) -> Result<()> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            let mut p = pending(dir, id)?;
            if p.confirmed.is_some() {
                return Err(error("首存已确认，请重新读取会话"));
            }
            p.merge_chat_turns(turns);
            p.updated_at = Utc::now();
            write(&dir.join(PENDING), &filename(id)?, &p)
        })
    }
    pub fn confirm_creation(&self, id: &str, draft: &CardContent) -> Result<CardCurrent> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            let name = filename(id)?;
            let root = dir.join(CARDS_DIR_NAME);
            if !exists(&dir.join(PENDING).join(&name), false)? {
                for card in card_store::list_cards(&root).map_err(map_card_error)? {
                    let folder =
                        card_store::resolve_card_dir(&root, &card.id).map_err(map_card_error)?;
                    let path = folder.join("conversations").join(&name);
                    if exists(&path, false)? {
                        guard_card(dir, &card.id)?;
                        let b: BoundConversation = read(&path)?;
                        if b.card_id == card.id && b.conversation.id == id {
                            return Ok(card);
                        }
                        return Err(error("会话归属不符"));
                    }
                }
                return Err(error("创建会话已不存在"));
            }
            let mut p = pending(dir, id)?;
            validate(draft, p.slot_type)?;
            if p.confirmed.is_none()
                && p.candidate
                    .as_ref()
                    .is_some_and(|c| &c.draft != draft || c.baseline.is_some())
            {
                return Err(error("暂存候选已变化，请重新确认"));
            }
            if let Some(i) = &p.confirmed {
                if &i.draft != draft {
                    return Err(error("该会话已有不同的确认意图，请重新查看"));
                }
            } else {
                let card_id = reserved_id(dir)?;
                p.confirmed = Some(Intent {
                    card_id,
                    draft: draft.clone(),
                    confirmed_at: Utc::now(),
                });
                write(&dir.join(PENDING), &name, &p)?;
            }
            finish(dir, &p, p.confirmed.as_ref().expect("确认已持久化"))
        })
    }

    pub fn create_card_direct(&self, draft: &CardContent) -> Result<CardCurrent> {
        self.with_library(|dir| {
            ensure_native(dir)?;
            validate(draft, draft.slot_type)?;
            let id = reserved_id(dir)?;
            let now = Utc::now();
            let root = dir.join(CARDS_DIR_NAME);
            let target = root.join(card_store::card_folder_name(&root, &id, &draft.name));
            let current = CardCurrent::from_content(&id, draft, now, now);
            write(&target, "current.json", &current)?;
            Ok(current)
        })
    }

    pub fn save_card_draft(
        &self,
        id: &str,
        baseline: &CardCurrent,
        draft: &CardContent,
    ) -> Result<CardCurrent> {
        self.save_card_with_impact(id, baseline, draft, None)
    }

    fn save_card_with_impact(
        &self,
        id: &str,
        baseline: &CardCurrent,
        draft: &CardContent,
        impact: Option<&ipc::Impact>,
    ) -> Result<CardCurrent> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            guard_card(dir, id)?;
            if let Some(impact) = impact {
                impact.check(dir, id)?;
            }
            let root = dir.join(CARDS_DIR_NAME);
            let current = card_store::load_current(&root, id).map_err(map_card_error)?;
            if baseline.id != id || baseline.content() != current.content() {
                return Err(error("起草基线已变化，请保留草稿并重新确认"));
            }
            validate(draft, current.slot_type)?;
            Ok(card_store::save_card(&root, Some(id), draft)
                .map_err(map_card_error)?
                .current)
        })
    }

    pub fn delete_card_confirmed(
        &self,
        baseline: &CardCurrent,
        affected: &[String],
        active: Option<&str>,
    ) -> Result<()> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            let id = &baseline.id;
            guard_card(dir, id)?;
            let root = dir.join(CARDS_DIR_NAME);
            let current = card_store::load_current(&root, id).map_err(map_card_error)?;
            let presets = read_all_presets(dir)?;
            let mut actual: Vec<_> = presets
                .iter()
                .filter(|p| p.card_ids.contains(id))
                .map(|p| p.id.clone())
                .collect();
            actual.sort();
            let mut expected = affected.to_vec();
            expected.sort();
            if actual != expected
                || &current != baseline
                || read_active_preset_id(dir)?.as_deref() != active
            {
                return Err(error("删除影响已变化，请重新确认"));
            }
            let mut deleted = index::<DeletedCard>(dir, DELETED_CARDS)?;
            deleted.push(DeletedCard {
                id: id.clone(),
                deleted_at: Utc::now(),
            });
            write(dir, DELETED_CARDS, &deleted)?;
            let folder = card_store::resolve_card_dir(&root, id).map_err(map_card_error)?;
            fs::remove_dir_all(folder).map_err(io)?;
            for mut p in presets.into_iter().filter(|p| p.card_ids.contains(id)) {
                p.card_ids.retain(|c| c != id);
                p.updated_at = Utc::now();
                write_preset_file(dir, &p)?;
            }
            Ok(())
        })
    }
    pub fn delete_preset_confirmed(&self, id: &str) -> Result<()> {
        self.with_library(|dir| {
            ensure_engine_layout(dir)?;
            guard_preset(dir, id)?;
            let preset = read_preset_file(dir, id)?.ok_or_else(|| error("预设不存在"))?;
            let active = read_active_preset_id(dir)?;
            let mut deleted = index::<DeletedPreset>(dir, DELETED_PRESETS)?;
            deleted.push(DeletedPreset {
                preset_id: id.to_owned(),
                name: preset.name,
                deleted_at: Utc::now(),
            });
            write(dir, DELETED_PRESETS, &deleted)?;
            fs::remove_dir_all(dir.join(PRESETS_DIR_NAME).join(id)).map_err(io)?;
            if active.as_deref() == Some(id) {
                fs::remove_file(dir.join(ACTIVE_FILE_NAME)).map_err(io)?;
            }
            Ok(())
        })
    }
}

fn reserved_id(dir: &Path) -> Result<String> {
    let deleted = index::<DeletedCard>(dir, DELETED_CARDS)?
        .into_iter()
        .map(|d| d.id);
    let pending = pending_list(dir)?
        .into_iter()
        .filter_map(|p| p.confirmed.map(|i| i.card_id));
    let mut floor = 0;
    for id in deleted.chain(pending) {
        floor = floor.max(
            id.strip_prefix("card-")
                .and_then(|n| n.parse::<u64>().ok())
                .ok_or_else(|| error("已占用的卡编号损坏"))?,
        );
    }
    card_store::reserve_card_id(&dir.join(CARDS_DIR_NAME), floor).map_err(map_card_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draft(name: &str) -> CardContent {
        CardContent {
            slot_type: CardSlotType::Posture,
            name: name.into(),
            body: "草稿".into(),
            use_when: None,
            avoid_when: None,
        }
    }
    fn fixture() -> (tempfile::TempDir, ChainLibraryStore, std::path::PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let store = ChainLibraryStore::new(Some(base.path().into()));
        let dir = super::super::super::making_module_dir_in(base.path());
        (base, store, dir)
    }
    #[test]
    fn stage4_preset_edits_preserve_order_and_guard_the_confirmed_list() {
        let (_base, store, dir) = fixture();
        let session = store
            .begin_creation(CardSlotType::Posture, "创建".into())
            .unwrap();
        let a = store.confirm_creation(&session.id, &draft("甲")).unwrap();
        let b = store.copy_card(&a.id, &a).unwrap();
        let initial = vec![a.id.clone(), b.id.clone()];
        let reversed = vec![b.id.clone(), a.id.clone()];
        let p = store
            .create_engine_preset("组合".into(), initial.clone())
            .unwrap();
        store.engine_preset_activate(&p.id).unwrap();
        store
            .set_engine_preset_cards(&p.id, &initial, reversed.clone())
            .unwrap();
        let snapshot: Vec<_> = store
            .snapshot_engine_cards()
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(snapshot, reversed);
        for ids in [vec![a.id.clone(), a.id.clone()], vec!["card-400".into()]] {
            assert!(store
                .set_engine_preset_cards(&p.id, &reversed, ids)
                .is_err());
        }
        assert!(store
            .set_engine_preset_cards(&p.id, &initial, vec![])
            .is_err());
        store
            .set_engine_preset_cards(&p.id, &reversed, vec![])
            .unwrap();
        assert!(store.snapshot_engine_cards().unwrap().is_empty());
        store.delete_preset_confirmed(&p.id).unwrap();
        assert!(store.set_engine_preset_cards(&p.id, &[], initial).is_err());
        assert_eq!(
            index::<DeletedPreset>(&dir, DELETED_PRESETS).unwrap()[0].name,
            "组合"
        );
        assert_eq!(store.engine_library_read().unwrap().cards.len(), 2);
        assert!(store
            .create_engine_preset("空名单".into(), vec![])
            .unwrap()
            .card_ids
            .is_empty());
    }

    #[test]
    fn stage4_trial_list_projects_only_current_cards_archived_pairs() {
        use ipc::Owner;
        use serde_json::json;
        let (_base, store, dir) = fixture();
        let p = store
            .begin_creation(CardSlotType::Posture, "初始".into())
            .unwrap();
        let c = store.confirm_creation(&p.id, &draft("原卡")).unwrap();
        let s = store
            .create_card_session(c.id.clone(), "第二场".into())
            .unwrap();
        let owner = Owner::Card {
            card_id: c.id.clone(),
        };
        store
            .save_card_session(
                &owner,
                &p.id,
                "标题".into(),
                vec![MakingTurn {
                    kind: None,
                    role: "user".into(),
                    text: "普通聊天".into(),
                    status: "success".into(),
                }],
                None,
            )
            .unwrap();
        store
            .append_card_trial(&owner, &p.id, "request1", "甲？", "甲。")
            .unwrap();
        store
            .append_card_trial(&owner, &s.summary.id, "request2", "乙？", "乙。")
            .unwrap();
        let other = store.copy_card(&c.id, &c).unwrap();
        let os = store
            .create_card_session(other.id.clone(), "别卡".into())
            .unwrap();
        store
            .append_card_trial(
                &Owner::Card { card_id: other.id },
                &os.summary.id,
                "request3",
                "旁卡？",
                "旁卡。",
            )
            .unwrap();
        let folder = card_store::resolve_card_dir(&dir.join(CARDS_DIR_NAME), &c.id).unwrap();
        fs::write(folder.join("conversations/broken.json"), "{").unwrap();
        let view = serde_json::to_value(store.list_card_trials(c.id).unwrap()).unwrap();
        let rows = view["records"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(
            &json!({"conversation_id":p.id,"turn_index":1,"question":"甲？","answer":"甲。"})
        ));
        assert!(rows.contains(&json!({"conversation_id":s.summary.id,"turn_index":0,"question":"乙？","answer":"乙。"})));
        assert_eq!(view["warnings"].as_array().unwrap().len(), 1);
        assert!(view["warnings"][0]
            .as_str()
            .unwrap()
            .contains("broken.json"));
    }

    #[test]
    fn stage4_trial_merge_survives_stale_save_first_confirmation_and_deletion() {
        use ipc::Owner;
        let (_base, store, _dir) = fixture();
        let p = store
            .begin_creation(CardSlotType::Posture, "暂存".into())
            .unwrap();
        let append = |owner: &Owner, id: &str, answer: &str| {
            store.append_card_trial(owner, &p.id, id, "问题", answer)
        };
        assert!(append(&Owner::Pending, "r1", "回答").unwrap());
        let card = store.confirm_creation(&p.id, &draft("原文")).unwrap();
        assert!(append(&Owner::Pending, "r1", "回答").unwrap());
        assert!(append(&Owner::Pending, "r1", "另一回答").is_err());
        let owner = Owner::Card {
            card_id: card.id.clone(),
        };
        assert!(append(&owner, "r2", "第二次回答").unwrap());
        store
            .save_card_session(&owner, &p.id, "重命名".into(), vec![], None)
            .unwrap();
        let session = store.load_card_session(&owner, &p.id).unwrap();
        assert_eq!(
            session
                .turns
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>(),
            ["问题", "回答", "问题", "第二次回答"]
        );
        assert!(session
            .turns
            .iter()
            .all(|t| t.kind.as_deref() == Some("trial")));
        store.delete_card_confirmed(&card, &[], None).unwrap();
        assert!(!append(&owner, "r3", "迟到").unwrap());
        assert!(store.engine_library_read().unwrap().cards.is_empty());
    }

    #[test]
    fn simultaneous_confirmations_share_one_id_and_stale_save_cannot_overwrite() {
        let (_base, store, _dir) = fixture();
        let session = store
            .begin_creation(CardSlotType::Posture, "创建".into())
            .unwrap();
        let pair = |operation: &(dyn Fn(usize) -> Result<CardCurrent> + Sync)| {
            let start = std::sync::Barrier::new(2);
            std::thread::scope(|scope| {
                let handles: Vec<_> = (0..2)
                    .map(|n| {
                        let start = &start;
                        scope.spawn(move || {
                            start.wait();
                            operation(n)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap())
                    .collect::<Vec<_>>()
            })
        };
        let cards = pair(&|_| store.confirm_creation(&session.id, &draft("初稿")));
        let first = cards[0].as_ref().unwrap();
        assert_eq!(cards[1].as_ref().unwrap(), first);
        let saves = pair(&|n| store.save_card_draft(&first.id, first, &draft(&format!("修改{n}"))));
        assert_eq!(saves.iter().filter(|r| r.is_ok()).count(), 1);
        assert!(saves
            .iter()
            .find_map(|r| r.as_ref().err())
            .unwrap()
            .to_string()
            .contains("基线"));
        assert_eq!(store.engine_card_history(&first.id).unwrap().len(), 1);
        assert_eq!(store.engine_library_read().unwrap().cards.len(), 1);
    }

    #[test]
    fn recover_each_confirmation_boundary_and_keep_unconfirmed_session() {
        for step in 0..3 {
            let (_base, store, dir) = fixture();
            let waiting = store
                .begin_creation(CardSlotType::Posture, "未确认".into())
                .unwrap();
            let mut p = store
                .begin_creation(CardSlotType::Posture, "已确认".into())
                .unwrap();
            let d = draft("同名");
            let i = Intent {
                card_id: "card-7".into(),
                draft: d.clone(),
                confirmed_at: Utc::now(),
            };
            p.confirmed = Some(i.clone());
            p.candidate = Some(Candidate {
                draft: d.clone(),
                baseline: None,
            });
            let name = filename(&p.id).unwrap();
            write(&dir.join(PENDING), &name, &p).unwrap();
            let root = dir.join(CARDS_DIR_NAME);
            let folder = root.join(card_store::card_folder_name(&root, &i.card_id, &d.name));
            if step >= 1 {
                write(
                    &folder,
                    "current.json",
                    &CardCurrent::from_content(&i.card_id, &d, i.confirmed_at, i.confirmed_at),
                )
                .unwrap();
            }
            if step == 2 {
                let mut c = p.clone();
                c.confirmed = None;
                c.candidate = None;
                c.title = "归属后的更新".into();
                write(
                    &folder.join("conversations"),
                    &name,
                    &BoundConversation {
                        card_id: i.card_id.clone(),
                        conversation: c,
                    },
                )
                .unwrap();
            }
            let view = store.engine_library_read().unwrap();
            assert_eq!(view.cards.len(), 1);
            assert_eq!(view.cards[0].id, "card-7");
            assert!(store.load_pending_creation(&waiting.id).is_ok());
            assert!(!dir.join(PENDING).join(&name).exists());
            let bound: BoundConversation = read(&folder.join("conversations").join(name)).unwrap();
            assert!(bound.conversation.candidate.is_none());
            if step == 2 {
                assert_eq!(bound.conversation.title, "归属后的更新");
            }
            assert!(!folder.join("history").exists());
            assert_eq!(store.confirm_creation(&p.id, &d).unwrap().id, "card-7");
            assert!(store.engine_library_read().unwrap().warnings.is_empty());
        }
    }
    #[test]
    fn deletion_guards_late_writes_and_reserves_id_after_counter_loss() {
        let (_base, store, dir) = fixture();
        let mut p = store
            .begin_creation(CardSlotType::Posture, "确认".into())
            .unwrap();
        let d = draft("旧名");
        let first = store.confirm_creation(&p.id, &d).unwrap();
        let renamed = store
            .save_card_draft(&first.id, &first, &draft("新名"))
            .unwrap();
        assert!(store.save_card_draft(&first.id, &first, &d).is_err());
        assert!(store.delete_card_confirmed(&first, &[], None).is_err());
        store.delete_card_confirmed(&renamed, &[], None).unwrap();
        assert!(!store.save_bound_turns(&first.id, &p.id, vec![]).unwrap());
        assert!(store
            .engine_card_restore(&first.id, 1, renamed.clone())
            .unwrap_err()
            .to_string()
            .contains("已删除"));
        assert!(store
            .save_card_draft(&first.id, &renamed, &d)
            .unwrap_err()
            .to_string()
            .contains("已删除"));
        assert!(store.save_pending_turns(&p.id, vec![]).is_err());
        p.confirmed = Some(Intent {
            card_id: first.id.clone(),
            draft: d.clone(),
            confirmed_at: first.created_at,
        });
        write(&dir.join(PENDING), &filename(&p.id).unwrap(), &p).unwrap();
        let view = store.engine_library_read().unwrap();
        assert!(view.cards.is_empty());
        assert!(view.warnings.iter().any(|s| s.contains("目标卡已删除")));
        assert!(store.load_pending_creation(&p.id).is_ok());
        fs::remove_file(dir.join("cards/.card-seq")).unwrap();
        let new = store
            .begin_creation(CardSlotType::Posture, "新会话".into())
            .unwrap();
        assert_eq!(store.confirm_creation(&new.id, &d).unwrap().id, "card-2");
    }
    #[test]
    fn direct_card_create_persists_card_without_pending_session() {
        let (_base, store, dir) = fixture();
        let created = store.create_card_direct(&draft("手写新卡")).unwrap();
        assert_eq!(created.name, "手写新卡");
        assert!(pending_list(&dir).unwrap().is_empty());
        let view = store.engine_library_read().unwrap();
        assert_eq!(view.cards.len(), 1);
        assert_eq!(view.cards[0].id, created.id);
    }

    #[test]
    fn preset_tombstone_precedes_cleanup_and_protects_legacy_archives() {
        let (_base, store, dir) = fixture();
        let p = store
            .begin_creation(CardSlotType::Posture, "创建".into())
            .unwrap();
        let card = store.confirm_creation(&p.id, &draft("卡")).unwrap();
        let now = Utc::now();
        write_preset_file(
            &dir,
            &PresetFile {
                id: "p".into(),
                name: "原名".into(),
                card_ids: vec![card.id.clone()],
                created_at: now,
                updated_at: now,
            },
        )
        .unwrap();
        write_active_file(&dir, "p").unwrap();
        fs::create_dir_all(dir.join("trials")).unwrap();
        fs::write(dir.join("trials/legacy.json"), b"legacy").unwrap();
        assert!(store.delete_card_confirmed(&card, &[], Some("p")).is_err());
        store.delete_preset_confirmed("p").unwrap();
        let deleted = index::<DeletedPreset>(&dir, DELETED_PRESETS).unwrap();
        assert_eq!(deleted[0].name, "原名");
        assert!(store
            .engine_preset_rename("p", "迟到")
            .unwrap_err()
            .to_string()
            .contains("已删除"));
        assert!(store.engine_preset_activate("p").is_err());
        let v = store.engine_library_read().unwrap();
        assert_eq!(v.cards.len(), 1);
        assert!(v.presets.is_empty() && v.active_preset_id.is_none());
        assert_eq!(fs::read(dir.join("trials/legacy.json")).unwrap(), b"legacy");
    }
}
