//! 旧库一次性迁移（rework-prompt-engine-cards 阶段二 2.6，design D5）。
//!
//! 显式传入 `making-module/` 根目录执行（`migrate_legacy_library`）；**不接启动
//! 自动迁移、不接库锁、不解析应用数据目录**（集成属后续车道；本模块对传入
//! 路径之外的一切不碰，也绝不写作品文件夹）。
//!
//! 契约（D5）：
//! - 模式判定四分支：v1/v2 主文件＋空新目录→迁移；墓碑 v3 或主文件不存在→
//!   无可迁移（墓碑＋残留标记→只删标记）；v1/v2＋非空新目录且无标记→状态
//!   冲突明确报错不自动处理；损坏／超限→明确报错不迁移。
//! - 迁移步骤：标记先行（原子写）→备份（`making-module-backup-<UTC时间戳>/`
//!   ＋`report.json`，失败中止可重试）→建卡（编号分配、`title`→`name`、说法卡
//!   丢触发描述、做法卡 `trigger_desc`→`use_when` 且 `avoid_when` 留空、缺
//!   `slot_type` 视为做法卡、旧合法空正文照迁）→同类型同名历史保守配对（相对
//!   次序、配不上不硬凑，`action = migrate`、时间取旧版 `created_at`）→
//!   `presets/<旧chain_id>/preset.json`（id 沿用、零版链路＝零卡名单、名字保留）
//!   →`active.json`（启停状态保留）→墓碑 v3 原子提交→删标记。
//! - `conversations/`、`trials/` 原位不动（旧记录原样保留）。
//! - 中断安全：提交前旧主文件一字不动；「标记在＋v1/v2」→清空新布局重跑；
//!   「标记在＋墓碑」→只删标记。没有同时丢旧文与新文的窗口。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::card_store::{self, CardContent, CardSlotType};
use super::engine::{
    ActiveFile, PresetFile, ACTIVE_FILE_NAME, CARDS_DIR_NAME, PRESETS_DIR_NAME, PRESET_FILE_NAME,
};
use super::{
    chains_file_in, is_safe_id_component, read_chains_file_bounded, Chain, ChainLibrary,
    ChainLibraryError, ChainVersion, RequirementCard, CHAINS_FILE_NAME, SLOT_TYPE_POSTURE,
};

// ========== 常量 ==========

/// 墓碑格式版本（v3）：迁移提交后的 `chains.json` 内容；旧版本应用按既有
/// 「未知更高版本明确拒读」规则失败关闭，杜绝旧格式双写。
pub const TOMBSTONE_FORMAT_VERSION: u32 = 3;

/// 迁移进行中标记（中断重跑判据；内容＝开始时间，仅诊断用、从不解析）。
const MIGRATION_MARKER_NAME: &str = ".migration-in-progress";

/// 备份目录前缀（完整名＝前缀＋UTC 时间戳，如 `making-module-backup-20261127T153000Z`）。
const BACKUP_DIR_PREFIX: &str = "making-module-backup-";

/// 备份内的迁移报告文件名（记迁移时间与来源格式版本）。
const REPORT_FILE_NAME: &str = "report.json";

// 新布局目录与文件名（cards/、presets/、preset.json、active.json）由 engine
// 模块统一持有（engine::CARDS_DIR_NAME 等），本模块导入复用同一真相源。

// ========== 数据形状（D2；预设库管理车道后续接管完整 CRUD） ==========

/// 墓碑：迁移提交后的 `chains.json`。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Tombstone {
    format_version: u32,
    migrated_at: DateTime<Utc>,
}

// `presets/<preset_id>/preset.json` 与 `active.json` 的形状由 engine 模块统一
// 持有（engine::PresetFile／engine::ActiveFile）；迁移负责首批落盘。

/// 备份 `report.json`：记迁移时间与来源格式版本。
#[derive(Debug, Serialize)]
struct BackupReport {
    migrated_at: DateTime<Utc>,
    source_format_version: u32,
}

// ========== 结果与错误（中文文案，静默失败禁止） ==========

/// 迁移的落点（计数口径：预设含零版链路；历史条目含全部折算条目）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationStatus {
    /// 执行了完整迁移（墓碑已提交）。
    Executed,
    /// 墓碑已在此前提交（本次幂等重入；顺带清理了残留标记）。
    AlreadyMigrated,
    /// 无旧主文件，无可迁移（新布局模式）。
    NothingToMigrate,
}

/// 迁移结果（只含计数与备份目录名，不含任何内容）。
#[derive(Debug, Clone)]
pub struct MigrationOutcome {
    pub status: MigrationStatus,
    pub presets: usize,
    pub cards: usize,
    pub history_entries: usize,
    pub backup_dir_name: Option<String>,
}

impl MigrationOutcome {
    fn nothing(status: MigrationStatus) -> Self {
        MigrationOutcome {
            status,
            presets: 0,
            cards: 0,
            history_entries: 0,
            backup_dir_name: None,
        }
    }
}

/// 迁移错误：全部如实上报；除「执行中被标记的失败」外，判定期错误零痕迹。
#[derive(Debug)]
pub enum MigrationError {
    /// 读取失败（IO）。
    Read(String),
    /// 写入失败（建目录、临时文件、原子替换等）。
    Write(String),
    /// 旧主文件损坏（不是有效的旧预设库 JSON）。
    LegacyCorrupt,
    /// 旧主文件超过 1 MiB 读取上限。
    LegacyTooLarge { actual_bytes: u64 },
    /// 主文件由更新版本创建（格式版本高于墓碑 v3），无法安全迁移。
    UnsupportedFormat { format_version: u32 },
    /// 旧库数据无效（如预设标识不能安全作路径分量）。
    InvalidLegacy { reason: String },
    /// 状态冲突：v1/v2 主文件在、无迁移标记、但新布局目录非空——疑似手动
    /// 恢复或文件被改动，不自动处理。
    ModeConflict { detail: String },
    /// 备份失败（迁移中止；标记保留，重跑路径成立，可重试）。
    Backup(String),
    /// 建卡／历史／预设写入失败（标记保留，重跑自动清空重做）。
    Card(card_store::CardStoreError),
}

impl From<card_store::CardStoreError> for MigrationError {
    fn from(error: card_store::CardStoreError) -> Self {
        MigrationError::Card(error)
    }
}

impl std::fmt::Display for MigrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MigrationError::Read(msg) => write!(f, "读取旧预设库失败: {msg}"),
            MigrationError::Write(msg) => write!(f, "迁移写入失败: {msg}"),
            MigrationError::LegacyCorrupt => {
                write!(f, "chains.json 损坏（不是有效的旧预设库数据），未做任何修改")
            }
            MigrationError::LegacyTooLarge { actual_bytes } => write!(
                f,
                "chains.json 超过 1 MiB 读取上限（当前 {actual_bytes} 字节），未做任何修改；可从备份恢复后重试"
            ),
            MigrationError::UnsupportedFormat { format_version } => write!(
                f,
                "chains.json 由更新版本创建（格式版本 {format_version}），当前应用无法安全读取，请先升级应用"
            ),
            MigrationError::InvalidLegacy { reason } => {
                write!(f, "旧预设库数据无效: {reason}，未做任何修改")
            }
            MigrationError::ModeConflict { detail } => write!(
                f,
                "预设库状态冲突（{detail}）：疑似手动恢复或文件被改动，未自动处理；请人工核对后重试"
            ),
            MigrationError::Backup(msg) => {
                write!(f, "备份旧预设库失败: {msg}（迁移已中止，可重试）")
            }
            MigrationError::Card(error) => write!(f, "迁移建卡失败: {error}"),
        }
    }
}

