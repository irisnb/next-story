//! 提示词引擎生产读写（rework-prompt-engine-cards 阶段二：`engine_*` 命令族
//! 与写作侧一致快照）。
//!
//! 全部操作经 `ChainLibraryStore` 的**同一把库锁**执行（design D4：卡片／预设／
//! 在用状态的读写互斥），并在锁内先做一次性迁移判定（D5 首访问迁移：v1/v2 →
//! 迁移；墓碑／缺失 → 幂等跳过；冲突／损坏 → 如实报错）。
//!
//! IPC 契约（前端 camelCase 入参经 Tauri 自动映射）：
//! - `engine_library_read()` → `{cards, presets, active_preset_id, warnings}`；
//! - `engine_legacy_index()` → `{records, warnings}`，原位只读，不触发迁移；
//! - `engine_preset_activate({presetId})`（启用时校验合计 12000 字上限；
//!   超限拒绝、在用预设不变）；
//! - `engine_preset_deactivate()`（幂等；下一轮起回到日常陪想）；
//! - `engine_preset_rename({presetId, name})`（只改名字，不动名单与在用状态）；
//! - `engine_card_history({cardId})` → `CardHistoryEntry[]`（按 seq 升序）；
//! - `engine_card_restore({cardId, seq, baseline})`（起草基线锁内先比对：
//!   基线失效停止并提示重新确认，不静默覆盖）。
//!
//! 写作侧（任务 2.9 车道消费）：`store.snapshot_engine_cards()` →
//! `Result<Vec<RequirementCard>, ChainLibraryError>`——锁内按序读在用预设的卡，
//! 做法卡两项适用情形随 `RequirementCard` 携带（`use_when`／`avoid_when`，
//! serde 缺省＝旧卡兼容）；`trigger_desc`＝`use_when` 原样透传（迁移存量卡＝
//! 旧触发描述整段，旧装配「何时用：{trigger_desc}」输出逐字一致）。
//!
//! 旧命令边界：迁移落墓碑 v3 后，旧 `chain_*` 命令按既有「未知更高版本明确
//! 拒读」失败关闭，MUST NOT 覆盖 v3（读改写以加载为先，加载失败即不落盘）。

use std::fs;
pub mod storage;
use std::io::{Read, Write};
use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::card_store::{self, CardCurrent, CardHistoryEntry, CardSlotType};
use super::migration_v3::{self, MigrationError};
use super::{
    is_safe_id_component, ChainLibraryError, ChainLibraryStore, RequirementCard, SLOT_TYPE_POSTURE,
    SLOT_TYPE_REQUIREMENT,
};

// ========== 布局常量（engine 持有；migration_v3 复用同源） ==========

/// 卡根目录名（`making-module/cards/`）。
pub(crate) const CARDS_DIR_NAME: &str = "cards";
/// 预设目录名（`making-module/presets/`）。
pub(crate) const PRESETS_DIR_NAME: &str = "presets";
/// 预设名单文件名（`presets/<preset_id>/preset.json`）。
pub(crate) const PRESET_FILE_NAME: &str = "preset.json";
/// 在用状态文件名（`making-module/active.json`；缺文件＝未启用）。
pub(crate) const ACTIVE_FILE_NAME: &str = "active.json";

/// 预设合计字数上限（chain-library 规格：做法卡两项适用情形＋正文、说法卡
/// 正文，卡名不计；**仅在启用时校验**，超限拒绝启用且在用预设不变）。
pub const MAX_PRESET_TOTAL_CHARS: usize = 12000;

/// 单个引擎数据文件（preset.json／active.json）的读取大小上限（1 MiB，对齐
/// chains.json／卡文件口径）：超出明确报错，不静默截断、不无界读入内存。
const MAX_ENGINE_FILE_BYTES: u64 = 1024 * 1024;

// ========== 数据形状（preset.json／active.json 由本模块统一持有） ==========

/// `presets/<preset_id>/preset.json`：名字＋有序卡名单（migration 落首批，
/// 引擎读写接管后续）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetFile {
    pub id: String,
    pub name: String,
    pub card_ids: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// `active.json`：在用状态（缺文件＝未启用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveFile {
    pub preset_id: String,
}

/// `engine_library_read` 的返回视图（卡片库＋预设库＋在用状态一次读齐）。
#[derive(Debug, Clone, Serialize)]
pub struct EnginePresetView {
    pub id: String,
    pub name: String,
    pub card_ids: Vec<String>,
}

/// 引擎库读取结果（cards＝卡片库全部当前原文，按编号升序；presets 按
/// created_at 升序；active_preset_id＝在用预设，未启用为 `None`）。
#[derive(Debug, Clone, Serialize)]
pub struct EngineLibraryView {
    /// 本次读取实际修复的项目，供页面顶部可关闭提示使用。
    pub warnings: Vec<String>,
    pub cards: Vec<CardCurrent>,
    pub presets: Vec<EnginePresetView>,
    pub active_preset_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LegacyKind {
    Conversation,
    Trial,
}

#[derive(Debug, Serialize)]
pub struct LegacyRecord {
    pub id: String,
    pub kind: LegacyKind,
    pub preset_id: Option<String>,
    pub title: String,
}

#[derive(Debug, Default, Serialize)]
pub struct LegacyIndex {
    pub records: Vec<LegacyRecord>,
    pub warnings: Vec<String>,
}

// 直接枚举档案。预设可能已删除，旧版本的试问引用也可能已随迁移退场。
fn scan_legacy_dir(dir: &Path, kind: LegacyKind, index: &mut LegacyIndex) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            index
                .warnings
                .push(format!("无法列出 {}：{e}", dir.display()));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                index
                    .warnings
                    .push(format!("读取 {} 目录项失败：{e}", dir.display()));
                continue;
            }
        };
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let result = (|| -> Result<LegacyRecord, String> {
            if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                return Err("不是常规档案文件".into());
            }
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("文件名无效")?;
            let (record_id, preset_id, title) = match kind {
                LegacyKind::Conversation => {
                    let record = crate::making_session::load_making_conversation(dir, id)
                        .map_err(|e| e.to_string())?;
                    (record.id, record.chain_id, record.title)
                }
                LegacyKind::Trial => {
                    let record = super::load_trial_record(dir, id).map_err(|e| e.to_string())?;
                    (record.id, Some(record.chain_id), record.question)
                }
            };
            if id != record_id {
                return Err("档案编号与文件名不符".into());
            }
            Ok(LegacyRecord {
                id: record_id,
                kind,
                preset_id,
                title,
            })
        })();
        match result {
            Ok(record) => index.records.push(record),
            Err(e) => index
                .warnings
                .push(format!("已跳过 {}：{e}", path.display())),
        }
    }
}

// ========== 错误桥接（底层中文化文案完整保留） ==========

