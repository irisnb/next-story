//! 独立卡片存储原语（rework-prompt-engine-cards 阶段二首批 2.1–2.4，design D2/D3）。
//!
//! 本模块是**无状态**的路径驱动实现：所有函数接受 `cards/` 根目录，不持有全局
//! 单例、不解析应用数据目录、不接库锁、不接自动迁移（现有公开命令本车道不切换）。
//! 后续集成接口（本车道不实现）：
//! - `ChainLibraryStore` 在库锁内调用本模块（锁范围扩到 `making-module/` 全树），
//!   传入 `making-module/cards/` 路径；
//! - 迁移车道（D5）以 `action = migrate` 写入首批历史条目；
//! - 删除车道（D10）整卡删除即移除卡文件夹（编号因高水位持久化永不复用）；
//! - `card_*` 命令族与现有 `chain_*` 命令的切换属后续任务。
//!
//! 契约（D2/D3）：
//! - `cards/<card_id>-<安全化卡名>/current.json`：当前原文（固定文本，非指针）；
//! - `cards/<card_id>-…/history/<六位序号>.json`：被替换写法的完整快照，只增不减；
//! - `card-<n>` 编号全局唯一、永不复用（高水位持久化于 `cards/.card-seq`，辅以
//!   文件夹名扫描兜底）；
//! - 保存原语：幂等检查（逐字一致不产生空历史）→ 历史先行（原子写）→ 当前原子
//!   替换；首次保存只写 `current.json`；回到＝同一原语（`action = restore`）；
//! - 文件夹改名随保存尽力而为：失败不阻断、不报错，保留旧名待下次保存重试；
//! - 单文件读写 1 MiB 有界，超限明确报错、不静默截断。

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

// ========== 常量 ==========

/// 单个卡数据文件（current.json／历史条目）的读写大小上限（1 MiB，对齐
/// chains.json／试问证据口径）：超出明确报错，不静默截断、不无界读入内存。
pub const MAX_CARD_FILE_BYTES: u64 = 1024 * 1024;

/// 卡编号前缀（`card-<n>`；前缀天然避开 Windows 保留设备名 CON／PRN 等）。
const CARD_ID_PREFIX: &str = "card";

/// 卡名段安全化后的最大字符数（design D2）。
const CARD_NAME_SEGMENT_MAX_CHARS: usize = 60;

/// 卡文件夹整路径字符预算（design D2：≤240；为文件夹内 `current.json` 与
/// `history/000001.json` 留出尾部余量）。
const CARD_FOLDER_PATH_BUDGET_CHARS: usize = 240;

/// 卡文件夹内的当前原文文件名。
const CURRENT_FILE_NAME: &str = "current.json";

/// 卡文件夹内的历史版本子目录名。
const HISTORY_DIR_NAME: &str = "history";

/// 卡编号高水位文件（`cards/.card-seq`，内容＝已分配的最大编号）：编号永不
/// 复用的持久依据；丢失时由文件夹名扫描兜底（恢复到不低于现存编号）。
const CARD_SEQ_FILE_NAME: &str = ".card-seq";

// ========== 数据形状（design D2 的 serde 契约） ==========

/// 卡类别（serde 值沿用既有 `slot_type` 契约：`posture`｜`requirement`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardSlotType {
    /// 说法卡（每轮都用）。
    #[serde(rename = "posture")]
    Posture,
    /// 做法卡（遇到才用）。
    #[serde(rename = "requirement")]
    Requirement,
}

/// 历史条目的写入动作（design D2：`save`｜`restore`｜`migrate`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardHistoryAction {
    /// 用户确认保存的替换。
    #[serde(rename = "save")]
    Save,
    /// 「回到这一版」的替换。
    #[serde(rename = "restore")]
    Restore,
    /// 旧库一次性迁移折算的既有写法。
    #[serde(rename = "migrate")]
    Migrate,
}

/// 待写入的卡内容（当前原文与历史快照共用的文本五元组；内容校验属集成车道）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardContent {
    pub slot_type: CardSlotType,
    pub name: String,
    pub body: String,
    /// 做法卡适用情形（说法卡为 `None`，序列化时省略字段）。
    pub use_when: Option<String>,
    /// 做法卡不适用情形（说法卡为 `None`，序列化时省略字段）。
    pub avoid_when: Option<String>,
}

/// `current.json` 的形状：当前原文是**固定文本**，不指向任何历史条目。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardCurrent {
    pub id: String,
    pub slot_type: CardSlotType,
    pub name: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_when: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avoid_when: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl CardCurrent {
    /// 从内容构造当前原文（`created_at`／`updated_at` 由调用方给定）。
    pub(super) fn from_content(
        id: &str,
        content: &CardContent,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    ) -> Self {
        CardCurrent {
            id: id.to_string(),
            slot_type: content.slot_type,
            name: content.name.clone(),
            body: content.body.clone(),
            use_when: content.use_when.clone(),
            avoid_when: content.avoid_when.clone(),
            created_at,
            updated_at,
        }
    }

    /// 取可比内容五元组（幂等检查／基线比对用；不含时间戳）。
    pub fn content(&self) -> CardContent {
        CardContent {
            slot_type: self.slot_type,
            name: self.name.clone(),
            body: self.body.clone(),
            use_when: self.use_when.clone(),
            avoid_when: self.avoid_when.clone(),
        }
    }
}

/// `history/<六位序号>.json` 的形状：被替换那一刻的完整原文快照，不可变、只增不减。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CardHistoryEntry {
    pub seq: u64,
    pub saved_at: DateTime<Utc>,
    pub action: CardHistoryAction,
    pub slot_type: CardSlotType,
    pub name: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_when: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avoid_when: Option<String>,
}

// ========== 错误（中文文案，静默失败禁止） ==========

/// 卡片存储错误：全部如实上报，不做静默修复或截断。
#[derive(Debug)]
pub enum CardStoreError {
    /// 读取失败（IO）。
    Read(String),
    /// 写入失败（建目录、临时文件、原子替换等）。
    Write(String),
    /// 数据文件损坏（不是有效的卡数据 JSON）：明确报错，不用空数据覆盖。
    Corrupt { file: String },
    /// 数据文件超过 1 MiB 读写上限。
    TooLarge { file: String, actual_bytes: u64 },
    /// 指定的卡不存在（可能已被删除，或首次保存中断只留下文件夹残壳）。
    CardNotFound { card_id: String },
    /// 指定的历史版本不存在于该卡。
    HistoryNotFound { card_id: String, seq: u64 },
    /// 同一卡编号出现两个卡文件夹（改名极端残留）：明确报错并指引修复。
    AmbiguousCardDir { card_id: String, dirs: Vec<String> },
}