impl std::error::Error for MigrationError {}

// ========== 入口（显式传入 making-module 根；不接启动自动迁移） ==========

/// 对指定 `making-module/` 根执行一次性迁移（design D5）。模式判定四分支：
/// 墓碑／缺失→幂等或无可迁移；v1/v2→标记-备份-建卡-名单-在用状态-墓碑提交；
/// 损坏／超限／过新／冲突→如实报错（判定期错误零痕迹）。
pub fn migrate_legacy_library(module_dir: &Path) -> Result<MigrationOutcome, MigrationError> {
    let chains_path = chains_file_in(module_dir);
    if !chains_path.is_file() {
        // 分支二之半：主文件不存在＝新布局模式（全新安装），无可迁移；
        // 顺带清理可能存在的孤儿标记。
        remove_marker(module_dir);
        return Ok(MigrationOutcome::nothing(MigrationStatus::NothingToMigrate));
    }
    let legacy_text = read_chains_file_bounded(&chains_path).map_err(|error| match error {
        ChainLibraryError::TooLarge { actual_bytes } => {
            MigrationError::LegacyTooLarge { actual_bytes }
        }
        ChainLibraryError::Read(msg) => MigrationError::Read(msg),
        other => MigrationError::Read(other.to_string()),
    })?;
    let legacy: ChainLibrary =
        serde_json::from_str(&legacy_text).map_err(|_| MigrationError::LegacyCorrupt)?;
    match legacy.format_version {
        TOMBSTONE_FORMAT_VERSION => {
            // 墓碑：迁移已提交。标记若仍在（提交后、删标记前中断）→只删标记。
            remove_marker(module_dir);
            Ok(MigrationOutcome::nothing(MigrationStatus::AlreadyMigrated))
        }
        version if version > TOMBSTONE_FORMAT_VERSION => Err(MigrationError::UnsupportedFormat {
            format_version: version,
        }),
        _ => {
            // v1/v2（含缺省）：预设标识须能安全作路径分量（防拼接注入）。
            if let Some(chain) = legacy.chains.iter().find(|c| !is_safe_id_component(&c.id)) {
                return Err(MigrationError::InvalidLegacy {
                    reason: format!("预设标识不安全：{}", chain.id),
                });
            }
            if marker_path(module_dir).is_file() {
                // 中断重跑：源主文件未动（提交前不改），清空新布局后重做。
                wipe_new_layout(module_dir)?;
            } else if dir_has_entries(&module_dir.join(CARDS_DIR_NAME))
                || dir_has_entries(&module_dir.join(PRESETS_DIR_NAME))
            {
                // 分支三：无标记而新布局非空——疑似手动恢复或文件被改动。
                return Err(MigrationError::ModeConflict {
                    detail: "v1/v2 主文件在、无迁移标记，但 cards/ 或 presets/ 非空".to_string(),
                });
            }
            execute_migration(module_dir, &legacy, &chains_path)
        }
    }
}

// ========== 迁移执行（D5 步骤 1–9） ==========

fn execute_migration(
    module_dir: &Path,
    legacy: &ChainLibrary,
    chains_path: &Path,
) -> Result<MigrationOutcome, MigrationError> {
    let migrated_at = Utc::now();
    // 1. 标记先行（原子写；中断重跑判据）。
    write_marker(module_dir, migrated_at)?;
    // 2. 备份（失败中止；标记保留——「标记＋v1/v2」的重跑路径成立）。
    let backup_dir_name =
        backup_legacy_file(module_dir, chains_path, legacy.format_version, migrated_at)?;
    // 3–6. 建卡＋保守历史＋预设名单（预设 id 沿用旧链路 id；零版＝零卡名单）。
    let cards_root = module_dir.join(CARDS_DIR_NAME);
    let mut cards_count = 0usize;
    let mut history_count = 0usize;
    for chain in &legacy.chains {
        let mut card_ids: Vec<String> = Vec::new();
        if let Some((selected_index, selected)) = select_version(legacy, chain) {
            for card_index in 0..selected.cards.len() {
                let content = legacy_card_content(&selected.cards[card_index]);
                let prior = conservative_prior_versions(chain, selected_index, card_index);
                let card_id =
                    card_store::migrate_card(&cards_root, &content, selected.created_at, &prior)?;
                history_count += prior.len();
                card_ids.push(card_id);
            }
            cards_count += selected.cards.len();
        }
        write_preset_file(
            module_dir,
            &PresetFile {
                id: chain.id.clone(),
                name: chain.name.clone(),
                card_ids,
                // 原样保真：预设建卡时间沿用旧链路时间（更新语义归预设库车道）。
                created_at: chain.created_at,
                updated_at: chain.created_at,
            },
        )?;
    }
    // 7. 在用状态（启停状态保留；旧库未启用时清掉可能的残缺 active.json）。
    match &legacy.active {
        Some(active) => write_active_file(module_dir, &active.chain_id)?,
        None => {
            let stale = module_dir.join(ACTIVE_FILE_NAME);
            if stale.is_file() {
                let _ = fs::remove_file(&stale);
            }
        }
    }
    // 8. 墓碑提交（原子替换 chains.json；此后旧版本应用按「未知更高版本」拒读）。
    write_tombstone(module_dir, migrated_at)?;
    // 9. 删标记（失败自愈：下次见「标记＋墓碑」只删标记）。
    remove_marker(module_dir);
    Ok(MigrationOutcome {
        status: MigrationStatus::Executed,
        presets: legacy.chains.len(),
        cards: cards_count,
        history_entries: history_count,
        backup_dir_name: Some(backup_dir_name),
    })
}

/// 逐预设选定版（D5 步骤 3）：启用中的链路用其**启用版**；其余（含从未启用、
/// 已停用）用**最新版**；零版链路→无选定版（迁为空名单）。启用版悬空（含
/// 启用版已被删的病态数据）防御性回退最新版。
fn select_version<'a>(
    legacy: &ChainLibrary,
    chain: &'a Chain,
) -> Option<(usize, &'a ChainVersion)> {
    let enabled_index = legacy
        .active
        .as_ref()
        .filter(|active| active.chain_id == chain.id)
        .and_then(|active| {
            chain
                .versions
                .iter()
                .position(|version| version.id == active.version_id)
        });
    let selected = enabled_index.or_else(|| {
        if chain.versions.is_empty() {
            None
        } else {
            Some(chain.versions.len() - 1)
        }
    });
    selected.map(|index| (index, &chain.versions[index]))
}