fn map_card_error(error: card_store::CardStoreError) -> ChainLibraryError {
    match error {
        card_store::CardStoreError::CardNotFound { card_id } => {
            ChainLibraryError::CardNotFound { card_id }
        }
        card_store::CardStoreError::HistoryNotFound { card_id, seq } => {
            ChainLibraryError::CardHistoryNotFound { card_id, seq }
        }
        other => ChainLibraryError::Engine(other.to_string()),
    }
}

fn map_migration_error(error: MigrationError) -> ChainLibraryError {
    match error {
        MigrationError::UnsupportedFormat { format_version } => {
            ChainLibraryError::UnsupportedFormat(format_version)
        }
        MigrationError::LegacyCorrupt => ChainLibraryError::Corrupt,
        MigrationError::LegacyTooLarge { actual_bytes } => {
            ChainLibraryError::TooLarge { actual_bytes }
        }
        MigrationError::ModeConflict { detail } => {
            ChainLibraryError::EngineLayoutConflict { detail }
        }
        other => ChainLibraryError::Engine(other.to_string()),
    }
}

// ========== 锁内原语（经 with_library 调用） ==========

/// 锁内首访问迁移判定（D5）：v1/v2 主文件 → 执行迁移；墓碑／缺失 → 幂等跳过
/// （残留标记顺手清理）；冲突／损坏／超限／过新 → 如实报错。
fn ensure_engine_layout(module_dir: &Path) -> Result<(), ChainLibraryError> {
    migration_v3::migrate_legacy_library(module_dir).map_err(map_migration_error)?;
    Ok(())
}

fn engine_library_read_in(module_dir: &Path) -> Result<EngineLibraryView, ChainLibraryError> {
    let diagnostic = |detail: String| {
        ChainLibraryError::Engine(format!(
        "启动自检失败：{detail}。请先复制当前库留底，再核对 making-module/making-module-backup-*/chains.json（如有）后修复。"
    ))
    };
    ensure_engine_layout(module_dir).map_err(|e| match e {
        ChainLibraryError::Corrupt | ChainLibraryError::TooLarge { .. } => {
            diagnostic(format!("chains.json：{e}"))
        }
        other => other,
    })?;
    // 全部数据读完后才允许修复，避免把损坏或暂时读不到的实体误判为已删。
    let mut cards = card_store::check_cards(&module_dir.join(CARDS_DIR_NAME))
        .map_err(|e| diagnostic(e.to_string()))?;
    let mut presets = read_all_presets(module_dir).map_err(|e| diagnostic(e.to_string()))?;
    let mut active_preset_id =
        read_active_preset_id(module_dir).map_err(|e| diagnostic(format!("active.json：{e}")))?;
    let mut warnings = storage::recover(module_dir, &mut cards, &mut presets)
        .map_err(|e| diagnostic(e.to_string()))?;
    let card_ids: std::collections::HashSet<_> = cards.iter().map(|c| c.id.as_str()).collect();
    for preset in &mut presets {
        let original = preset.card_ids.len();
        preset.card_ids.retain(|id| card_ids.contains(id.as_str()));
        let removed = original - preset.card_ids.len();
        if removed > 0 {
            preset.updated_at = Utc::now();
            write_preset_file(module_dir, preset)?;
            warnings.push(format!(
                "已从预设「{}」移除 {removed} 项缺失的卡片引用。",
                preset.name
            ));
        }
    }
    if let Some(id) = &active_preset_id {
        if !presets.iter().any(|p| p.id == *id) {
            fs::remove_file(module_dir.join(ACTIVE_FILE_NAME))
                .map_err(|e| ChainLibraryError::Write(e.to_string()))?;
            warnings.push(format!("在用预设 {id} 已不存在，已恢复为未启用。"));
            active_preset_id = None;
        }
    }
    Ok(EngineLibraryView {
        warnings,
        cards,
        presets: presets
            .into_iter()
            .map(|preset| EnginePresetView {
                id: preset.id,
                name: preset.name,
                card_ids: preset.card_ids,
            })
            .collect(),
        active_preset_id,
    })
}

fn engine_preset_activate_in(module_dir: &Path, preset_id: &str) -> Result<(), ChainLibraryError> {
    ensure_engine_layout(module_dir)?;
    storage::guard_preset(module_dir, preset_id)?;
    let Some(preset) = read_preset_file(module_dir, preset_id)? else {
        return Err(ChainLibraryError::PresetNotFound {
            preset_id: preset_id.to_string(),
        });
    };
    // 合计上限仅在启用时校验（chain-library 规格）：做法卡两项适用情形＋正文、
    // 说法卡正文（use_when／avoid_when 为 None 自然计 0），卡名不计；超限拒绝
    // 且在用预设不变（此时尚未写入任何状态）。
    let cards_root = module_dir.join(CARDS_DIR_NAME);
    let mut total = 0usize;
    for card_id in &preset.card_ids {
        let current = card_store::load_current(&cards_root, card_id).map_err(map_card_error)?;
        total += current
            .use_when
            .as_ref()
            .map(|s| s.chars().count())
            .unwrap_or(0)
            + current
                .avoid_when
                .as_ref()
                .map(|s| s.chars().count())
                .unwrap_or(0)
            + current.body.chars().count();
    }
    if total > MAX_PRESET_TOTAL_CHARS {
        return Err(ChainLibraryError::PresetTotalTooLarge {
            total,
            limit: MAX_PRESET_TOTAL_CHARS,
        });
    }
    write_active_file(module_dir, preset_id)?;
    Ok(())
}

fn engine_preset_deactivate_in(module_dir: &Path) -> Result<(), ChainLibraryError> {
    ensure_engine_layout(module_dir)?;
    // 停用轻量且幂等：删掉 active.json（缺文件＝未启用）；名单、卡与档案全保留。
    let active = module_dir.join(ACTIVE_FILE_NAME);
    if active.is_file() {
        fs::remove_file(&active).map_err(|e| ChainLibraryError::Write(e.to_string()))?;
    }
    Ok(())
}

fn engine_preset_rename_in(
    module_dir: &Path,
    preset_id: &str,
    name: &str,
) -> Result<(), ChainLibraryError> {
    ensure_engine_layout(module_dir)?;
    storage::guard_preset(module_dir, preset_id)?;
    let mut preset = read_preset_file(module_dir, preset_id)?.ok_or_else(|| {
        ChainLibraryError::PresetNotFound {
            preset_id: preset_id.to_string(),
        }
    })?;
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(ChainLibraryError::InvalidChainName {
            reason: "预设名称不能为空".to_string(),
        });
    }
    // 只改名字与更新时间：不动卡名单、不动在用状态（改名不改身份）。
    preset.name = trimmed.to_string();
    preset.updated_at = Utc::now();
    write_preset_file(module_dir, &preset)
}