impl std::fmt::Display for CardStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CardStoreError::Read(msg) => write!(f, "读取卡片数据失败: {msg}"),
            CardStoreError::Write(msg) => write!(f, "卡片写入失败: {msg}"),
            CardStoreError::Corrupt { file } => {
                write!(
                    f,
                    "卡片数据文件损坏（{file} 不是有效的卡片数据），未做任何修改"
                )
            }
            CardStoreError::TooLarge { file, actual_bytes } => write!(
                f,
                "卡片数据文件超过 1 MiB 读写上限（{file} 当前 {actual_bytes} 字节），未做任何修改"
            ),
            CardStoreError::CardNotFound { card_id } => {
                write!(f, "卡片不存在或已被删除: {card_id}")
            }
            CardStoreError::HistoryNotFound { card_id, seq } => {
                write!(f, "卡片 {card_id} 下不存在历史版本 {seq}")
            }
            CardStoreError::AmbiguousCardDir { card_id, dirs } => write!(
                f,
                "同一卡片编号出现多个文件夹（{card_id}：{}），请以 current.json 为准保留其一：\
                 复制一份留底后删除多余文件夹，再重试操作",
                dirs.join("、")
            ),
        }
    }
}

impl std::error::Error for CardStoreError {}

// ========== 保存结果 ==========

/// 保存原语的落点（幂等路径同样返回当前原文，供上层如实回显）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcomeKind {
    /// 首次保存：分配编号，只写了 `current.json`（无旧原文可入历史）。
    Created,
    /// 替换保存：旧写法已入历史，当前原文已原子替换。
    Saved,
    /// 「回到这一版」：同一原语、`action = restore`。
    Restored,
    /// 幂等：与当前原文逐字一致，不写历史、不换当前。
    Idempotent,
}

/// 保存／回到的统一结果。
#[derive(Debug, Clone)]
pub struct SaveOutcome {
    pub card_id: String,
    pub kind: SaveOutcomeKind,
    pub current: CardCurrent,
}

// ========== 编号与命名（design D2） ==========

/// 生成下一张卡的稳定编号（`card-<n>`，全局唯一、**永不复用**）：
/// 高水位＝max（持久化 `.card-seq`，现存卡文件夹编号扫描），分配即原子落盘；
/// 崩溃只烧号（留空号），绝不回头复用已删除卡的编号。
pub fn next_card_id(cards_root: &Path) -> Result<String, CardStoreError> {
    reserve_card_id(cards_root, 0)
}

pub(super) fn reserve_card_id(cards_root: &Path, floor: u64) -> Result<String, CardStoreError> {
    fs::create_dir_all(cards_root).map_err(|e| CardStoreError::Write(e.to_string()))?;
    // 高水位＝max（现存卡文件夹编号扫描，.card-seq 持久值）；分配即原子落盘。
    let high_water = max_scanned_card_number(cards_root)?.max(read_card_seq(cards_root)?);
    let next = high_water
        .max(floor)
        .checked_add(1)
        .ok_or_else(|| CardStoreError::Write("卡编号已用尽".into()))?;
    write_card_seq(cards_root, next)?;
    Ok(format!("{CARD_ID_PREFIX}-{next}"))
}

/// Windows 安全化卡名段（design D2）：剔除路径非法字符（`<>:"/\\|?*` 与控制
/// 字符）、折叠连续空白、剥除首尾空格与句点、截断到 60 字符（截断后再剥尾部
/// 空格与句点）；安全化后为空＝卡文件夹名只余编号段。
pub fn sanitize_card_name_segment(name: &str) -> String {
    let illegal = |c: char| {
        matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
    };
    // 1) 剔除路径非法字符与控制字符。
    let cleaned: String = name.chars().filter(|c| !illegal(*c)).collect();
    // 2) 折叠连续空白（任意空白串折叠为单个空格）。
    let mut collapsed = String::with_capacity(cleaned.len());
    let mut in_whitespace = false;
    for c in cleaned.chars() {
        if c.is_whitespace() {
            if !in_whitespace {
                collapsed.push(' ');
                in_whitespace = true;
            }
        } else {
            collapsed.push(c);
            in_whitespace = false;
        }
    }
    // 3) 剥除首尾空格与句点；4) 截断到 60 字符后再剥尾部空格与句点（防禁用尾缀）。
    let trimmed = collapsed.trim_matches([' ', '.']);
    let truncated: String = trimmed.chars().take(CARD_NAME_SEGMENT_MAX_CHARS).collect();
    truncated.trim_end_matches([' ', '.']).to_string()
}

/// 卡文件夹名＝`<card_id>-<安全化卡名>`（安全化后为空则仅 `<card_id>`），
/// 并满足整路径 ≤240 字符预算（超预算时进一步截断卡名段；根路径本身超预算
/// 时退回仅编号——尽力而为，交由上层用更短根路径）。
pub fn card_folder_name(cards_root: &Path, card_id: &str, name: &str) -> String {
    let segment = sanitize_card_name_segment(name);
    if segment.is_empty() {
        return card_id.to_string();
    }
    let candidate = format!("{card_id}-{segment}");
    // 整路径（根路径＋分隔符＋文件夹名）≤240 字符；根本身超预算时尽力而为退回仅编号。
    let root_chars = cards_root.to_string_lossy().chars().count();
    let budget = CARD_FOLDER_PATH_BUDGET_CHARS.saturating_sub(root_chars + 1);
    if candidate.chars().count() <= budget {
        return candidate;
    }
    let id_chars = card_id.chars().count();
    let segment_budget = budget.saturating_sub(id_chars + 1);
    if segment_budget == 0 {
        return card_id.to_string();
    }
    let shrunk: String = segment.chars().take(segment_budget).collect();
    let shrunk = shrunk.trim_end_matches([' ', '.']).to_string();
    if shrunk.is_empty() {
        card_id.to_string()
    } else {
        format!("{card_id}-{shrunk}")
    }
}

// ========== 读取（design D2：按编号解析，current.json 校验身份） ==========

/// 按 `card_id` 定位卡文件夹（D2）：前缀匹配（等于 `<card_id>` 或以
/// `<card_id>-` 开头）＋读取 `current.json` 校验 `id` 一致；同一编号出现两个
/// 文件夹＝`AmbiguousCardDir` 明确报错；找不到（或首存崩溃残壳）＝`CardNotFound`。
pub fn resolve_card_dir(cards_root: &Path, card_id: &str) -> Result<PathBuf, CardStoreError> {
    open_card(cards_root, card_id).map(|(dir, _)| dir)
}

/// 列出卡片库全部卡的当前原文（按编号数值升序；卡片库视图用）。
/// 损坏卡如实报错（不静默隐藏）；首存崩溃残壳（无 current.json 的文件夹）
/// 跳过不计；同一编号出现两个可读文件夹＝冲突明确报错。
pub fn list_cards(cards_root: &Path) -> Result<Vec<CardCurrent>, CardStoreError> {
    scan_cards(cards_root, false)
}

pub(super) fn check_cards(cards_root: &Path) -> Result<Vec<CardCurrent>, CardStoreError> {
    scan_cards(cards_root, true)
}