/// 旧卡 → 新卡内容（D5 步骤 4）：`title`→`name` 原样、`body` 原样（含旧合法
/// 空正文）；做法卡 `trigger_desc` 原样进 `use_when`、`avoid_when` 留空（不硬
/// 凑）；说法卡旧触发描述不迁（本就不发给 AI；备份里都在）。缺 `slot_type`
/// 的存量卡按 serde 缺省已是 `requirement`＝做法卡。
fn legacy_card_content(card: &RequirementCard) -> CardContent {
    let slot_type = legacy_slot_type_of(card);
    match slot_type {
        CardSlotType::Posture => CardContent {
            slot_type,
            name: card.title.clone(),
            body: card.body.clone(),
            use_when: None,
            avoid_when: None,
        },
        CardSlotType::Requirement => CardContent {
            slot_type,
            name: card.title.clone(),
            body: card.body.clone(),
            use_when: Some(card.trigger_desc.clone()),
            avoid_when: None,
        },
    }
}

fn legacy_slot_type_of(card: &RequirementCard) -> CardSlotType {
    if card.slot_type == SLOT_TYPE_POSTURE {
        CardSlotType::Posture
    } else {
        CardSlotType::Requirement
    }
}

/// 同类型同名保守配对（D5 步骤 5）：沿选定版**向前**逐版找「同 `slot_type` 且
/// 同卡名」的前身；同名多张按各版内相对次序配对（选定版中第 k 个同键卡 ↔
/// 各旧版中第 k 个同键卡）；配不上不硬凑。返回按时间升序的历史来源
/// （旧→新，供 `migrate_card` 编 seq）；某旧版无第 k 个同键卡则跳过该版。
fn conservative_prior_versions(
    chain: &Chain,
    selected_index: usize,
    card_index: usize,
) -> Vec<(DateTime<Utc>, CardContent)> {
    let selected = &chain.versions[selected_index];
    let card = &selected.cards[card_index];
    let same_key = |other: &RequirementCard| {
        legacy_slot_type_of(other) == legacy_slot_type_of(card) && other.title == card.title
    };
    // 选定版内本卡的同键相对次序（第 k 个）。
    let relative = selected.cards[..card_index]
        .iter()
        .filter(|c| same_key(c))
        .count();
    let mut found: Vec<(DateTime<Utc>, CardContent)> = Vec::new();
    // 版本数组按追加序（时间升序）：向前逐版取「该版第 k 个同键卡」。
    for version in &chain.versions[..selected_index] {
        if let Some(matched) = version.cards.iter().filter(|c| same_key(c)).nth(relative) {
            found.push((version.created_at, legacy_card_content(matched)));
        }
    }
    found
}

// ========== 落盘原语（模块内私有） ==========

fn marker_path(module_dir: &Path) -> PathBuf {
    module_dir.join(MIGRATION_MARKER_NAME)
}

fn write_marker(module_dir: &Path, started_at: DateTime<Utc>) -> Result<(), MigrationError> {
    write_file_atomic(
        module_dir,
        MIGRATION_MARKER_NAME,
        started_at.to_rfc3339().as_bytes(),
    )
}

/// 删标记（尽力而为）：失败自愈——下次见「标记＋墓碑」只删标记。
fn remove_marker(module_dir: &Path) {
    let _ = fs::remove_file(marker_path(module_dir));
}

/// 中断重跑的清场（D5：清空 `cards/`／`presets/`／`active.json` 后重做；
/// 源主文件未动、备份已在；不碰 `conversations/`／`trials/`／备份目录）。
fn wipe_new_layout(module_dir: &Path) -> Result<(), MigrationError> {
    for dir_name in [CARDS_DIR_NAME, PRESETS_DIR_NAME] {
        let dir = module_dir.join(dir_name);
        if dir.is_dir() {
            fs::remove_dir_all(&dir).map_err(|e| MigrationError::Write(e.to_string()))?;
        }
    }
    let active = module_dir.join(ACTIVE_FILE_NAME);
    if active.is_file() {
        fs::remove_file(&active).map_err(|e| MigrationError::Write(e.to_string()))?;
    }
    Ok(())
}

fn backup_legacy_file(
    module_dir: &Path,
    chains_path: &Path,
    source_format_version: u32,
    migrated_at: DateTime<Utc>,
) -> Result<String, MigrationError> {
    let dir_name = format!(
        "{BACKUP_DIR_PREFIX}{}",
        migrated_at.format("%Y%m%dT%H%M%SZ")
    );
    let backup_dir = module_dir.join(&dir_name);
    let backup_err = |e: std::io::Error| MigrationError::Backup(e.to_string());
    fs::create_dir_all(&backup_dir).map_err(backup_err)?;
    fs::copy(chains_path, backup_dir.join(CHAINS_FILE_NAME)).map_err(backup_err)?;
    let report = serde_json::to_string_pretty(&BackupReport {
        migrated_at,
        source_format_version,
    })
    .map_err(|e| MigrationError::Backup(e.to_string()))?;
    fs::write(backup_dir.join(REPORT_FILE_NAME), report).map_err(backup_err)?;
    Ok(dir_name)
}

fn write_preset_file(module_dir: &Path, preset: &PresetFile) -> Result<(), MigrationError> {
    let dir = module_dir.join(PRESETS_DIR_NAME).join(&preset.id);
    fs::create_dir_all(&dir).map_err(|e| MigrationError::Write(e.to_string()))?;
    let json =
        serde_json::to_string_pretty(preset).map_err(|e| MigrationError::Write(e.to_string()))?;
    write_file_atomic(&dir, PRESET_FILE_NAME, json.as_bytes())
}

fn write_active_file(module_dir: &Path, preset_id: &str) -> Result<(), MigrationError> {
    let json = serde_json::to_string_pretty(&ActiveFile {
        preset_id: preset_id.to_string(),
    })
    .map_err(|e| MigrationError::Write(e.to_string()))?;
    write_file_atomic(module_dir, ACTIVE_FILE_NAME, json.as_bytes())
}

pub(super) fn write_tombstone(
    module_dir: &Path,
    migrated_at: DateTime<Utc>,
) -> Result<(), MigrationError> {
    let json = serde_json::to_string_pretty(&Tombstone {
        format_version: TOMBSTONE_FORMAT_VERSION,
        migrated_at,
    })
    .map_err(|e| MigrationError::Write(e.to_string()))?;
    write_file_atomic(module_dir, CHAINS_FILE_NAME, json.as_bytes())
}

/// 原子写文件（临时文件＋persist，同 chains.json／card_store 落盘形态）。
fn write_file_atomic(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<(), MigrationError> {
    let write_err = |e: std::io::Error| MigrationError::Write(e.to_string());
    let mut temp_file = tempfile::NamedTempFile::new_in(dir).map_err(write_err)?;
    temp_file.write_all(bytes).map_err(write_err)?;
    temp_file.flush().map_err(write_err)?;
    temp_file
        .persist(dir.join(file_name))
        .map(|_| ())
        .map_err(|e| MigrationError::Write(e.error.to_string()))
}

fn dir_has_entries(path: &Path) -> bool {
    path.is_dir()
        && fs::read_dir(path)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false)
}