fn engine_card_history_in(
    module_dir: &Path,
    card_id: &str,
) -> Result<Vec<CardHistoryEntry>, ChainLibraryError> {
    ensure_engine_layout(module_dir)?;
    card_store::list_history(&module_dir.join(CARDS_DIR_NAME), card_id).map_err(map_card_error)
}

fn engine_card_restore_in(
    module_dir: &Path,
    card_id: &str,
    seq: u64,
    baseline: &CardCurrent,
) -> Result<CardCurrent, ChainLibraryError> {
    ensure_engine_layout(module_dir)?;
    storage::guard_card(module_dir, card_id)?;
    let cards_root = module_dir.join(CARDS_DIR_NAME);
    // 起草基线锁内先比对（tasks 2.4）：基线＝用户确认时所依据的当前原文；
    // 卡已被修改或基线对象不符 → 停止并提示重新确认（不静默覆盖、不静默合并）。
    let current = card_store::load_current(&cards_root, card_id).map_err(map_card_error)?;
    if baseline.id != card_id || current.content() != baseline.content() {
        return Err(ChainLibraryError::RestoreBaselineStale {
            card_id: card_id.to_string(),
        });
    }
    let outcome = card_store::restore_card(&cards_root, card_id, seq).map_err(map_card_error)?;
    Ok(outcome.current)
}

fn snapshot_engine_cards_in(module_dir: &Path) -> Result<Vec<RequirementCard>, ChainLibraryError> {
    ensure_engine_layout(module_dir)?;
    let Some(preset_id) = read_active_preset_id(module_dir)? else {
        return Ok(Vec::new());
    };
    let Some(preset) = read_preset_file(module_dir, &preset_id)? else {
        // 指针悬空防御性视为未启用（对齐 snapshot_active 语义：不让日常轮次失败；
        // 悬空清理属启动自检车道）。
        return Ok(Vec::new());
    };
    let cards_root = module_dir.join(CARDS_DIR_NAME);
    let mut cards = Vec::with_capacity(preset.card_ids.len());
    for card_id in &preset.card_ids {
        let current = card_store::load_current(&cards_root, card_id).map_err(map_card_error)?;
        cards.push(engine_card_to_legacy(current));
    }
    Ok(cards)
}

/// 引擎卡 → 旧 `RequirementCard` 包装（写作侧现有契约，向前兼容）：
/// `trigger_desc`＝`use_when` 原样透传（迁移存量卡＝旧触发描述整段，旧装配
/// 输出逐字一致；说法卡无触发＝空）；两项适用情形随新字段携带供新装配消费。
fn engine_card_to_legacy(current: CardCurrent) -> RequirementCard {
    let slot_type = match current.slot_type {
        CardSlotType::Posture => SLOT_TYPE_POSTURE.to_string(),
        CardSlotType::Requirement => SLOT_TYPE_REQUIREMENT.to_string(),
    };
    let trigger_desc = current.use_when.clone().unwrap_or_default();
    RequirementCard {
        id: current.id,
        title: current.name,
        trigger_desc,
        body: current.body,
        slot_type,
        use_when: current.use_when,
        avoid_when: current.avoid_when,
    }
}

// ========== preset.json／active.json 读写（有界读＋原子写） ==========

/// 读取指定预设的名单文件；缺失＝`Ok(None)`（调用方决定语义），损坏＝如实报错。
fn read_preset_file(
    module_dir: &Path,
    preset_id: &str,
) -> Result<Option<PresetFile>, ChainLibraryError> {
    if !is_safe_id_component(preset_id) {
        return Ok(None);
    }
    let path = module_dir
        .join(PRESETS_DIR_NAME)
        .join(preset_id)
        .join(PRESET_FILE_NAME);
    if !path.is_file() {
        return Ok(None);
    }
    let text = read_engine_file_bounded(&path)?;
    serde_json::from_str(&text).map(Some).map_err(|_| {
        ChainLibraryError::Engine(
            "预设数据文件损坏（preset.json 不是有效的预设数据），未做任何修改".to_string(),
        )
    })
}

/// 列出全部预设（按 created_at 升序、同时间按 id 稳定排序）。
fn read_all_presets(module_dir: &Path) -> Result<Vec<PresetFile>, ChainLibraryError> {
    let presets_dir = module_dir.join(PRESETS_DIR_NAME);
    let read_err = |e: std::io::Error| ChainLibraryError::Read(e.to_string());
    if !card_store::storage_path_exists(&presets_dir, true).map_err(read_err)? {
        return Ok(Vec::new());
    }
    let mut presets: Vec<PresetFile> = Vec::new();
    for entry in fs::read_dir(&presets_dir).map_err(|e| ChainLibraryError::Read(e.to_string()))? {
        let entry = entry.map_err(|e| ChainLibraryError::Read(e.to_string()))?;
        let ty = entry.file_type().map_err(read_err)?;
        if ty.is_file() {
            continue;
        }
        card_store::storage_path_exists(&entry.path(), true).map_err(read_err)?;
        let path = entry.path().join(PRESET_FILE_NAME);
        if !card_store::storage_path_exists(&path, false).map_err(read_err)? {
            return Err(ChainLibraryError::Read(format!(
                "预设文件缺失：{}",
                path.display()
            )));
        }
        let text = read_engine_file_bounded(&path)?;
        let preset: PresetFile = serde_json::from_str(&text).map_err(|_| {
            ChainLibraryError::Engine(
                "预设数据文件损坏（preset.json 不是有效的预设数据），未做任何修改".to_string(),
            )
        })?;
        if !is_safe_id_component(&preset.id) || entry.file_name().to_str() != Some(&preset.id) {
            return Err(ChainLibraryError::Read(format!(
                "预设编号与文件夹不符：{}",
                path.display()
            )));
        }
        presets.push(preset);
    }
    presets.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    Ok(presets)
}

/// 读取在用预设 id；缺文件＝未启用（`None`）；损坏＝如实报错。
fn read_active_preset_id(module_dir: &Path) -> Result<Option<String>, ChainLibraryError> {
    let path = module_dir.join(ACTIVE_FILE_NAME);
    if !card_store::storage_path_exists(&path, false)
        .map_err(|e| ChainLibraryError::Read(e.to_string()))?
    {
        return Ok(None);
    }
    let text = read_engine_file_bounded(&path)?;
    let active: ActiveFile = serde_json::from_str(&text).map_err(|_| {
        ChainLibraryError::Engine(
            "在用状态文件损坏（active.json 不是有效的在用状态），未做任何修改".to_string(),
        )
    })?;
    Ok(Some(active.preset_id))
}