// Only an absent path counts as missing. A failed stat, link or wrong file type
// must not make the startup check remove references to unreadable data.
pub(super) fn storage_path_exists(path: &Path, directory: bool) -> std::io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if (directory && meta.is_dir()) || (!directory && meta.is_file()) => Ok(true),
        Ok(_) => Err(std::io::Error::other(format!(
            "存储路径类型错误：{}",
            path.display()
        ))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn scan_cards(cards_root: &Path, check_history: bool) -> Result<Vec<CardCurrent>, CardStoreError> {
    let read_err = |e: std::io::Error| CardStoreError::Read(e.to_string());
    if !storage_path_exists(cards_root, true).map_err(read_err)? {
        return Ok(Vec::new());
    }
    let mut folders = std::collections::HashMap::new();
    let mut cards: Vec<CardCurrent> = Vec::new();
    for entry in fs::read_dir(cards_root).map_err(|e| CardStoreError::Read(e.to_string()))? {
        let entry = entry.map_err(|e| CardStoreError::Read(e.to_string()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let id = name.splitn(3, '-').take(2).collect::<Vec<_>>().join("-");
        if !is_valid_card_id(&id) {
            if entry.file_type().map_err(read_err)?.is_dir()
                && current_file_in(&entry.path())
                    .try_exists()
                    .map_err(read_err)?
            {
                return Err(CardStoreError::Corrupt {
                    file: entry.path().display().to_string(),
                });
            }
            continue;
        }
        storage_path_exists(&entry.path(), true).map_err(read_err)?;
        if let Some(previous) = folders.insert(id.clone(), name.clone()) {
            return Err(CardStoreError::AmbiguousCardDir {
                card_id: id,
                dirs: vec![previous, name],
            });
        }
        let path = current_file_in(&entry.path());
        if !storage_path_exists(&path, false).map_err(read_err)? {
            continue; // 首存崩溃残壳：尚不是一张卡，自检车道负责清理。
        }
        let current = read_current_in(&entry.path(), &id)?;
        if check_history {
            read_history_dir(&entry.path())?;
        }
        cards.push(current);
    }
    // 按编号数值升序（card-2 先于 card-10；卡名以 current.json 为准不参与排序）。
    cards.sort_by_key(|current| card_number_of(&current.id));
    Ok(cards)
}

/// `card-<n>` → n（非法形状回退 u64::MAX，排序稳定即可）。
fn card_number_of(card_id: &str) -> u64 {
    card_id
        .strip_prefix("card-")
        .and_then(|rest| rest.parse::<u64>().ok())
        .unwrap_or(u64::MAX)
}

/// 读取卡的当前原文（固定文本；卡名以 `current.json` 为准，不解析文件夹名）。
pub fn load_current(cards_root: &Path, card_id: &str) -> Result<CardCurrent, CardStoreError> {
    open_card(cards_root, card_id).map(|(_, current)| current)
}

/// 列出卡的历史条目（按 `seq` 升序）；无历史＝空表。历史文件名非纯数字的
/// 残留（如崩溃遗留的临时文件）跳过不计。
pub fn list_history(
    cards_root: &Path,
    card_id: &str,
) -> Result<Vec<CardHistoryEntry>, CardStoreError> {
    let (dir, _current) = open_card(cards_root, card_id)?;
    read_history_dir(&dir)
}

fn read_history_dir(dir: &Path) -> Result<Vec<CardHistoryEntry>, CardStoreError> {
    let history_dir = history_dir_in(dir);
    if !storage_path_exists(&history_dir, true).map_err(|e| CardStoreError::Read(e.to_string()))? {
        return Ok(Vec::new());
    }
    let mut entries: Vec<CardHistoryEntry> = Vec::new();
    for entry in fs::read_dir(&history_dir).map_err(|e| CardStoreError::Read(e.to_string()))? {
        let entry = entry.map_err(|e| CardStoreError::Read(e.to_string()))?;
        let path = entry.path();
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if !file_name.ends_with(".json") {
            continue; // 崩溃遗留的临时文件（无 .json 后缀）跳过不计。
        }
        if file_name.trim_end_matches(".json").parse::<u64>().is_err() {
            continue; // 非数字名的残渣跳过，不让残渣阻断历史列表。
        }
        storage_path_exists(&path, false).map_err(|e| CardStoreError::Read(e.to_string()))?;
        let text = read_card_file_bounded(&path)?;
        let parsed: CardHistoryEntry =
            serde_json::from_str(&text).map_err(|_| CardStoreError::Corrupt {
                file: file_name.to_string(),
            })?;
        if file_name != format!("{:06}.json", parsed.seq) {
            return Err(CardStoreError::Corrupt {
                file: path.display().to_string(),
            });
        }
        entries.push(parsed);
    }
    entries.sort_by_key(|entry| entry.seq);
    Ok(entries)
}

// ========== 保存原语（design D3：幂等→历史先行→当前原子替换） ==========

/// 保存原语（D3）：
/// - `card_id = None`（首次保存）：分配稳定编号，只写 `current.json`；
/// - 既有卡：与当前原文逐字一致→幂等返回（不写历史不换当前）；否则先把旧
///   原文完整快照原子写入 `history/<下一序号>.json`，再原子替换 `current.json`；
/// - 落盘后锁内尽力改文件夹名（卡名随保存变更时）：失败不回滚、不报错、
///   不阻断保存，保留旧名待下次保存重试（D2/D3）。
pub fn save_card(
    cards_root: &Path,
    card_id: Option<&str>,
    content: &CardContent,
) -> Result<SaveOutcome, CardStoreError> {
    match card_id {
        None => {
            // 首次保存（D3）：无旧原文可入历史，只写 current.json；编号分配即落盘。
            let id = next_card_id(cards_root)?;
            let now = Utc::now();
            let current = CardCurrent::from_content(&id, content, now, now);
            // 序列化与大小检查先于建文件夹：超限拒绝时不留任何残壳（烧号属预期，
            // 永不复用容忍空号）。
            let json = serialize_current(&current)?;
            ensure_json_writable(&json)?;
            let dir = cards_root.join(card_folder_name(cards_root, &id, &content.name));
            fs::create_dir_all(&dir).map_err(|e| CardStoreError::Write(e.to_string()))?;
            write_card_file_atomic(&dir, CURRENT_FILE_NAME, json.as_bytes())?;
            Ok(SaveOutcome {
                card_id: id,
                kind: SaveOutcomeKind::Created,
                current,
            })
        }
        Some(id) => {
            let (dir, old) = open_card(cards_root, id)?;
            // 幂等（D3）：与当前原文逐字一致→不写历史、不换当前（不产生空历史条目）。
            if old.content() == *content {
                try_rename_folder(cards_root, id, &dir, &content.name);
                return Ok(SaveOutcome {
                    card_id: id.to_string(),
                    kind: SaveOutcomeKind::Idempotent,
                    current: old,
                });
            }
            // 新原文先序列化并过大小检查：超限拒绝时零痕迹（不建历史、不换当前）。
            let now = Utc::now();
            let updated = CardCurrent::from_content(id, content, old.created_at, now);
            let json = serialize_current(&updated)?;
            ensure_json_writable(&json)?;
            // 历史先行（D3）：旧原文完整快照原子入历史，再原子替换当前原文。
            append_history(&dir, &old, CardHistoryAction::Save, now)?;
            write_card_file_atomic(&dir, CURRENT_FILE_NAME, json.as_bytes())?;
            // 落盘后尽力改文件夹名（失败不回滚、不报错、不阻断，下次保存重试）。
            try_rename_folder(cards_root, id, &dir, &content.name);
            Ok(SaveOutcome {
                card_id: id.to_string(),
                kind: SaveOutcomeKind::Saved,
                current: updated,
            })
        }
    }
}

/// 「回到这一版」（D3）＝同一原语、`action = restore`：把指定历史条目的写法
/// 复制进当前原文；被替换写法先入历史（每次保存留一条、回到也记一条，什么
/// 都不丢）；与当前逐字一致＝幂等不写。
pub fn restore_card(
    cards_root: &Path,
    card_id: &str,
    seq: u64,
) -> Result<SaveOutcome, CardStoreError> {
    let (dir, old) = open_card(cards_root, card_id)?;
    let entry = read_history_entry(&dir, card_id, seq)?;
    let target = CardContent {
        slot_type: entry.slot_type,
        name: entry.name,
        body: entry.body,
        use_when: entry.use_when,
        avoid_when: entry.avoid_when,
    };
    // 幂等（D3）：所选历史写法与当前一致→不写历史、不换当前。
    if old.content() == target {
        try_rename_folder(cards_root, card_id, &dir, &target.name);
        return Ok(SaveOutcome {
            card_id: card_id.to_string(),
            kind: SaveOutcomeKind::Idempotent,
            current: old,
        });
    }
    // 回到＝同一原语、action=restore：被替换写法先入历史（回到也记一条，什么都不丢）。
    let now = Utc::now();
    let updated = CardCurrent::from_content(card_id, &target, old.created_at, now);
    let json = serialize_current(&updated)?;
    ensure_json_writable(&json)?;
    append_history(&dir, &old, CardHistoryAction::Restore, now)?;
    write_card_file_atomic(&dir, CURRENT_FILE_NAME, json.as_bytes())?;
    try_rename_folder(cards_root, card_id, &dir, &target.name);
    Ok(SaveOutcome {
        card_id: card_id.to_string(),
        kind: SaveOutcomeKind::Restored,
        current: updated,
    })
}

/// 迁移建卡（design D5 步骤 4/5 的最小公共入口，迁移车道专用）：分配新稳定
/// 编号并写入当前原文（`created_at`／`updated_at`＝来源版本时间，原样保真），
/// 再按时间升序注入 `action = migrate` 的历史条目（折算历史与正常历史同权、
/// 可「回到这一版」）；日常保存／回到仍走 `save_card`／`restore_card`。
/// 卡文件夹按 D2 命名；单文件 1 MiB 上限逐文件照常把关。
pub fn migrate_card(
    cards_root: &Path,
    current: &CardContent,
    origin_time: DateTime<Utc>,
    prior_versions: &[(DateTime<Utc>, CardContent)],
) -> Result<String, CardStoreError> {
    let id = next_card_id(cards_root)?;
    let card_current = CardCurrent::from_content(&id, current, origin_time, origin_time);
    let json = serialize_current(&card_current)?;
    ensure_json_writable(&json)?;
    let dir = cards_root.join(card_folder_name(cards_root, &id, &current.name));
    fs::create_dir_all(&dir).map_err(|e| CardStoreError::Write(e.to_string()))?;
    write_card_file_atomic(&dir, CURRENT_FILE_NAME, json.as_bytes())?;
    for (saved_at, content) in prior_versions {
        append_history_content(&dir, content, CardHistoryAction::Migrate, *saved_at)?;
    }
    Ok(id)
}

// ========== 模块内私有原语（测试可直接使用） ==========

/// 卡文件夹 → `current.json` 路径。
fn current_file_in(card_dir: &Path) -> PathBuf {
    card_dir.join(CURRENT_FILE_NAME)
}

/// 卡文件夹 → 历史版本目录路径。
fn history_dir_in(card_dir: &Path) -> PathBuf {
    card_dir.join(HISTORY_DIR_NAME)
}

/// 卡文件夹 → 指定序号的历史条目文件路径（文件名＝六位零填充序号）。
fn history_file_in(card_dir: &Path, seq: u64) -> PathBuf {
    history_dir_in(card_dir).join(format!("{seq:06}.json"))
}

/// 定位＋读取＋校验（单次读取）：返回（卡文件夹路径，当前原文）。
fn open_card(cards_root: &Path, card_id: &str) -> Result<(PathBuf, CardCurrent), CardStoreError> {
    if !is_valid_card_id(card_id) {
        // 形状校验（card-<纯数字>）既防路径拼接注入，也把畸形请求归入「卡不存在」。
        return Err(CardStoreError::CardNotFound {
            card_id: card_id.to_string(),
        });
    }
    // 前缀匹配（等于 <card_id> 或以 <card_id>- 开头）；尾随连字符保证
    // card-17-… 不会误匹配 card-170-…。
    let prefix = format!("{card_id}-");
    let mut matches: Vec<PathBuf> = Vec::new();
    if cards_root.is_dir() {
        for entry in fs::read_dir(cards_root).map_err(|e| CardStoreError::Read(e.to_string()))? {
            let entry = entry.map_err(|e| CardStoreError::Read(e.to_string()))?;
            if !entry.path().is_dir() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == card_id || name.starts_with(&prefix) {
                matches.push(entry.path());
            }
        }
    }
    match matches.len() {
        0 => Err(CardStoreError::CardNotFound {
            card_id: card_id.to_string(),
        }),
        1 => {
            let dir = matches.pop().expect("恰一个匹配");
            let current = read_current_in(&dir, card_id)?;
            Ok((dir, current))
        }
        _ => Err(CardStoreError::AmbiguousCardDir {
            card_id: card_id.to_string(),
            dirs: matches
                .iter()
                .filter_map(|dir| dir.file_name().map(|n| n.to_string_lossy().to_string()))
                .collect(),
        }),
    }
}

/// 在已定位的卡文件夹内读取并校验 `current.json`（id 与请求一致才算这张卡）。
fn read_current_in(card_dir: &Path, card_id: &str) -> Result<CardCurrent, CardStoreError> {
    let path = current_file_in(card_dir);
    if !path.is_file() {
        // 首存崩溃残壳（文件夹在、current 缺失）＝如实「不存在」，静默重建禁止。
        return Err(CardStoreError::CardNotFound {
            card_id: card_id.to_string(),
        });
    }
    let text = read_card_file_bounded(&path)?;
    let current: CardCurrent =
        serde_json::from_str(&text).map_err(|_| CardStoreError::Corrupt {
            file: CURRENT_FILE_NAME.to_string(),
        })?;
    if current.id != card_id {
        return Err(CardStoreError::Corrupt {
            file: CURRENT_FILE_NAME.to_string(),
        });
    }
    Ok(current)
}

/// 读取指定序号的历史条目。
fn read_history_entry(
    card_dir: &Path,
    card_id: &str,
    seq: u64,
) -> Result<CardHistoryEntry, CardStoreError> {
    let path = history_file_in(card_dir, seq);
    if !path.is_file() {
        return Err(CardStoreError::HistoryNotFound {
            card_id: card_id.to_string(),
            seq,
        });
    }
    let text = read_card_file_bounded(&path)?;
    serde_json::from_str(&text).map_err(|_| CardStoreError::Corrupt {
        file: format!("{seq:06}.json"),
    })
}

/// 追加一条历史（历史先行：被替换写法的完整快照，原子写）。
fn append_history(
    card_dir: &Path,
    replaced: &CardCurrent,
    action: CardHistoryAction,
    saved_at: DateTime<Utc>,
) -> Result<(), CardStoreError> {
    append_history_content(card_dir, &replaced.content(), action, saved_at)
}

/// 按内容追加历史条目（保存／回到／迁移共用的历史原语；序号＝现存最大＋1）。
fn append_history_content(
    card_dir: &Path,
    content: &CardContent,
    action: CardHistoryAction,
    saved_at: DateTime<Utc>,
) -> Result<(), CardStoreError> {
    let history_dir = history_dir_in(card_dir);
    fs::create_dir_all(&history_dir).map_err(|e| CardStoreError::Write(e.to_string()))?;
    let seq = next_seq_in(card_dir)?;
    let entry = CardHistoryEntry {
        seq,
        saved_at,
        action,
        slot_type: content.slot_type,
        name: content.name.clone(),
        body: content.body.clone(),
        use_when: content.use_when.clone(),
        avoid_when: content.avoid_when.clone(),
    };
    let json =
        serde_json::to_string_pretty(&entry).map_err(|e| CardStoreError::Write(e.to_string()))?;
    write_card_file_atomic(&history_dir, &format!("{seq:06}.json"), json.as_bytes())
}

/// 序列化当前原文（pretty JSON，与 chains.json／既有档案同风格）。
fn serialize_current(current: &CardCurrent) -> Result<String, CardStoreError> {
    serde_json::to_string_pretty(current).map_err(|e| CardStoreError::Write(e.to_string()))
}

/// 序列化结果过 1 MiB 写上限（超限＝拒绝写入且零痕迹）。
fn ensure_json_writable(json: &str) -> Result<(), CardStoreError> {
    if json.len() as u64 > MAX_CARD_FILE_BYTES {
        return Err(CardStoreError::TooLarge {
            file: CURRENT_FILE_NAME.to_string(),
            actual_bytes: json.len() as u64,
        });
    }
    Ok(())
}

/// 有界读取卡数据文件（打开句柄后 `take(max+1)` 限量，超限拒绝，消除 TOCTOU；
/// 非 UTF-8 内容如实报读取失败）。
fn read_card_file_bounded(path: &Path) -> Result<String, CardStoreError> {
    let file = fs::File::open(path).map_err(|e| CardStoreError::Read(e.to_string()))?;
    let mut limited = file.take(MAX_CARD_FILE_BYTES + 1);
    let mut content = String::new();
    limited
        .read_to_string(&mut content)
        .map_err(|e| CardStoreError::Read(e.to_string()))?;
    if content.len() as u64 > MAX_CARD_FILE_BYTES {
        return Err(CardStoreError::TooLarge {
            file: path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            actual_bytes: content.len() as u64,
        });
    }
    Ok(content)
}

/// 原子写文件（临时文件＋persist，同 chains.json 落盘形态；写入前检查
/// 1 MiB 上限，超限拒绝不落盘）。
fn write_card_file_atomic(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<(), CardStoreError> {
    if bytes.len() as u64 > MAX_CARD_FILE_BYTES {
        return Err(CardStoreError::TooLarge {
            file: file_name.to_string(),
            actual_bytes: bytes.len() as u64,
        });
    }
    let write_err = |e: std::io::Error| CardStoreError::Write(e.to_string());
    let mut temp_file = tempfile::NamedTempFile::new_in(dir).map_err(write_err)?;
    temp_file.write_all(bytes).map_err(write_err)?;
    temp_file.flush().map_err(write_err)?;
    temp_file
        .persist(dir.join(file_name))
        .map(|_| ())
        .map_err(|e| CardStoreError::Write(e.error.to_string()))
}

/// 尽力改文件夹名（D2/D3）：与新卡名不一致时尝试改名；任何失败都忽略
/// （不回滚、不报错、不阻断保存），保留旧名待下次保存重试（按编号解析
/// 不受影响——前缀定位始终有效）。
fn try_rename_folder(cards_root: &Path, card_id: &str, card_dir: &Path, new_name: &str) {
    let desired = card_folder_name(cards_root, card_id, new_name);
    let current_name = card_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if current_name == desired {
        return;
    }
    let _ = fs::rename(card_dir, cards_root.join(&desired));
}

/// 扫描卡文件夹名，取现存最大编号（0＝无；只认文件夹名前缀，不读内容）。
fn max_scanned_card_number(cards_root: &Path) -> Result<u64, CardStoreError> {
    if !cards_root.is_dir() {
        return Ok(0);
    }
    let mut max: u64 = 0;
    for entry in fs::read_dir(cards_root).map_err(|e| CardStoreError::Read(e.to_string()))? {
        let entry = entry.map_err(|e| CardStoreError::Read(e.to_string()))?;
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(rest) = name.strip_prefix("card-") else {
            continue;
        };
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            continue;
        }
        if let Ok(number) = digits.parse::<u64>() {
            max = max.max(number);
        }
    }
    Ok(max)
}

/// 读取高水位（`.card-seq` 缺失＝0；损坏＝明确报错，不静默回落造成编号复用）。
fn read_card_seq(cards_root: &Path) -> Result<u64, CardStoreError> {
    let path = cards_root.join(CARD_SEQ_FILE_NAME);
    if !path.is_file() {
        return Ok(0);
    }
    let text = fs::read_to_string(&path).map_err(|e| CardStoreError::Read(e.to_string()))?;
    text.trim()
        .parse::<u64>()
        .map_err(|_| CardStoreError::Corrupt {
            file: CARD_SEQ_FILE_NAME.to_string(),
        })
}

/// 原子写入高水位。
fn write_card_seq(cards_root: &Path, next: u64) -> Result<(), CardStoreError> {
    write_card_file_atomic(cards_root, CARD_SEQ_FILE_NAME, next.to_string().as_bytes())
}

/// 历史目录内的下一序号（现存最大＋1；空目录＝1；非数字名残渣不计）。
fn next_seq_in(card_dir: &Path) -> Result<u64, CardStoreError> {
    let history_dir = history_dir_in(card_dir);
    if !history_dir.is_dir() {
        return Ok(1);
    }
    let mut max: u64 = 0;
    for entry in fs::read_dir(&history_dir).map_err(|e| CardStoreError::Read(e.to_string()))? {
        let entry = entry.map_err(|e| CardStoreError::Read(e.to_string()))?;
        if !entry.path().is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.ends_with(".json") {
            continue;
        }
        if let Ok(seq) = name.trim_end_matches(".json").parse::<u64>() {
            max = max.max(seq);
        }
    }
    Ok(max + 1)
}

/// `card_id` 形状校验（`card-<纯数字>`）。
pub(super) fn is_valid_card_id(card_id: &str) -> bool {
    match card_id.strip_prefix("card-") {
        Some(rest) => !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

// ========== 测试（tmpdir；绝不触碰真实应用数据目录） ==========

#[cfg(test)]
mod tests {
    use super::*;

    /// 临时目录 → `cards/` 根路径（测试一律用临时目录）。
    fn cards_root_of(base: &tempfile::TempDir) -> PathBuf {
        base.path().join("cards")
    }

    /// 一张说法卡内容（无适用情形两项）。
    fn posture_content(name: &str) -> CardContent {
        CardContent {
            slot_type: CardSlotType::Posture,
            name: name.to_string(),
            body: "你是傲娇搭档，嘴硬心软；底线不换皮。".to_string(),
            use_when: None,
            avoid_when: None,
        }
    }

    /// 一张做法卡内容（带适用情形两项）。
    fn method_content(name: &str) -> CardContent {
        CardContent {
            slot_type: CardSlotType::Requirement,
            name: name.to_string(),
            body: "先指出当前场景的人物动机，再给出两种可能走向，由用户决定。".to_string(),
            use_when: Some("讨论情节走向时".to_string()),
            avoid_when: Some("纯闲聊没有具体段落时".to_string()),
        }
    }

    fn read_raw(path: &Path) -> String {
        std::fs::read_to_string(path).expect("读取原始文件")
    }

    /// 固定时间戳（确定性断言用）。
    fn at(secs: i64) -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.timestamp_opt(secs, 0).single().expect("时间戳有效")
    }

    fn write_raw(path: &Path, text: &str) {
        std::fs::write(path, text).expect("直写原始文件")
    }

    // ===== 2.1／2.4：首次保存与稳定编号 =====

    #[test]
    fn first_save_allocates_stable_ids_and_writes_current_only() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);

        let first = save_card(&root, None, &posture_content("傲娇搭档")).expect("首次保存");
        assert_eq!(first.card_id, "card-1", "编号从 card-1 起");
        assert_eq!(first.kind, SaveOutcomeKind::Created);
        assert_eq!(first.current.id, "card-1");
        let dir = root.join("card-1-傲娇搭档");
        assert!(dir.is_dir(), "卡文件夹＝编号＋安全化卡名");
        assert!(current_file_in(&dir).is_file(), "首次保存只写 current.json");
        assert!(
            list_history(&root, "card-1").expect("读历史").is_empty(),
            "首次保存无旧原文可入历史"
        );

        // D2 字段契约：说法卡不带 use_when／avoid_when。
        let raw = read_raw(&current_file_in(&dir));
        assert!(!raw.contains("use_when"), "说法卡省略 use_when 字段");
        assert!(!raw.contains("avoid_when"), "说法卡省略 avoid_when 字段");

        // 第二张卡：编号递增；做法卡带适用情形两项。
        let second = save_card(&root, None, &method_content("反差与反转")).expect("第二张");
        assert_eq!(second.card_id, "card-2");
        assert!(root.join("card-2-反差与反转").is_dir());
        let raw2 = read_raw(&current_file_in(&root.join("card-2-反差与反转")));
        assert!(raw2.contains("use_when"), "做法卡带 use_when");
        assert!(raw2.contains("avoid_when"), "做法卡带 avoid_when");
    }

    #[test]
    fn card_ids_are_never_reused_after_folder_removal() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        save_card(&root, None, &posture_content("甲")).expect("card-1");
        save_card(&root, None, &posture_content("乙")).expect("card-2");

        // 模拟删除（删除车道后续接入）：直接移除 card-1 文件夹。
        let dir = resolve_card_dir(&root, "card-1").expect("定位 card-1");
        fs::remove_dir_all(&dir).expect("移除卡文件夹");

        let third = save_card(&root, None, &posture_content("丙")).expect("再建一张");
        assert_eq!(third.card_id, "card-3", "高水位持久化：编号永不复用");
    }

    #[test]
    fn allocator_falls_back_to_folder_scan_when_seq_file_is_lost() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        save_card(&root, None, &posture_content("甲")).expect("card-1");
        fs::remove_file(root.join(CARD_SEQ_FILE_NAME)).expect("删除高水位文件");

        // 手工放入高编号文件夹（无 current.json，扫描只认文件夹名编号）。
        fs::create_dir_all(root.join("card-9-手工")).expect("放入高编号文件夹");
        let next = next_card_id(&root).expect("分配编号");
        assert_eq!(next, "card-10", "扫描兜底：不低于现存编号");
    }

    // ===== 2.2：Windows 安全化与路径预算 =====

    #[test]
    fn card_name_sanitization_follows_windows_rules() {
        assert_eq!(
            sanitize_card_name_segment(r#"a<b>c:"d/e\f|g?h*i"#),
            "abcdefghi",
            "路径非法字符剔除"
        );
        assert_eq!(
            sanitize_card_name_segment("a\nb\tc\u{0}d"),
            "abcd",
            "控制字符剔除"
        );
        assert_eq!(
            sanitize_card_name_segment("  ..傲娇 搭档..  "),
            "傲娇 搭档",
            "剥除首尾空格与句点"
        );
        assert_eq!(
            sanitize_card_name_segment("傲娇     搭\n档"),
            "傲娇 搭档",
            "折叠连续空白"
        );
        assert_eq!(
            sanitize_card_name_segment(&"字".repeat(80)).chars().count(),
            CARD_NAME_SEGMENT_MAX_CHARS,
            "卡名段截断到 60 字符"
        );
        assert_eq!(
            sanitize_card_name_segment(&format!("{}{}{}", "字".repeat(59), ".", "字".repeat(10)))
                .chars()
                .count(),
            59,
            "截断后再剥尾部句点与空格"
        );
        assert_eq!(sanitize_card_name_segment("???"), "", "安全化后为空");
    }

    #[test]
    fn folder_name_uses_id_prefix_and_respects_path_budget() {
        assert_eq!(
            card_folder_name(Path::new("/cards"), "card-1", "傲娇搭档"),
            "card-1-傲娇搭档",
            "文件夹名＝编号＋安全化卡名"
        );
        assert_eq!(
            card_folder_name(Path::new("/cards"), "card-1", "???"),
            "card-1",
            "安全化为空＝仅编号段"
        );

        // 长根路径：任何卡名都不得令文件夹整路径超过 240 字符。
        let long_root = "r".repeat(200);
        let root = Path::new(&long_root);
        let folder = card_folder_name(root, "card-1", &"字".repeat(200));
        let full_chars = root.join(&folder).to_string_lossy().chars().count();
        assert!(
            full_chars <= CARD_FOLDER_PATH_BUDGET_CHARS,
            "整路径预算 ≤240（实际 {full_chars}）"
        );
        assert!(folder.starts_with("card-1"), "预算再紧也保住编号段");

        // 根路径本身超预算：退回仅编号（尽力而为，交由上层用更短根路径）。
        let huge_root_str = "y".repeat(300);
        let huge_root = Path::new(&huge_root_str);
        assert_eq!(card_folder_name(huge_root, "card-1", "名字"), "card-1");
    }

    // ===== 2.3：按 ID 解析、改名可修复 =====

    #[test]
    fn lookup_by_id_tolerates_stale_folder_name_and_save_retries_rename() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        save_card(&root, None, &posture_content("傲娇搭档")).expect("card-1");

        // 模拟此前一次改名失败留下的旧文件夹名（按编号仍可定位）。
        fs::rename(root.join("card-1-傲娇搭档"), root.join("card-1-旧名字")).expect("改名成旧名");
        let current = load_current(&root, "card-1").expect("按编号仍可定位");
        assert_eq!(
            current.name, "傲娇搭档",
            "卡名以 current.json 为准，不解析文件夹名"
        );

        // 下一次保存（哪怕内容一致）重试改名修复。
        let outcome =
            save_card(&root, Some("card-1"), &posture_content("傲娇搭档")).expect("幂等保存");
        assert_eq!(outcome.kind, SaveOutcomeKind::Idempotent);
        assert!(root.join("card-1-傲娇搭档").is_dir(), "文件夹名已修复");
        assert!(!root.join("card-1-旧名字").exists(), "旧名文件夹不复存在");

        // 卡名随保存变更：文件夹名跟随。
        let outcome =
            save_card(&root, Some("card-1"), &posture_content("新名字")).expect("改名保存");
        assert_eq!(outcome.kind, SaveOutcomeKind::Saved);
        assert!(root.join("card-1-新名字").is_dir(), "改名后文件夹跟随");
        let entries = list_history(&root, "card-1").expect("读历史");
        assert_eq!(entries.len(), 1, "改名保存留一条旧写法历史");
        assert_eq!(entries[0].name, "傲娇搭档");
        assert_eq!(load_current(&root, "card-1").expect("重读").name, "新名字");
    }

    #[test]
    fn two_folders_for_one_id_report_conflict_without_writing() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        save_card(&root, None, &posture_content("傲娇搭档")).expect("card-1");
        let dir = resolve_card_dir(&root, "card-1").expect("定位");

        // 极端残留：同一编号出现第二个文件夹（等于编号的裸名形态）。
        let stray = root.join("card-1");
        fs::create_dir_all(&stray).expect("建残留文件夹");
        fs::copy(current_file_in(&dir), stray.join(CURRENT_FILE_NAME)).expect("复制 current");

        let err = load_current(&root, "card-1").expect_err("读取须报冲突");
        assert!(
            matches!(err, CardStoreError::AmbiguousCardDir { .. }),
            "冲突错误形态：{err:?}"
        );
        assert!(err.to_string().contains("card-1"), "报错点名编号：{err}");

        let err = save_card(&root, Some("card-1"), &posture_content("新写法"))
            .expect_err("保存须报冲突且不写");
        assert!(
            matches!(err, CardStoreError::AmbiguousCardDir { .. }),
            "保存被拒：{err:?}"
        );
        let list_err = list_history(&root, "card-1").expect_err("列表同样报冲突");
        assert!(
            list_err.to_string().contains("多个文件夹"),
            "报错指引修复：{list_err}"
        );
    }

    // ===== 2.4：保存原语（幂等／历史先行／回到） =====

    #[test]
    fn saving_identical_content_is_idempotent_without_history() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        save_card(&root, None, &posture_content("傲娇搭档")).expect("card-1");
        let dir = resolve_card_dir(&root, "card-1").expect("定位");
        let raw_before = read_raw(&current_file_in(&dir));

        let outcome =
            save_card(&root, Some("card-1"), &posture_content("傲娇搭档")).expect("幂等保存");
        assert_eq!(outcome.kind, SaveOutcomeKind::Idempotent);
        assert!(
            list_history(&root, "card-1").expect("读历史").is_empty(),
            "不产生空历史条目"
        );
        let raw_after = read_raw(&current_file_in(&dir));
        assert_eq!(raw_before, raw_after, "幂等路径不触碰 current.json");
    }

    #[test]
    fn saving_new_text_snapshots_old_text_first_with_six_digit_files() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        let created = save_card(&root, None, &posture_content("傲娇搭档")).expect("card-1");

        let mut next = posture_content("傲娇搭档");
        next.body = "新写法：先问动机。".to_string();
        let saved = save_card(&root, Some("card-1"), &next).expect("替换保存");
        assert_eq!(saved.kind, SaveOutcomeKind::Saved);
        assert_eq!(
            saved.current.created_at, created.current.created_at,
            "created_at 保留建卡时间"
        );

        let entries = list_history(&root, "card-1").expect("读历史");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].seq, 1);
        assert_eq!(entries[0].action, CardHistoryAction::Save);
        assert_eq!(
            entries[0].body, "你是傲娇搭档，嘴硬心软；底线不换皮。",
            "旧写法完整入历史"
        );
        assert_eq!(load_current(&root, "card-1").expect("重读").body, next.body);

        let dir = resolve_card_dir(&root, "card-1").expect("定位");
        let history_file = history_file_in(&dir, 1);
        assert_eq!(
            history_file.file_name().and_then(|n| n.to_str()),
            Some("000001.json"),
            "历史文件名＝六位零填充序号"
        );

        // 第三次保存：第二条历史（序号 2），历史只增不减。
        let mut third = posture_content("傲娇搭档");
        third.body = "再一版写法。".to_string();
        save_card(&root, Some("card-1"), &third).expect("再次保存");
        let entries = list_history(&root, "card-1").expect("读历史");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].seq, 2);
        assert_eq!(entries[1].body, next.body);
    }

    #[test]
    fn restore_copies_history_text_into_current_and_appends_itself() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        let created = save_card(&root, None, &posture_content("傲娇搭档")).expect("card-1");
        let mut next = posture_content("傲娇搭档");
        next.body = "第二版写法。".to_string();
        save_card(&root, Some("card-1"), &next).expect("替换保存");

        let restored = restore_card(&root, "card-1", 1).expect("回到这一版");
        assert_eq!(restored.kind, SaveOutcomeKind::Restored);
        assert_eq!(
            restored.current.body, created.current.body,
            "当前原文恢复为所选历史写法"
        );
        assert_eq!(
            restored.current.created_at, created.current.created_at,
            "建卡时间保留"
        );

        let entries = list_history(&root, "card-1").expect("读历史");
        assert_eq!(entries.len(), 2, "回到也记一条，什么都不丢");
        assert_eq!(entries[1].action, CardHistoryAction::Restore);
        assert_eq!(entries[1].body, next.body, "被替换写法先入历史");
    }

    #[test]
    fn restore_to_the_current_text_is_idempotent() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        save_card(&root, None, &posture_content("傲娇搭档")).expect("card-1");
        let mut next = posture_content("傲娇搭档");
        next.body = "第二版写法。".to_string();
        save_card(&root, Some("card-1"), &next).expect("替换保存");
        restore_card(&root, "card-1", 1).expect("回到第一版");

        let again = restore_card(&root, "card-1", 1).expect("再次回到同一条");
        assert_eq!(again.kind, SaveOutcomeKind::Idempotent, "与当前一致＝幂等");
        assert_eq!(
            list_history(&root, "card-1").expect("读历史").len(),
            2,
            "幂等回到不追加历史"
        );
    }

    // ===== 迁移建卡（D5 步骤 4/5 的最小公共入口） =====

    #[test]
    fn migrate_card_allocates_id_writes_current_and_migrate_history_in_time_order() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);

        let mut oldest = method_content("反差与反转");
        oldest.body = "第一版正文。".to_string();
        let mut middle = method_content("反差与反转");
        middle.body = "第二版正文。".to_string();
        let current = method_content("反差与反转");

        let prior = vec![(at(1000), oldest), (at(2000), middle)];
        let card_id = migrate_card(&root, &current, at(3000), &prior).expect("迁移建卡");
        assert_eq!(card_id, "card-1");
        assert!(
            root.join("card-1-反差与反转").is_dir(),
            "卡文件夹按 D2 命名"
        );

        let loaded = load_current(&root, "card-1").expect("读取当前原文");
        assert_eq!(loaded.content(), current);
        assert_eq!(
            loaded.created_at,
            at(3000),
            "created_at＝来源版本时间（保真）"
        );
        assert_eq!(loaded.updated_at, at(3000));

        let entries = list_history(&root, "card-1").expect("读历史");
        assert_eq!(entries.len(), 2, "折算历史按时间升序注入");
        assert_eq!(entries[0].seq, 1);
        assert_eq!(entries[0].action, CardHistoryAction::Migrate);
        assert_eq!(entries[0].saved_at, at(1000));
        assert_eq!(entries[0].body, "第一版正文。");
        assert_eq!(entries[1].seq, 2);
        assert_eq!(entries[1].saved_at, at(2000));
        assert_eq!(entries[1].body, "第二版正文。");

        // 折算历史与正常历史同权：可「回到这一版」。
        let restored = restore_card(&root, "card-1", 1).expect("回到折算历史");
        assert_eq!(restored.kind, SaveOutcomeKind::Restored);
        assert_eq!(restored.current.body, "第一版正文。");
        assert_eq!(
            list_history(&root, "card-1").expect("读历史").len(),
            3,
            "回到也记一条"
        );
    }

    // ===== D3 崩溃窗口：历史已入、当前未换＝容忍，无需修复 =====

    #[test]
    fn crash_window_between_history_and_current_is_tolerated() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        let first = save_card(&root, None, &posture_content("傲娇搭档")).expect("card-1");
        let dir = resolve_card_dir(&root, "card-1").expect("定位");
        let old_raw = read_raw(&current_file_in(&dir));

        let mut next = posture_content("傲娇搭档");
        next.body = "新写法。".to_string();
        save_card(&root, Some("card-1"), &next).expect("替换保存");

        // 模拟步骤 2（历史先行）与 3（当前替换）之间断电：当前仍是旧文。
        write_raw(&current_file_in(&dir), &old_raw);

        // 该形态可读取、无需修复（「历史最新条＝当前文本」）。
        assert_eq!(
            load_current(&root, "card-1").expect("可读取").body,
            first.current.body
        );

        // 同内容保存：幂等，不再写历史。
        let outcome =
            save_card(&root, Some("card-1"), &posture_content("傲娇搭档")).expect("幂等保存");
        assert_eq!(outcome.kind, SaveOutcomeKind::Idempotent);
        assert_eq!(list_history(&root, "card-1").expect("读历史").len(), 1);

        // 新内容保存照常：历史如实再记一条（与崩溃条目同内容，诚实重复无害）。
        let mut third = posture_content("傲娇搭档");
        third.body = "更新写法。".to_string();
        save_card(&root, Some("card-1"), &third).expect("再次保存");
        let entries = list_history(&root, "card-1").expect("读历史");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].body, first.current.body);
        assert_eq!(
            load_current(&root, "card-1").expect("重读").body,
            third.body
        );
    }

    // ===== 1 MiB 有界读写 =====

    #[test]
    fn oversized_content_is_rejected_before_any_write() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        let mut big = posture_content("巨卡");
        big.body = "长".repeat(MAX_CARD_FILE_BYTES as usize + 64);

        // 新卡：超限拒绝，不创建任何卡文件夹。
        let err = save_card(&root, None, &big).expect_err("超限拒绝");
        assert!(
            matches!(err, CardStoreError::TooLarge { .. }),
            "错误形态：{err:?}"
        );
        assert!(err.to_string().contains("上限"), "文案明示上限：{err}");
        let card_dirs: Vec<_> = fs::read_dir(&root)
            .expect("列目录")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with("card-"))
            .collect();
        assert!(card_dirs.is_empty(), "未创建卡文件夹（烧号属预期）");

        // 既有卡：超限内容被拒，current 与历史原样（编号因先前烧号为 card-2）。
        let saved = save_card(&root, None, &posture_content("傲娇搭档")).expect("烧号后建卡");
        let card_id = saved.card_id.clone();
        let dir = resolve_card_dir(&root, &card_id).expect("定位");
        let raw_before = read_raw(&current_file_in(&dir));
        let err = save_card(&root, Some(&card_id), &big).expect_err("既有卡超限拒绝");
        assert!(
            matches!(err, CardStoreError::TooLarge { .. }),
            "错误形态：{err:?}"
        );
        assert_eq!(read_raw(&current_file_in(&dir)), raw_before, "current 原样");
        assert!(
            list_history(&root, &card_id).expect("读历史").is_empty(),
            "历史原样"
        );
    }

    #[test]
    fn oversized_file_on_read_is_rejected_explicitly() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);
        save_card(&root, None, &posture_content("傲娇搭档")).expect("card-1");
        let dir = resolve_card_dir(&root, "card-1").expect("定位");
        write_raw(
            &current_file_in(&dir),
            &"x".repeat(MAX_CARD_FILE_BYTES as usize + 16),
        );

        let err = load_current(&root, "card-1").expect_err("读取超限拒绝");
        assert!(
            matches!(err, CardStoreError::TooLarge { .. }),
            "错误形态：{err:?}"
        );
    }

    // ===== 诚实错误：不存在／损坏／历史缺失 =====

    #[test]
    fn missing_cards_and_corrupt_files_report_clear_errors() {
        let base = tempfile::tempdir().expect("创建临时根目录");
        let root = cards_root_of(&base);

        // 根目录尚不存在：一切读取如实「卡不存在」。
        assert!(matches!(
            load_current(&root, "card-1"),
            Err(CardStoreError::CardNotFound { .. })
        ));
        assert!(matches!(
            save_card(&root, Some("card-1"), &posture_content("甲")),
            Err(CardStoreError::CardNotFound { .. })
        ));

        // 首存崩溃残壳：文件夹在、current 缺失＝如实「不存在」。
        fs::create_dir_all(root.join("card-5-半张")).expect("建残壳");
        assert!(matches!(
            load_current(&root, "card-5"),
            Err(CardStoreError::CardNotFound { .. })
        ));

        // 建卡并做一次替换保存（先完成合法历史，再做不存在／损坏检查）。
        let saved = save_card(&root, None, &posture_content("傲娇搭档")).expect("建卡");
        let card_id = saved.card_id.clone();
        let mut next = posture_content("傲娇搭档");
        next.body = "第二版。".to_string();
        save_card(&root, Some(&card_id), &next).expect("替换保存");
        let err = restore_card(&root, &card_id, 99).expect_err("历史不存在");
        assert!(
            matches!(err, CardStoreError::HistoryNotFound { .. }),
            "错误形态：{err:?}"
        );

        // 损坏 JSON：明确报损坏，不用空数据覆盖；损坏卡上的保存同样如实被拒。
        let dir = resolve_card_dir(&root, &card_id).expect("定位");
        write_raw(&current_file_in(&dir), "{不是 JSON");
        let err = load_current(&root, &card_id).expect_err("损坏报错");
        assert!(
            matches!(err, CardStoreError::Corrupt { .. }),
            "错误形态：{err:?}"
        );
        assert!(
            err.to_string().contains(CURRENT_FILE_NAME),
            "报错点名文件：{err}"
        );
        let err = save_card(&root, Some(&card_id), &posture_content("新写法"))
            .expect_err("损坏卡上的保存被拒");
        assert!(
            matches!(err, CardStoreError::Corrupt { .. }),
            "不静默覆盖损坏数据：{err:?}"
        );
    }
}