// ========== 测试（一律临时目录；绝不触碰真实应用数据目录） ==========

#[cfg(test)]
mod tests {
    use super::card_store::{self, CardHistoryAction, SaveOutcomeKind};
    use super::*;
    use crate::chain_library::{ActiveRef, Chain, ChainLibrary, ChainVersion, RequirementCard};
    use chrono::TimeZone;

    /// 固定时间戳（确定性断言用）。
    fn at(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).single().expect("时间戳有效")
    }

    fn legacy_card(id: &str, title: &str, trigger: &str, body: &str) -> RequirementCard {
        RequirementCard {
            id: id.to_string(),
            title: title.to_string(),
            trigger_desc: trigger.to_string(),
            body: body.to_string(),
            slot_type: super::super::SLOT_TYPE_REQUIREMENT.to_string(),
            // 旧库卡无独立适用情形两项（迁移映射见 legacy_card_content）。
            use_when: None,
            avoid_when: None,
        }
    }

    fn legacy_posture(id: &str, title: &str, trigger: &str, body: &str) -> RequirementCard {
        RequirementCard {
            slot_type: super::super::SLOT_TYPE_POSTURE.to_string(),
            ..legacy_card(id, title, trigger, body)
        }
    }

    fn legacy_version(
        id: &str,
        index: u32,
        secs: i64,
        cards: Vec<RequirementCard>,
    ) -> ChainVersion {
        ChainVersion {
            id: id.to_string(),
            index,
            created_at: at(secs),
            cards,
            change_note: String::new(),
            trials: Vec::new(),
        }
    }

    fn legacy_chain(id: &str, name: &str, versions: Vec<ChainVersion>) -> Chain {
        Chain {
            id: id.to_string(),
            name: name.to_string(),
            created_at: at(0),
            versions,
        }
    }

    fn write_legacy(module_dir: &Path, library: &ChainLibrary) {
        fs::create_dir_all(module_dir).expect("建模块目录");
        let json = serde_json::to_string_pretty(library).expect("序列化旧库");
        fs::write(module_dir.join(CHAINS_FILE_NAME), json).expect("写旧主文件");
    }

    fn read_preset(module_dir: &Path, chain_id: &str) -> PresetFile {
        let path = module_dir
            .join(PRESETS_DIR_NAME)
            .join(chain_id)
            .join(PRESET_FILE_NAME);
        let text = fs::read_to_string(path).expect("读 preset.json");
        serde_json::from_str(&text).expect("解析 preset.json")
    }

    fn tombstone_of(module_dir: &Path) -> Tombstone {
        let text = fs::read_to_string(module_dir.join(CHAINS_FILE_NAME)).expect("读墓碑");
        serde_json::from_str(&text).expect("解析墓碑")
    }

    fn active_of(module_dir: &Path) -> ActiveFile {
        let text = fs::read_to_string(module_dir.join(ACTIVE_FILE_NAME)).expect("读 active.json");
        serde_json::from_str(&text).expect("解析 active.json")
    }

    fn backup_dirs_of(module_dir: &Path) -> Vec<String> {
        fs::read_dir(module_dir)
            .expect("列模块目录")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with(BACKUP_DIR_PREFIX))
            .collect()
    }

    fn cards_root_of(module_dir: &Path) -> PathBuf {
        module_dir.join(CARDS_DIR_NAME)
    }

    // ===== 选定版／备份／在用状态／墓碑（D5 步骤 3、2、7、8） =====

    #[test]
    fn migration_selects_enabled_version_for_active_chain_and_latest_for_others() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        let x_old = legacy_card("k1", "探索", "适用：旧", "旧正文");
        let x_new = legacy_card("k2", "探索", "适用：新", "新正文");
        let y = legacy_card("k3", "保留可能", "适用：y", "正文Y");
        let x_newest = legacy_card("k4", "探索", "适用：最新", "第三版正文");
        let chain_a = legacy_chain(
            "chain-a",
            "情节探索",
            vec![
                legacy_version("v1", 1, 1000, vec![x_old]),
                legacy_version("v2", 2, 2000, vec![x_new, y]),
                legacy_version("v3", 3, 3000, vec![x_newest]),
            ],
        );
        let z_old = legacy_card("k5", "克制", "适用：z旧", "z旧正文");
        let z_new = legacy_card("k6", "克制", "适用：z新", "z新正文");
        let chain_b = legacy_chain(
            "chain-b",
            "对话打磨",
            vec![
                legacy_version("b1", 1, 1000, vec![z_old]),
                legacy_version("b2", 2, 2000, vec![z_new]),
            ],
        );
        write_legacy(
            &module,
            &ChainLibrary {
                format_version: 2,
                chains: vec![chain_a, chain_b],
                active: Some(ActiveRef {
                    chain_id: "chain-a".to_string(),
                    version_id: "v2".to_string(),
                }),
            },
        );
        // 旧记录在场（同测原样保留）。
        fs::create_dir_all(module.join("conversations")).expect("建会话目录");
        fs::write(module.join("conversations/mc-1.json"), "旧会话档案").expect("写旧会话");
        fs::create_dir_all(module.join("trials")).expect("建试问目录");
        fs::write(module.join("trials/trial-1.json"), "旧试问证据").expect("写旧试问");
        let old_bytes = fs::read(module.join(CHAINS_FILE_NAME)).expect("读旧主文件");

        let outcome = migrate_legacy_library(&module).expect("迁移");
        assert_eq!(outcome.status, MigrationStatus::Executed);
        assert_eq!(outcome.presets, 2);
        assert_eq!(outcome.cards, 3, "A 启用版 2 张＋B 最新版 1 张");
        assert_eq!(outcome.history_entries, 2, "探索×1（v1）＋克制×1（v1）");

        // A 取启用版 v2（不是最新 v3）；B 取最新版。
        let preset_a = read_preset(&module, "chain-a");
        assert_eq!(preset_a.name, "情节探索");
        assert_eq!(preset_a.card_ids.len(), 2);
        let preset_b = read_preset(&module, "chain-b");
        assert_eq!(preset_b.card_ids.len(), 1);
        assert_eq!(preset_a.id, "chain-a");
        assert_eq!(preset_b.id, "chain-b");

        let root = cards_root_of(&module);
        let x = card_store::load_current(&root, &preset_a.card_ids[0]).expect("读探索");
        assert_eq!(x.body, "新正文", "A 的卡取启用版 v2 内容");
        assert_eq!(
            x.use_when.as_deref(),
            Some("适用：新"),
            "做法卡 trigger→use_when"
        );
        assert_eq!(x.avoid_when, None, "avoid_when 留空不硬凑");
        let y_current = card_store::load_current(&root, &preset_a.card_ids[1]).expect("读保留可能");
        assert_eq!(y_current.body, "正文Y");
        let z = card_store::load_current(&root, &preset_b.card_ids[0]).expect("读克制");
        assert_eq!(z.body, "z新正文", "B 的卡取最新版内容");

        // 在用状态保留＋墓碑 v3＋备份＋旧记录原样＋标记已删。
        assert_eq!(active_of(&module).preset_id, "chain-a");
        assert_eq!(
            tombstone_of(&module).format_version,
            TOMBSTONE_FORMAT_VERSION
        );
        let backup = module.join(outcome.backup_dir_name.as_deref().expect("备份目录名"));
        assert!(backup.is_dir());
        assert_eq!(
            fs::read(backup.join(CHAINS_FILE_NAME)).expect("读备份主文件"),
            old_bytes,
            "备份逐字节等于旧主文件"
        );
        assert!(
            backup.join(REPORT_FILE_NAME).is_file(),
            "备份附 report.json"
        );
        assert_eq!(
            fs::read_to_string(module.join("conversations/mc-1.json")).expect("读旧会话"),
            "旧会话档案",
            "旧会话原样"
        );
        assert_eq!(
            fs::read_to_string(module.join("trials/trial-1.json")).expect("读旧试问"),
            "旧试问证据",
            "旧试问原样"
        );
        assert!(!marker_path(&module).exists(), "迁移完成后标记已删");

        // 折算历史：探索卡一条（v1 内容，action=migrate，时间＝v1 created_at）。
        let history = card_store::list_history(&root, &preset_a.card_ids[0]).expect("读历史");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].action, CardHistoryAction::Migrate);
        assert_eq!(history[0].body, "旧正文");
        assert_eq!(history[0].saved_at, at(1000));
        assert_eq!(history[0].seq, 1);
    }

    // ===== 保守历史配对（D5 步骤 5） =====

    #[test]
    fn conservative_history_pairs_same_type_and_name_by_relative_order() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        let a = legacy_card("a", "同名", "适用：a", "a内容");
        let b = legacy_card("b", "同名", "适用：b", "b内容");
        let c = legacy_card("c", "同名", "适用：c", "c内容");
        let d = legacy_card("d", "同名", "适用：d", "d内容");
        let e = legacy_card("e", "同名", "适用：e", "e内容");
        let chain_a = legacy_chain(
            "chain-a",
            "同名多张",
            vec![
                legacy_version(
                    "v1",
                    1,
                    100,
                    vec![a, b.clone(), legacy_card("x", "甲", "适用：x", "甲内容")],
                ),
                legacy_version("v2", 2, 200, vec![c]),
                legacy_version("v3", 3, 300, vec![d, e]),
            ],
        );
        // 中途改名：v2 选中（最新）的「甲改」对不上 v1 的「甲」——不硬凑。
        let renamed_new = legacy_card("r2", "甲改", "适用：r", "甲改内容");
        let chain_b = legacy_chain(
            "chain-b",
            "中途改名",
            vec![
                legacy_version(
                    "b1",
                    1,
                    100,
                    vec![legacy_card("r1", "甲", "适用：r", "甲旧内容")],
                ),
                legacy_version("b2", 2, 200, vec![renamed_new]),
            ],
        );
        // 类型不同：v2 的做法卡「同名」对不上 v1 的说法卡「同名」。
        let chain_c = legacy_chain(
            "chain-c",
            "类型不同",
            vec![
                legacy_version(
                    "c1",
                    1,
                    100,
                    vec![legacy_posture("p1", "同名", "供参考", "p内容")],
                ),
                legacy_version(
                    "c2",
                    2,
                    200,
                    vec![legacy_card("q1", "同名", "适用：q", "q内容")],
                ),
            ],
        );
        write_legacy(
            &module,
            &ChainLibrary {
                format_version: 2,
                chains: vec![chain_a, chain_b, chain_c],
                active: Some(ActiveRef {
                    chain_id: "chain-a".to_string(),
                    version_id: "v3".to_string(),
                }),
            },
        );

        let outcome = migrate_legacy_library(&module).expect("迁移");
        assert_eq!(outcome.cards, 4, "同名×2＋甲改×1＋同名(做法)×1");
        assert_eq!(outcome.history_entries, 3, "d 配 a、c；e 配 b；其余不配");

        let root = cards_root_of(&module);
        let preset_a = read_preset(&module, "chain-a");
        // 第 1 个「同名」（d，相对次序 0）：v1 的 a＋v2 的 c，时间升序。
        let d_history = card_store::list_history(&root, &preset_a.card_ids[0]).expect("读历史");
        assert_eq!(d_history.len(), 2);
        assert_eq!(d_history[0].body, "a内容");
        assert_eq!(d_history[0].saved_at, at(100));
        assert_eq!(d_history[1].body, "c内容");
        assert_eq!(d_history[1].saved_at, at(200));
        assert_eq!(
            card_store::load_current(&root, &preset_a.card_ids[0])
                .expect("读当前")
                .body,
            "d内容"
        );
        // 第 2 个「同名」（e，相对次序 1）：只配 v1 的 b（v2 无第 2 个）。
        let e_history = card_store::list_history(&root, &preset_a.card_ids[1]).expect("读历史");
        assert_eq!(e_history.len(), 1);
        assert_eq!(e_history[0].body, "b内容");
        // 中途改名：无历史（不硬凑，旧写法留在备份）。
        let preset_b = read_preset(&module, "chain-b");
        assert!(
            card_store::list_history(&root, &preset_b.card_ids[0])
                .expect("读历史")
                .is_empty(),
            "改过卡名配不上＝不硬凑"
        );
        // 类型不同：无历史。
        let preset_c = read_preset(&module, "chain-c");
        assert!(
            card_store::list_history(&root, &preset_c.card_ids[0])
                .expect("读历史")
                .is_empty(),
            "同卡名不同类型＝不配"
        );
    }

    // ===== 零版链路（名字保留的零卡名单；启停状态保留） =====

    #[test]
    fn zero_version_chain_migrates_to_named_empty_preset() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        let empty = legacy_chain("chain-empty", "空预设", Vec::new());
        let full = legacy_chain(
            "chain-full",
            "有卡预设",
            vec![legacy_version(
                "v1",
                1,
                1000,
                vec![legacy_card("k1", "卡甲", "适用：甲", "甲正文")],
            )],
        );
        // 病态防御：启用指针指向零版链路（旧库读取层会补版，原始文件可能悬空）。
        write_legacy(
            &module,
            &ChainLibrary {
                format_version: 2,
                chains: vec![empty, full],
                active: Some(ActiveRef {
                    chain_id: "chain-empty".to_string(),
                    version_id: "不存在的版本".to_string(),
                }),
            },
        );

        let outcome = migrate_legacy_library(&module).expect("迁移");
        assert_eq!(outcome.presets, 2);
        assert_eq!(outcome.cards, 1, "只有 chain-full 出卡");
        assert_eq!(outcome.history_entries, 0);

        let preset_empty = read_preset(&module, "chain-empty");
        assert_eq!(preset_empty.name, "空预设", "零版链路名字保留");
        assert!(preset_empty.card_ids.is_empty(), "零版＝零卡名单，不硬造");
        assert_eq!(
            active_of(&module).preset_id,
            "chain-empty",
            "启停状态保留（含悬空启用指针）"
        );
        assert_eq!(read_preset(&module, "chain-full").card_ids.len(), 1);
    }

    // ===== 存量兼容读：缺类型／空正文／空 avoid_when／说法卡丢触发（照迁可读、可回到） =====

    #[test]
    fn legacy_empty_fields_migrate_verbatim_and_migrated_history_restores() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        // v1 形状手写 JSON：无 slot_type 字段、空正文、说法卡带触发描述。
        let legacy_json = r#"{
  "format_version": 1,
  "chains": [
    {
      "id": "chain-1",
      "name": "旧库",
      "created_at": "2026-01-01T00:00:00Z",
      "versions": [
        {
          "id": "v1",
          "index": 1,
          "created_at": "2026-01-02T00:00:00Z",
          "cards": [
            { "id": "k1", "title": "无类型卡", "trigger_desc": "适用：需要判断时", "body": "" }
          ]
        },
        {
          "id": "v2",
          "index": 2,
          "created_at": "2026-01-03T00:00:00Z",
          "cards": [
            { "id": "k2", "title": "无类型卡", "trigger_desc": "适用：需要判断时", "body": "补上了正文" },
            { "id": "k3", "title": "傲娇", "trigger_desc": "仅供选择的旧触发描述", "body": "嘴硬心软。", "slot_type": "posture" }
          ]
        }
      ]
    }
  ],
  "active": { "chain_id": "chain-1", "version_id": "v2" }
}"#;
        fs::create_dir_all(&module).expect("建模块目录");
        fs::write(module.join(CHAINS_FILE_NAME), legacy_json).expect("写旧主文件");

        let outcome = migrate_legacy_library(&module).expect("迁移");
        assert_eq!(outcome.cards, 2);
        assert_eq!(outcome.history_entries, 1, "无类型卡×1（v1 空正文写法）");

        let root = cards_root_of(&module);
        let preset = read_preset(&module, "chain-1");
        let untyped = card_store::load_current(&root, &preset.card_ids[0]).expect("读无类型卡");
        assert_eq!(
            untyped.slot_type,
            CardSlotType::Requirement,
            "缺 slot_type＝做法卡"
        );
        assert_eq!(untyped.body, "补上了正文");
        assert_eq!(untyped.use_when.as_deref(), Some("适用：需要判断时"));
        assert_eq!(untyped.avoid_when, None, "avoid_when 留空（字段缺省）");
        // 说法卡：旧触发描述不迁（use_when／avoid_when 字段缺省），正文原样。
        let posture = card_store::load_current(&root, &preset.card_ids[1]).expect("读说法卡");
        assert_eq!(posture.slot_type, CardSlotType::Posture);
        assert_eq!(posture.body, "嘴硬心软。");
        assert_eq!(posture.use_when, None);
        assert_eq!(posture.avoid_when, None);
        let raw_posture = fs::read_to_string(
            card_store::resolve_card_dir(&root, &preset.card_ids[1])
                .expect("定位")
                .join("current.json"),
        )
        .expect("读原始 current");
        assert!(!raw_posture.contains("use_when"), "说法卡不带适用情形字段");

        // 空正文旧写法照迁入历史，且可「回到这一版」原样恢复。
        let history = card_store::list_history(&root, &preset.card_ids[0]).expect("读历史");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].body, "", "旧合法空正文照迁");
        let restored =
            card_store::restore_card(&root, &preset.card_ids[0], 1).expect("回到空正文版");
        assert_eq!(restored.kind, SaveOutcomeKind::Restored);
        assert_eq!(restored.current.body, "", "空正文原样恢复");

        // 旧触发描述留在备份里（可回查）。
        let backup = module.join(outcome.backup_dir_name.as_deref().expect("备份目录名"));
        let backup_text = fs::read_to_string(backup.join(CHAINS_FILE_NAME)).expect("读备份");
        assert!(
            backup_text.contains("仅供选择的旧触发描述"),
            "说法卡旧触发描述留在备份"
        );
    }

    // ===== 判定期失败：损坏／超限（零痕迹） =====

    #[test]
    fn corrupt_or_oversized_legacy_rejected_without_any_change() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        fs::create_dir_all(&module).expect("建模块目录");
        let corrupt = "{不是 JSON";
        fs::write(module.join(CHAINS_FILE_NAME), corrupt).expect("写损坏主文件");

        let error = migrate_legacy_library(&module).expect_err("损坏拒绝");
        assert!(
            matches!(error, MigrationError::LegacyCorrupt),
            "错误形态：{error:?}"
        );
        assert!(
            error.to_string().contains("未做任何修改"),
            "文案明示零痕迹：{error}"
        );
        assert!(!marker_path(&module).exists(), "未写标记");
        assert!(!module.join(CARDS_DIR_NAME).exists(), "未建卡目录");
        assert!(!module.join(PRESETS_DIR_NAME).exists(), "未建预设目录");
        assert_eq!(
            fs::read_to_string(module.join(CHAINS_FILE_NAME)).unwrap(),
            corrupt,
            "主文件未动"
        );

        // 超限：有效 JSON 但体积超过 1 MiB 读取上限。
        let oversized = format!(
            "{{\"format_version\":2,\"chains\":[],\"pad\":\"{}\"}}",
            "x".repeat(1024 * 1024 + 64)
        );
        fs::write(module.join(CHAINS_FILE_NAME), &oversized).expect("写超限主文件");
        let error = migrate_legacy_library(&module).expect_err("超限拒绝");
        assert!(
            matches!(error, MigrationError::LegacyTooLarge { .. }),
            "错误形态：{error:?}"
        );
        assert!(!marker_path(&module).exists(), "未写标记");
        assert!(!module.join(CARDS_DIR_NAME).exists(), "未建卡目录");
    }

    // ===== 分支三：无标记而新布局非空＝状态冲突 =====

    #[test]
    fn mode_conflict_rejected_when_new_layout_nonempty_without_marker() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        let chain = legacy_chain(
            "chain-a",
            "情节探索",
            vec![legacy_version(
                "v1",
                1,
                1000,
                vec![legacy_card("k1", "探索", "适用：x", "正文")],
            )],
        );
        write_legacy(
            &module,
            &ChainLibrary {
                format_version: 2,
                chains: vec![chain],
                active: None,
            },
        );
        let old_bytes = fs::read(module.join(CHAINS_FILE_NAME)).expect("读旧主文件");
        // 疑似手动恢复：新布局已有内容且无迁移标记。
        fs::create_dir_all(module.join(CARDS_DIR_NAME).join("card-9-手工")).expect("建非空卡目录");

        let error = migrate_legacy_library(&module).expect_err("状态冲突拒绝");
        assert!(
            matches!(error, MigrationError::ModeConflict { .. }),
            "错误形态：{error:?}"
        );
        assert!(
            error.to_string().contains("未自动处理"),
            "文案明示不自动处理：{error}"
        );
        assert_eq!(
            fs::read(module.join(CHAINS_FILE_NAME)).unwrap(),
            old_bytes,
            "主文件未动"
        );
        assert!(!marker_path(&module).exists(), "未写标记");
        assert!(
            module.join(CARDS_DIR_NAME).join("card-9-手工").exists(),
            "既有新布局未被清理"
        );
    }

    // ===== 中断保护：标记＋v1/v2 → 清空重跑（确定性编号、源未动、备份已在） =====

    #[test]
    fn interrupted_migration_with_marker_wipes_new_layout_and_reruns() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        let chain = legacy_chain(
            "chain-a",
            "情节探索",
            vec![
                legacy_version(
                    "v1",
                    1,
                    1000,
                    vec![legacy_card("k1", "探索", "适用：旧", "旧正文")],
                ),
                legacy_version(
                    "v2",
                    2,
                    2000,
                    vec![legacy_card("k2", "探索", "适用：新", "新正文")],
                ),
            ],
        );
        write_legacy(
            &module,
            &ChainLibrary {
                format_version: 2,
                chains: vec![chain],
                active: Some(ActiveRef {
                    chain_id: "chain-a".to_string(),
                    version_id: "v2".to_string(),
                }),
            },
        );
        let old_bytes = fs::read(module.join(CHAINS_FILE_NAME)).expect("读旧主文件");

        let first = migrate_legacy_library(&module).expect("首次迁移");
        assert_eq!(first.cards, 1);
        let first_ids = read_preset(&module, "chain-a").card_ids;

        // 模拟中断：旧主文件回位（提交前一字不动）、标记在场、新布局残留。
        fs::write(module.join(CHAINS_FILE_NAME), &old_bytes).expect("旧主文件回位");
        write_marker(&module, at(500)).expect("写标记");

        let second = migrate_legacy_library(&module).expect("中断重跑");
        assert_eq!(second.status, MigrationStatus::Executed);
        assert_eq!(second.presets, first.presets);
        assert_eq!(second.cards, first.cards, "清空重做后计数一致");
        assert_eq!(second.history_entries, first.history_entries);
        let second_ids = read_preset(&module, "chain-a").card_ids;
        assert_eq!(
            second_ids, first_ids,
            "编号确定性：重跑从同一水位起（card-1 起）"
        );
        assert!(!marker_path(&module).exists(), "完成后标记已删");
        assert_eq!(
            tombstone_of(&module).format_version,
            TOMBSTONE_FORMAT_VERSION,
            "墓碑重新提交"
        );
        // 重跑再备份；同一秒内重跑会复用同名备份目录（秒级格式，内容同源覆盖无害）。
        let backups = backup_dirs_of(&module);
        assert!(!backups.is_empty(), "重跑后备份仍在位");
        assert!(
            backups.len() <= 2,
            "至多一份（同秒复用）或两份（跨秒）；实际 {backups:?}"
        );
    }

    // ===== 墓碑重入：AlreadyMigrated＋残留标记清理 =====

    #[test]
    fn already_migrated_tombstone_is_idempotent_and_leftover_marker_cleaned() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        let chain = legacy_chain(
            "chain-a",
            "情节探索",
            vec![legacy_version(
                "v1",
                1,
                1000,
                vec![legacy_card("k1", "探索", "适用：x", "正文")],
            )],
        );
        write_legacy(
            &module,
            &ChainLibrary {
                format_version: 2,
                chains: vec![chain],
                active: None,
            },
        );
        migrate_legacy_library(&module).expect("首次迁移");
        let tombstone_bytes = fs::read(module.join(CHAINS_FILE_NAME)).expect("读墓碑");
        let backups = backup_dirs_of(&module).len();

        let again = migrate_legacy_library(&module).expect("墓碑重入");
        assert_eq!(again.status, MigrationStatus::AlreadyMigrated);
        assert_eq!(
            fs::read(module.join(CHAINS_FILE_NAME)).unwrap(),
            tombstone_bytes,
            "墓碑未动"
        );
        assert_eq!(backup_dirs_of(&module).len(), backups, "不重复备份");

        // 提交后、删标记前中断：只删标记。
        write_marker(&module, at(500)).expect("写残留标记");
        let again = migrate_legacy_library(&module).expect("清理残留标记");
        assert_eq!(again.status, MigrationStatus::AlreadyMigrated);
        assert!(!marker_path(&module).exists(), "残留标记已删");
        assert_eq!(
            fs::read(module.join(CHAINS_FILE_NAME)).unwrap(),
            tombstone_bytes,
            "墓碑仍未动"
        );
    }

    // ===== 分支二：主文件不存在＝无可迁移（孤儿标记顺手清理） =====

    #[test]
    fn missing_chains_json_means_nothing_to_migrate() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        fs::create_dir_all(&module).expect("建模块目录");

        let outcome = migrate_legacy_library(&module).expect("空目录");
        assert_eq!(outcome.status, MigrationStatus::NothingToMigrate);
        assert!(
            !module.join(CHAINS_FILE_NAME).exists(),
            "不落墓碑（全新安装的墓碑归首次建库车道）"
        );
        assert!(!module.join(CARDS_DIR_NAME).exists(), "不建卡目录");
        assert!(!module.join(PRESETS_DIR_NAME).exists(), "不建预设目录");

        // 孤儿标记（无主文件）：顺手清理，仍无可迁移。
        write_marker(&module, at(100)).expect("写孤儿标记");
        let outcome = migrate_legacy_library(&module).expect("孤儿标记清理");
        assert_eq!(outcome.status, MigrationStatus::NothingToMigrate);
        assert!(!marker_path(&module).exists(), "孤儿标记已清理");
    }

    // ===== 过新格式拒绝 =====

    #[test]
    fn unsupported_future_format_rejected() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let module = base.path().join("making-module");
        fs::create_dir_all(&module).expect("建模块目录");
        let future = b"{\"format_version\":4,\"chains\":[]}";
        fs::write(module.join(CHAINS_FILE_NAME), future).expect("写过新主文件");

        let error = migrate_legacy_library(&module).expect_err("过新拒绝");
        assert!(
            matches!(
                error,
                MigrationError::UnsupportedFormat { format_version: 4 }
            ),
            "错误形态：{error:?}"
        );
        assert_eq!(
            fs::read(module.join(CHAINS_FILE_NAME)).unwrap(),
            future.to_vec(),
            "主文件未动"
        );
        assert!(!module.join(CARDS_DIR_NAME).exists(), "未建卡目录");
    }

    // ===== 迁移演练入口（主助手验收用；ignored，默认不跑） =====

    /// 递归复制目录树（演练把已复制的隔离旧库再复制进临时目录；源只读）。
    fn copy_tree(source: &Path, target: &Path) {
        fs::create_dir_all(target).expect("建演练目录");
        for entry in fs::read_dir(source).expect("读源目录") {
            let entry = entry.expect("源条目");
            let to = target.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &to);
            } else {
                fs::copy(entry.path(), &to).expect("复制文件");
            }
        }
    }

    /// 目录树指纹（文件数＋非密码学指纹；仅供演练比对，不打印任何内容）。
    /// 按**相对路径**＋字节计算——源与副本绝对路径不同但指纹可比。
    fn fingerprint_tree(root: &Path) -> (usize, u64) {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::Hasher;
        let mut paths: Vec<PathBuf> = Vec::new();
        fn collect(path: &Path, paths: &mut Vec<PathBuf>) {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.filter_map(|e| e.ok()) {
                    let p = entry.path();
                    if p.is_dir() {
                        collect(&p, paths);
                    } else {
                        paths.push(p);
                    }
                }
            }
        }
        collect(root, &mut paths);
        paths.sort();
        let mut hasher = DefaultHasher::new();
        for path in &paths {
            let relative = path.strip_prefix(root).unwrap_or(path);
            hasher.write(relative.as_os_str().as_encoded_bytes());
            if let Ok(bytes) = fs::read(path) {
                hasher.write(&bytes);
            }
        }
        (paths.len(), hasher.finish())
    }

    /// 应用标识符（取自 tauri.conf.json，避免硬编码漂移；仅演练拒真用）。
    fn app_identifier() -> String {
        let config_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json");
        let text = fs::read_to_string(&config_path).expect("读 tauri.conf.json");
        let value: serde_json::Value = serde_json::from_str(&text).expect("解析 tauri.conf.json");
        value["identifier"]
            .as_str()
            .expect("identifier 字段")
            .to_string()
    }

    /// 演练入口：`NEXT_STORY_MIGRATION_DRILL_SOURCE` 指向**已复制的**隔离旧库根
    /// （含 `chains.json` 的 making-module 目录副本）。运行方式：
    /// `cargo test --manifest-path src-tauri/Cargo.toml --lib migration_drill -- --ignored --nocapture`。
    /// 只在临时演练目录执行（先整树复制、源只读并前后比对指纹）；位于本应用
    /// 真实数据目录（按 tauri.conf.json 标识符解析 %APPDATA%／%LOCALAPPDATA%
    /// 下的应用目录）内的路径视为真实根，一律拒绝。
    /// 输出只含计数与指纹（DefaultHasher 非密码学指纹，仅供比对），不含内容。
    #[test]
    #[ignore = "迁移演练入口：设 NEXT_STORY_MIGRATION_DRILL_SOURCE=<已复制的隔离旧库根> 后单独运行；只在临时目录演练、拒绝真实根"]
    fn migration_drill_on_isolated_copy_reports_counts_and_fingerprints_only() {
        let source = std::env::var_os("NEXT_STORY_MIGRATION_DRILL_SOURCE").unwrap_or_else(|| {
            panic!("未设置 NEXT_STORY_MIGRATION_DRILL_SOURCE：请指向已复制的隔离旧库根（含 chains.json 的 making-module 目录副本），不要指向真实应用数据目录")
        });
        let source = PathBuf::from(source);
        assert!(
            source.is_dir(),
            "指定的隔离旧库根必须是目录：{}",
            source.display()
        );
        assert!(
            source.join(CHAINS_FILE_NAME).is_file(),
            "隔离旧库根须含 chains.json：{}",
            source.display()
        );
        // 拒绝真实根：位于本应用真实数据目录内的路径一律拒绝（标识符取自
        // tauri.conf.json，避免硬编码漂移）。
        let identifier = app_identifier();
        for base_var in ["APPDATA", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(base_var) {
                let real_root = Path::new(&base).join(&identifier);
                let canonical = fs::canonicalize(&source).unwrap_or_else(|_| source.clone());
                let canonical_root = fs::canonicalize(&real_root).unwrap_or(real_root);
                assert!(
                    !canonical.starts_with(&canonical_root),
                    "拒绝在真实应用数据目录上演练（{base_var} 下的 {identifier} 视为真实根）：{}",
                    canonical.display()
                );
            }
        }

        // 源指纹（演练前后各算一次，证明源只读）。
        let source_before = fingerprint_tree(&source);
        let (source_files, source_fingerprint) = source_before;

        // 复制进临时演练目录，全程只写副本。
        let drill = tempfile::tempdir().expect("创建临时演练目录");
        let module = drill.path().join("making-module");
        copy_tree(&source, &module);
        let copy_before = fingerprint_tree(&module);
        assert_eq!(copy_before, source_before, "副本与源一致（复制无损）");

        let outcome = migrate_legacy_library(&module).expect("迁移演练执行");
        let cards_fingerprint = fingerprint_tree(&module.join(CARDS_DIR_NAME));
        let presets_fingerprint = fingerprint_tree(&module.join(PRESETS_DIR_NAME));
        let old_records_fingerprint = fingerprint_tree(&module.join("conversations"));
        let trials_fingerprint = fingerprint_tree(&module.join("trials"));

        // 只报计数与指纹（不含内容）。
        println!("== 迁移演练（只报计数与指纹；DefaultHasher 为非密码学指纹）==");
        println!("源（只读）：文件数 {source_files}，指纹 {source_fingerprint:016x}");
        println!(
            "结果：{:?}，预设 {}，卡 {}，历史条目 {}，备份目录 {}",
            outcome.status,
            outcome.presets,
            outcome.cards,
            outcome.history_entries,
            outcome.backup_dir_name.as_deref().unwrap_or("（无）"),
        );
        println!(
            "迁移后 cards/：文件数 {}，指纹 {:016x}",
            cards_fingerprint.0, cards_fingerprint.1
        );
        println!(
            "迁移后 presets/：文件数 {}，指纹 {:016x}",
            presets_fingerprint.0, presets_fingerprint.1
        );
        println!(
            "旧记录 conversations/：文件数 {}，指纹 {:016x}；trials/：文件数 {}，指纹 {:016x}",
            old_records_fingerprint.0,
            old_records_fingerprint.1,
            trials_fingerprint.0,
            trials_fingerprint.1
        );

        // 验收断言（计数与实物形态，不看内容）。
        assert_eq!(
            tombstone_of(&module).format_version,
            TOMBSTONE_FORMAT_VERSION,
            "墓碑在位"
        );
        let backup = module.join(outcome.backup_dir_name.as_deref().expect("备份目录名"));
        assert!(backup.join(CHAINS_FILE_NAME).is_file(), "备份在位");
        assert!(backup.join(REPORT_FILE_NAME).is_file(), "report.json 在位");
        assert!(!marker_path(&module).exists(), "标记已删");
        // 旧记录原样（目录指纹与源一致）。
        assert_eq!(
            old_records_fingerprint,
            fingerprint_tree(&source.join("conversations")),
            "conversations/ 与源逐字节一致"
        );
        assert_eq!(
            trials_fingerprint,
            fingerprint_tree(&source.join("trials")),
            "trials/ 与源逐字节一致"
        );

        // 可重复：重入幂等（AlreadyMigrated，不重复备份）。
        let backups = backup_dirs_of(&module).len();
        let again = migrate_legacy_library(&module).expect("演练重入");
        assert_eq!(again.status, MigrationStatus::AlreadyMigrated);
        assert_eq!(backup_dirs_of(&module).len(), backups, "不重复备份");
        // 源只读：指纹不变。
        assert_eq!(
            fingerprint_tree(&source),
            source_before,
            "演练全程未写源目录"
        );
    }
}