fn write_preset_file(module_dir: &Path, preset: &PresetFile) -> Result<(), ChainLibraryError> {
    let dir = module_dir.join(PRESETS_DIR_NAME).join(&preset.id);
    fs::create_dir_all(&dir).map_err(|e| ChainLibraryError::Write(e.to_string()))?;
    let json = serde_json::to_string_pretty(preset)
        .map_err(|e| ChainLibraryError::Write(e.to_string()))?;
    write_engine_file_atomic(&dir, PRESET_FILE_NAME, json.as_bytes())
}

fn write_active_file(module_dir: &Path, preset_id: &str) -> Result<(), ChainLibraryError> {
    let json = serde_json::to_string_pretty(&ActiveFile {
        preset_id: preset_id.to_string(),
    })
    .map_err(|e| ChainLibraryError::Write(e.to_string()))?;
    write_engine_file_atomic(module_dir, ACTIVE_FILE_NAME, json.as_bytes())
}

/// 有界读取引擎数据文件（句柄 `take(max+1)` 限量，超限拒绝，消除 TOCTOU）。
fn read_engine_file_bounded(path: &Path) -> Result<String, ChainLibraryError> {
    let file = fs::File::open(path).map_err(|e| ChainLibraryError::Read(e.to_string()))?;
    let mut limited = file.take(MAX_ENGINE_FILE_BYTES + 1);
    let mut content = String::new();
    limited
        .read_to_string(&mut content)
        .map_err(|e| ChainLibraryError::Read(e.to_string()))?;
    if content.len() as u64 > MAX_ENGINE_FILE_BYTES {
        return Err(ChainLibraryError::TooLarge {
            actual_bytes: content.len() as u64,
        });
    }
    Ok(content)
}

/// 原子写引擎数据文件（临时文件＋persist，同 chains.json 落盘形态）。
fn write_engine_file_atomic(
    dir: &Path,
    file_name: &str,
    bytes: &[u8],
) -> Result<(), ChainLibraryError> {
    let write_err = |e: std::io::Error| ChainLibraryError::Write(e.to_string());
    let mut temp_file = tempfile::NamedTempFile::new_in(dir).map_err(write_err)?;
    temp_file.write_all(bytes).map_err(write_err)?;
    temp_file.flush().map_err(write_err)?;
    temp_file
        .persist(dir.join(file_name))
        .map(|_| ())
        .map_err(|e| ChainLibraryError::Write(e.error.to_string()))
}

// ========== store 方法（同一把库锁；命令层与写作侧的稳定入口） ==========

impl ChainLibraryStore {
    pub fn engine_legacy_index(&self) -> Result<LegacyIndex, ChainLibraryError> {
        self.with_library(|dir| {
            let mut index = LegacyIndex::default();
            scan_legacy_dir(
                &super::conversations_dir_in(dir),
                LegacyKind::Conversation,
                &mut index,
            );
            scan_legacy_dir(&super::trials_dir_in(dir), LegacyKind::Trial, &mut index);
            index.records.sort_by(|a, b| a.id.cmp(&b.id));
            index.warnings.sort();
            Ok(index)
        })
    }

    /// 引擎库读取（锁内：首访问迁移 → 卡片库／预设库／在用状态一次读齐）。
    pub fn engine_library_read(&self) -> Result<EngineLibraryView, ChainLibraryError> {
        self.with_library(engine_library_read_in)
    }

    /// 启用预设（锁内：合计 12000 校验 → 写 active.json；超限拒绝且在用不变）。
    pub fn engine_preset_activate(&self, preset_id: &str) -> Result<(), ChainLibraryError> {
        self.with_library(|dir| engine_preset_activate_in(dir, preset_id))
    }

    /// 停用当前预设（幂等；下一轮起回到日常陪想，一切档案保留）。
    pub fn engine_preset_deactivate(&self) -> Result<(), ChainLibraryError> {
        self.with_library(engine_preset_deactivate_in)
    }

    /// 重命名预设（只改名字，不动名单与在用状态）。
    pub fn engine_preset_rename(
        &self,
        preset_id: &str,
        name: &str,
    ) -> Result<(), ChainLibraryError> {
        self.with_library(|dir| engine_preset_rename_in(dir, preset_id, name))
    }

    /// 读取卡的历史版本列表（按 seq 升序）。
    pub fn engine_card_history(
        &self,
        card_id: &str,
    ) -> Result<Vec<CardHistoryEntry>, ChainLibraryError> {
        self.with_library(|dir| engine_card_history_in(dir, card_id))
    }

    /// 「回到这一版」（起草基线锁内先比对；失效停止并提示重新确认）。
    pub fn engine_card_restore(
        &self,
        card_id: &str,
        seq: u64,
        baseline: CardCurrent,
    ) -> Result<CardCurrent, ChainLibraryError> {
        self.with_library(|dir| engine_card_restore_in(dir, card_id, seq, &baseline))
    }

    /// 写作侧一致快照（任务 2.9 车道消费；错误类型＝`ChainLibraryError` 无需
    /// 桥接）：锁内按序读在用预设的卡；未启用／指针悬空＝空表（不让日常轮次
    /// 失败）；名单内卡片缺失＝如实报错（不静默丢卡注入）。
    pub fn snapshot_engine_cards(&self) -> Result<Vec<RequirementCard>, ChainLibraryError> {
        self.with_library(snapshot_engine_cards_in)
    }
}

// ========== Tauri 命令（任务 2.10 的 engine_* 命令族首批） ==========

#[tauri::command]
pub async fn engine_legacy_index(app: tauri::AppHandle) -> Result<LegacyIndex, String> {
    let store = super::store_from_app(&app);
    tauri::async_runtime::spawn_blocking(move || store.engine_legacy_index())
        .await
        .map_err(|e| format!("读取旧记录索引任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
}

/// 读取引擎库（卡片库＋预设库＋在用状态；首次访问时锁内迁移旧库）。
#[tauri::command]
pub async fn engine_library_read(app: tauri::AppHandle) -> Result<EngineLibraryView, String> {
    let store = super::store_from_app(&app);
    tauri::async_runtime::spawn_blocking(move || store.engine_library_read())
        .await
        .map_err(|e| format!("读取提示词引擎库任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
}

/// 启用预设（合计超 12000 字明确拒绝，在用预设保持不变）。
#[tauri::command]
pub async fn engine_preset_activate(
    app: tauri::AppHandle,
    preset_id: String,
) -> Result<(), String> {
    let store = super::store_from_app(&app);
    tauri::async_runtime::spawn_blocking(move || store.engine_preset_activate(&preset_id))
        .await
        .map_err(|e| format!("启用预设任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
}

/// 停用当前预设（幂等；下一轮起回到日常陪想）。
#[tauri::command]
pub async fn engine_preset_deactivate(app: tauri::AppHandle) -> Result<(), String> {
    let store = super::store_from_app(&app);
    tauri::async_runtime::spawn_blocking(move || store.engine_preset_deactivate())
        .await
        .map_err(|e| format!("停用预设任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
}

/// 重命名预设（只改名字，不动卡名单与在用状态）。
#[tauri::command]
pub async fn engine_preset_rename(
    app: tauri::AppHandle,
    preset_id: String,
    name: String,
) -> Result<(), String> {
    let store = super::store_from_app(&app);
    tauri::async_runtime::spawn_blocking(move || store.engine_preset_rename(&preset_id, &name))
        .await
        .map_err(|e| format!("重命名预设任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
}

/// 读取卡的历史版本列表（按序号升序）。
#[tauri::command]
pub async fn engine_card_history(
    app: tauri::AppHandle,
    card_id: String,
) -> Result<Vec<CardHistoryEntry>, String> {
    let store = super::store_from_app(&app);
    tauri::async_runtime::spawn_blocking(move || store.engine_card_history(&card_id))
        .await
        .map_err(|e| format!("读取卡片历史任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
}

/// 「回到这一版」：携带起草基线；基线失效（确认前卡已变）停止并提示重新确认。
#[tauri::command]
pub async fn engine_card_restore(
    app: tauri::AppHandle,
    card_id: String,
    seq: u64,
    baseline: CardCurrent,
    impact: storage::ipc::Impact,
) -> Result<CardCurrent, String> {
    let store = super::store_from_app(&app);
    tauri::async_runtime::spawn_blocking(move || {
        store.with_library(|dir| {
            ensure_engine_layout(dir)?;
            storage::guard_card(dir, &card_id)?;
            impact.check(dir, &card_id)?;
            engine_card_restore_in(dir, &card_id, seq, &baseline)
        })
    })
    .await
    .map_err(|e| format!("回到历史版本任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

// ========== 隔离集成测试（一律临时目录；不运行真实配置应用） ==========

#[cfg(test)]
mod tests {
    use super::card_store::{self, CardContent, CardHistoryAction};
    use super::migration_v3::TOMBSTONE_FORMAT_VERSION;
    use super::*;
    use crate::chain_library::{ActiveRef, Chain, ChainLibrary, ChainVersion, RequirementCard};
    use std::path::PathBuf;

    fn store_in(base: &tempfile::TempDir) -> ChainLibraryStore {
        ChainLibraryStore::new(Some(base.path().to_path_buf()))
    }

    fn module_dir_of(base: &tempfile::TempDir) -> PathBuf {
        super::super::making_module_dir_in(base.path())
    }

    fn legacy_card(id: &str, title: &str, trigger: &str, body: &str) -> RequirementCard {
        RequirementCard {
            id: id.to_string(),
            title: title.to_string(),
            trigger_desc: trigger.to_string(),
            body: body.to_string(),
            slot_type: SLOT_TYPE_REQUIREMENT.to_string(),
            use_when: None,
            avoid_when: None,
        }
    }

    fn legacy_posture(id: &str, title: &str, trigger: &str, body: &str) -> RequirementCard {
        RequirementCard {
            slot_type: SLOT_TYPE_POSTURE.to_string(),
            ..legacy_card(id, title, trigger, body)
        }
    }

    fn write_legacy(module_dir: &Path, library: &ChainLibrary) {
        fs::create_dir_all(module_dir).expect("建模块目录");
        let json = serde_json::to_string_pretty(library).expect("序列化旧库");
        fs::write(module_dir.join("chains.json"), json).expect("写旧主文件");
    }

    fn sample_library() -> ChainLibrary {
        // 预设 A（在用，启用版 v2）：做法卡「探索」＋说法卡「傲娇」；
        // 预设 B（从未启用）：做法卡「克制」（最新版内容）。
        let x_old = legacy_card("k1", "探索", "适用：探索时", "旧正文");
        let x_new = legacy_card("k2", "探索", "适用：探索时", "新正文");
        let posture = legacy_posture("k3", "傲娇", "仅供选择参考", "嘴硬心软。");
        let z = legacy_card("k4", "克制", "适用：克制时", "克制正文");
        let chain_a = Chain {
            id: "chain-a".to_string(),
            name: "情节探索".to_string(),
            created_at: chrono::Utc::now(),
            versions: vec![
                ChainVersion {
                    id: "v1".to_string(),
                    index: 1,
                    created_at: chrono::Utc::now(),
                    cards: vec![x_old],
                    change_note: String::new(),
                    trials: Vec::new(),
                },
                ChainVersion {
                    id: "v2".to_string(),
                    index: 2,
                    created_at: chrono::Utc::now(),
                    cards: vec![x_new, posture],
                    change_note: String::new(),
                    trials: Vec::new(),
                },
            ],
        };
        let chain_b = Chain {
            id: "chain-b".to_string(),
            name: "对话打磨".to_string(),
            created_at: chrono::Utc::now(),
            versions: vec![ChainVersion {
                id: "b1".to_string(),
                index: 1,
                created_at: chrono::Utc::now(),
                cards: vec![z],
                change_note: String::new(),
                trials: Vec::new(),
            }],
        };
        ChainLibrary {
            format_version: 2,
            chains: vec![chain_a, chain_b],
            active: Some(ActiveRef {
                chain_id: "chain-a".to_string(),
                version_id: "v2".to_string(),
            }),
        }
    }

    // ===== 锁内迁移＋库读取 =====

    #[test]
    fn startup_check_repairs_references_once_and_keeps_card_order() {
        let base = tempfile::tempdir().unwrap();
        let store = store_in(&base);
        let dir = module_dir_of(&base);
        write_legacy(&dir, &sample_library());
        store.engine_library_read().unwrap();
        let mut preset = read_preset_file(&dir, "chain-a").unwrap().unwrap();
        let original = preset.card_ids.clone();
        preset.card_ids.insert(1, "card-404".into());
        write_preset_file(&dir, &preset).unwrap();
        write_active_file(&dir, "missing").unwrap();
        let view = store.engine_library_read().unwrap();
        assert_eq!(view.warnings.len(), 2);
        assert!(view.active_preset_id.is_none());
        assert!(!dir.join(ACTIVE_FILE_NAME).exists());
        assert_eq!(
            read_preset_file(&dir, "chain-a").unwrap().unwrap().card_ids,
            original
        );
        assert!(store.engine_library_read().unwrap().warnings.is_empty());
    }

    #[test]
    fn startup_check_reports_damage_before_repairing_other_files() {
        for fault in [
            "duplicate",
            "history",
            "current",
            "oversized",
            "preset",
            "active",
        ] {
            let base = tempfile::tempdir().unwrap();
            let store = store_in(&base);
            let dir = module_dir_of(&base);
            write_legacy(&dir, &sample_library());
            let view = store.engine_library_read().unwrap();
            let id = &view.cards[0].id;
            let root = dir.join(CARDS_DIR_NAME);
            let folder = card_store::resolve_card_dir(&root, id).unwrap();
            let mut preset = read_preset_file(&dir, "chain-a").unwrap().unwrap();
            preset.card_ids.push("card-404".into());
            write_preset_file(&dir, &preset).unwrap();
            write_active_file(&dir, "missing").unwrap();
            match fault {
                "duplicate" => fs::create_dir(root.join(format!("{id}-副本"))).unwrap(),
                "history" => {
                    fs::create_dir_all(folder.join("history")).unwrap();
                    fs::write(folder.join("history/000001.json"), "{").unwrap();
                }
                "current" => fs::write(folder.join("current.json"), "{").unwrap(),
                "oversized" => fs::write(
                    folder.join("current.json"),
                    vec![b' '; MAX_ENGINE_FILE_BYTES as usize + 1],
                )
                .unwrap(),
                "preset" => fs::write(dir.join("presets/chain-b/preset.json"), "{").unwrap(),
                _ => fs::write(dir.join(ACTIVE_FILE_NAME), "{").unwrap(),
            }
            let error = store.engine_library_read().unwrap_err().to_string();
            assert!(error.contains("making-module-backup-"), "{fault}: {error}");
            if fault == "duplicate" {
                assert!(error.contains("副本") && error.contains(id));
            }
            assert_eq!(
                read_preset_file(&dir, "chain-a").unwrap().unwrap().card_ids,
                preset.card_ids
            );
            assert!(dir.join(ACTIVE_FILE_NAME).is_file());
        }
    }

    #[test]
    fn legacy_index_reads_all_archives_and_reports_bad_files() {
        use serde_json::json;

        let base = tempfile::tempdir().unwrap();
        let store = store_in(&base);
        let module = module_dir_of(&base);
        let empty = store.engine_legacy_index().unwrap();
        assert!(empty.records.is_empty() && empty.warnings.is_empty());
        assert!(!module.exists());

        write_legacy(&module, &sample_library());
        let library_before = fs::read(module.join("chains.json")).unwrap();
        let conversations = module.join("conversations");
        let trials = module.join("trials");
        fs::create_dir(&conversations).unwrap();
        fs::create_dir(&trials).unwrap();
        let mut originals = Vec::new();
        let mut expected = Vec::new();
        for (id, owner) in [("a", Some("chain-a")), ("b", Some("gone")), ("c", None)] {
            let data = json!({"id": id, "chain_id": owner, "title": "旧会话",
                "created_at": "2026-01-01", "updated_at": "2026-01-01", "turns": []});
            originals.push((conversations.join(format!("{id}.json")), data.to_string()));
            expected.push(
                json!({"id": id, "kind": "conversation", "preset_id": owner, "title": "旧会话"}),
            );
        }
        for (id, owner) in [("trial-a", "chain-a"), ("trial-b", "gone")] {
            let data = json!({"id": id, "chain_id": owner, "chain_name": "名字", "version_id": "v1",
                "version_index": 1, "with_card": false, "question": "试问？", "reply_text": "回答",
                "status": "success", "created_at": "2026-01-01T00:00:00Z", "work_title": "试用项目"});
            originals.push((trials.join(format!("{id}.json")), data.to_string()));
            expected
                .push(json!({"id": id, "kind": "trial", "preset_id": owner, "title": "试问？"}));
        }
        originals.push((conversations.join("bad.json"), "{".into()));
        originals.push((
            trials.join("large.json"),
            "x".repeat(super::super::MAX_TRIAL_RECORD_BYTES as usize + 1),
        ));
        for (path, data) in &originals {
            fs::write(path, data).unwrap();
        }

        let index = store.engine_legacy_index().unwrap();
        assert_eq!(
            serde_json::to_value(index.records).unwrap(),
            json!(expected)
        );
        assert_eq!(index.warnings.len(), 2);
        for name in ["bad.json", "large.json"] {
            assert!(index.warnings.iter().any(|w| w.contains(name)));
        }
        for (path, data) in originals {
            assert_eq!(fs::read(path).unwrap(), data.as_bytes());
        }
        assert_eq!(
            fs::read(module.join("chains.json")).unwrap(),
            library_before
        );
    }

    #[test]
    fn engine_read_migrates_legacy_library_in_lock_and_returns_view() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        write_legacy(&module_dir_of(&base), &sample_library());

        let view = store.engine_library_read().expect("读取（含锁内迁移）");
        // 迁移已发生：墓碑在位、卡片库两预设三张卡、在用＝chain-a（启停状态保留）。
        let tombstone: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(module_dir_of(&base).join("chains.json")).expect("读墓碑"),
        )
        .expect("解析墓碑");
        assert_eq!(tombstone["format_version"], TOMBSTONE_FORMAT_VERSION);
        assert_eq!(view.cards.len(), 3, "A 启用版 2 张＋B 最新版 1 张");
        assert_eq!(view.presets.len(), 2);
        assert_eq!(view.active_preset_id.as_deref(), Some("chain-a"));

        // 字段映射：做法卡 trigger 原样进 use_when、avoid_when 留空；说法卡不带两项。
        let x = view
            .cards
            .iter()
            .find(|c| c.name == "探索")
            .expect("找到探索卡");
        assert_eq!(x.body, "新正文", "在用预设取启用版内容");
        assert_eq!(x.use_when.as_deref(), Some("适用：探索时"));
        assert_eq!(x.avoid_when, None);
        let posture = view
            .cards
            .iter()
            .find(|c| c.name == "傲娇")
            .expect("找到说法卡");
        assert_eq!(posture.use_when, None, "说法卡旧触发描述不迁");
        assert_eq!(posture.body, "嘴硬心软。");

        // 预设名单：id 沿用、卡序＝选定版卡序。
        let preset_a = view
            .presets
            .iter()
            .find(|p| p.id == "chain-a")
            .expect("预设 A");
        assert_eq!(preset_a.name, "情节探索");
        assert_eq!(preset_a.card_ids.len(), 2);
        let preset_b = view
            .presets
            .iter()
            .find(|p| p.id == "chain-b")
            .expect("预设 B");
        assert_eq!(preset_b.card_ids.len(), 1);

        // 幂等重入：第二次读取视图一致、不再迁移（无新备份）。
        let again = store.engine_library_read().expect("再次读取");
        assert_eq!(again.cards.len(), view.cards.len());
        assert_eq!(again.active_preset_id, view.active_preset_id);
    }

    #[test]
    fn engine_read_on_fresh_install_returns_empty_view_without_writing() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        fs::create_dir_all(module_dir_of(&base)).expect("建模块目录");

        let view = store.engine_library_read().expect("空库读取");
        assert!(view.cards.is_empty());
        assert!(view.presets.is_empty());
        assert_eq!(view.active_preset_id, None);
        // 全新安装不落墓碑（首次建库落墓碑归后续车道）、不建目录。
        assert!(!module_dir_of(&base).join("chains.json").exists());
        assert!(!module_dir_of(&base).join(CARDS_DIR_NAME).exists());
    }

    #[test]
    fn engine_read_on_conflict_state_reports_layout_conflict() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        let module = module_dir_of(&base);
        write_legacy(&module, &sample_library());
        // 疑似手动恢复：新布局非空且无迁移标记。
        fs::create_dir_all(module.join(CARDS_DIR_NAME).join("card-9-手工")).expect("建非空卡目录");

        let error = store.engine_library_read().expect_err("冲突报错");
        assert!(
            matches!(error, ChainLibraryError::EngineLayoutConflict { .. }),
            "错误形态：{error:?}"
        );
        assert!(
            error.to_string().contains("未自动处理"),
            "文案明示不自动处理：{error}"
        );
    }

    // ===== 写作侧一致快照 =====

    #[test]
    fn snapshot_engine_cards_returns_in_use_preset_cards_in_order() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        write_legacy(&module_dir_of(&base), &sample_library());

        let cards = store.snapshot_engine_cards().expect("快照");
        assert_eq!(cards.len(), 2, "在用预设 chain-a 的启用版两张卡");
        // 顺序＝预设名单卡序；旧字段包装＋做法两项携带。
        assert_eq!(cards[0].title, "探索");
        assert_eq!(
            cards[0].trigger_desc, "适用：探索时",
            "trigger_desc＝use_when 原样透传"
        );
        assert_eq!(cards[0].use_when.as_deref(), Some("适用：探索时"));
        assert_eq!(cards[0].avoid_when, None);
        assert_eq!(cards[0].slot_type, SLOT_TYPE_REQUIREMENT);
        assert_eq!(cards[0].body, "新正文");
        assert_eq!(cards[1].title, "傲娇");
        assert_eq!(cards[1].slot_type, SLOT_TYPE_POSTURE);
        assert_eq!(cards[1].trigger_desc, "", "说法卡无触发（旧装配不受影响）");
        assert_eq!(cards[1].use_when, None);

        // 停用 → 空快照；启用另一预设 → 其名单卡。
        store.engine_preset_deactivate().expect("停用");
        assert!(store
            .snapshot_engine_cards()
            .expect("停用后快照")
            .is_empty());
        store.engine_preset_activate("chain-b").expect("启用 B");
        let cards = store.snapshot_engine_cards().expect("切换后快照");
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].title, "克制");
        assert_eq!(cards[0].body, "克制正文");

        // 保存后快照如实反映新内容（一致快照：锁内同一次读取）。
        let content = CardContent {
            slot_type: CardSlotType::Requirement,
            name: "克制".to_string(),
            body: "更新后的克制正文。".to_string(),
            use_when: Some("适用：克制时".to_string()),
            avoid_when: Some("不适用：闲聊时".to_string()),
        };
        card_store::save_card(
            &module_dir_of(&base).join(CARDS_DIR_NAME),
            Some(&cards[0].id.clone()),
            &content,
        )
        .expect("改卡");
        let cards = store.snapshot_engine_cards().expect("再快照");
        assert_eq!(cards[0].body, "更新后的克制正文。");
        assert_eq!(cards[0].avoid_when.as_deref(), Some("不适用：闲聊时"));
        assert_eq!(
            cards[0].trigger_desc, "适用：克制时",
            "trigger_desc 仍＝use_when 原样（新保存的卡）"
        );
    }

    #[test]
    fn snapshot_skips_dangling_active_preset_but_errors_on_missing_card() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        let module = module_dir_of(&base);
        write_legacy(&module, &sample_library());
        store.engine_library_read().expect("迁移");
        // 悬空在用指针（active.json 指向不存在的预设）：防御性视为未启用。
        write_active_file(&module, "chain-不存在").expect("写悬空指针");
        assert!(store
            .snapshot_engine_cards()
            .expect("悬空指针快照")
            .is_empty());

        // 名单引用了不存在的卡：如实报错（不静默丢卡注入）。
        write_active_file(&module, "chain-a").expect("恢复指针");
        let mut preset = read_preset_file(&module, "chain-a")
            .expect("读预设")
            .expect("在位");
        preset.card_ids.push("card-999".to_string());
        write_preset_file(&module, &preset).expect("写回名单");
        let error = store.snapshot_engine_cards().expect_err("缺卡报错");
        assert!(
            matches!(error, ChainLibraryError::CardNotFound { ref card_id } if card_id == "card-999"),
            "错误形态：{error:?}"
        );
    }

    // ===== 启停（12000 合计校验）与改名 =====

    #[test]
    fn activate_validates_total_limit_and_keeps_current_active() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        let module = module_dir_of(&base);
        // 旧库照迁（存量兼容读）：两卡合计 > 12000 字的「大预设」＋一个常规预设。
        let big_a = legacy_card("g1", "大卡甲", "适用：甲", &"甲".repeat(6500));
        let big_b = legacy_card("g2", "大卡乙", "适用：乙", &"乙".repeat(6500));
        let library = ChainLibrary {
            format_version: 2,
            chains: vec![
                Chain {
                    id: "chain-big".to_string(),
                    name: "大预设".to_string(),
                    created_at: chrono::Utc::now(),
                    versions: vec![ChainVersion {
                        id: "g1v".to_string(),
                        index: 1,
                        created_at: chrono::Utc::now(),
                        cards: vec![big_a, big_b],
                        change_note: String::new(),
                        trials: Vec::new(),
                    }],
                },
                sample_library().chains[1].clone(),
            ],
            active: None,
        };
        write_legacy(&module, &library);
        store.engine_library_read().expect("迁移");

        // 常规预设先启用（在用基线）。
        store
            .engine_preset_activate("chain-b")
            .expect("启用常规预设");
        assert_eq!(
            store
                .engine_library_read()
                .expect("读取")
                .active_preset_id
                .as_deref(),
            Some("chain-b")
        );

        // 超限启用被拒：报总数与上限，在用预设不变。
        let error = store
            .engine_preset_activate("chain-big")
            .expect_err("超限拒绝");
        assert!(
            matches!(
                error,
                ChainLibraryError::PresetTotalTooLarge { total, limit } if limit == MAX_PRESET_TOTAL_CHARS && total > limit
            ),
            "错误形态：{error:?}"
        );
        assert!(
            error.to_string().contains("当前在用预设保持不变"),
            "文案明示在用不变：{error}"
        );
        assert_eq!(
            store
                .engine_library_read()
                .expect("读取")
                .active_preset_id
                .as_deref(),
            Some("chain-b"),
            "在用预设保持不变"
        );
        // 停用幂等；启用不存在的预设如实报错。
        store.engine_preset_deactivate().expect("停用");
        store.engine_preset_deactivate().expect("再次停用（幂等）");
        let error = store
            .engine_preset_activate("chain-不存在")
            .expect_err("未知预设");
        assert!(
            matches!(error, ChainLibraryError::PresetNotFound { .. }),
            "错误形态：{error:?}"
        );
    }

    #[test]
    fn rename_updates_name_only_without_touching_cards_or_active() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        let module = module_dir_of(&base);
        write_legacy(&module, &sample_library());
        store.engine_library_read().expect("迁移");
        let cards_root = module.join(CARDS_DIR_NAME);
        let cards_before: Vec<_> = card_store::list_cards(&cards_root).expect("列卡");

        store
            .engine_preset_rename("chain-a", "  新名字  ")
            .expect("改名");
        let view = store.engine_library_read().expect("读取");
        let preset_a = view
            .presets
            .iter()
            .find(|p| p.id == "chain-a")
            .expect("预设 A");
        assert_eq!(preset_a.name, "新名字", "名字更新且去首尾空白");
        assert_eq!(preset_a.card_ids.len(), 2, "卡名单不动");
        assert_eq!(
            view.active_preset_id.as_deref(),
            Some("chain-a"),
            "在用状态不动"
        );
        assert_eq!(
            card_store::list_cards(&cards_root).expect("再列卡"),
            cards_before,
            "卡片库逐字未动"
        );

        let error = store
            .engine_preset_rename("chain-a", "   ")
            .expect_err("空名拒绝");
        assert!(
            matches!(error, ChainLibraryError::InvalidChainName { .. }),
            "错误形态：{error:?}"
        );
        let error = store
            .engine_preset_rename("chain-不存在", "名字")
            .expect_err("未知预设");
        assert!(
            matches!(error, ChainLibraryError::PresetNotFound { .. }),
            "错误形态：{error:?}"
        );
    }

    // ===== 历史＋回到（起草基线） =====

    #[test]
    fn card_history_and_restore_with_baseline_checks() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        let module = module_dir_of(&base);
        write_legacy(&module, &sample_library());
        store.engine_library_read().expect("迁移");
        let view = store.engine_library_read().expect("读取");
        let x = view
            .cards
            .iter()
            .find(|c| c.name == "探索")
            .expect("探索卡")
            .clone();

        // 历史：迁移折算 1 条（v1 旧写法，action=migrate，seq 升序）。
        let history = store.engine_card_history(&x.id).expect("读历史");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].action, CardHistoryAction::Migrate);
        assert_eq!(history[0].body, "旧正文");

        // 基线匹配 → 回到成功：当前恢复旧写法、回到本身入历史、返回新当前原文。
        let restored = store
            .engine_card_restore(&x.id, 1, x.clone())
            .expect("回到这一版");
        assert_eq!(restored.body, "旧正文");
        assert_eq!(restored.id, x.id);
        let history = store.engine_card_history(&x.id).expect("再读历史");
        assert_eq!(history.len(), 2, "回到也记一条");
        assert_eq!(history[1].action, CardHistoryAction::Restore);
        assert_eq!(history[1].body, "新正文", "被替换写法先入历史");

        // 基线失效（确认前卡已被修改）：停止并提示重新确认，不写任何东西。
        let error = store
            .engine_card_restore(&x.id, 1, x.clone())
            .expect_err("基线失效拒绝");
        assert!(
            matches!(error, ChainLibraryError::RestoreBaselineStale { .. }),
            "错误形态：{error:?}"
        );
        assert!(
            error.to_string().contains("重新查看"),
            "文案指引重新确认：{error}"
        );
        assert_eq!(
            store.engine_card_history(&x.id).expect("历史未增").len(),
            2,
            "拒绝路径零写入"
        );

        // 基线对象不符（id 对不上）同样按基线失效处理。
        let mut wrong = x.clone();
        wrong.id = "card-别的卡".to_string();
        let error = store
            .engine_card_restore(&x.id, 1, wrong)
            .expect_err("基线对象不符");
        assert!(
            matches!(error, ChainLibraryError::RestoreBaselineStale { .. }),
            "错误形态：{error:?}"
        );

        // 未知卡／未知历史序号如实报错。
        let error = store
            .engine_card_history("card-不存在")
            .expect_err("未知卡");
        assert!(
            matches!(error, ChainLibraryError::CardNotFound { .. }),
            "错误形态：{error:?}"
        );
        let current = store
            .engine_library_read()
            .expect("读取")
            .cards
            .iter()
            .find(|c| c.id == x.id)
            .expect("当前")
            .clone();
        let error = store
            .engine_card_restore(&x.id, 99, current)
            .expect_err("未知序号");
        assert!(
            matches!(error, ChainLibraryError::CardHistoryNotFound { .. }),
            "错误形态：{error:?}"
        );
    }

    // ===== 旧命令不能覆盖 v3（读改写以加载为先，加载失败即不落盘） =====

    #[test]
    fn old_commands_fail_closed_after_engine_migration_and_never_overwrite_tombstone() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let store = store_in(&base);
        let module = module_dir_of(&base);
        write_legacy(&module, &sample_library());

        // 迁移前旧命令照常工作（共存期）。
        assert!(store.load().expect("迁移前旧库可读").chains.len() == 2);

        // 引擎读取触发锁内迁移 → 墓碑 v3。
        store.engine_library_read().expect("迁移");
        let tombstone_bytes = fs::read(module.join("chains.json")).expect("读墓碑");
        let cards_root = module.join(CARDS_DIR_NAME);
        let card_files_before: Vec<_> = fs::read_dir(&cards_root)
            .expect("列卡目录")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .collect();

        // 旧命令读改写全部失败关闭（未知更高版本拒读），不覆盖墓碑、不动新布局。
        for error in [
            store.load().expect_err("旧读失败"),
            store.create_chain("新预设").expect_err("旧建失败"),
            store.deactivate().expect_err("旧停用失败"),
            store
                .rename_chain("chain-a", "改名")
                .expect_err("旧改名失败"),
        ] {
            assert!(
                matches!(error, ChainLibraryError::UnsupportedFormat(3)),
                "旧命令失败关闭（v3 拒读）：{error:?}"
            );
        }
        assert_eq!(
            fs::read(module.join("chains.json")).expect("再读墓碑"),
            tombstone_bytes,
            "墓碑逐字节未动"
        );
        let card_files_after: Vec<_> = fs::read_dir(&cards_root)
            .expect("再列卡目录")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .collect();
        assert_eq!(card_files_before, card_files_after, "新布局目录未被触碰");
    }
}
