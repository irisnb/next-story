//! AI 生成请求装配与调度编排（审计 P2-1：自 `lib.rs` 纯移动拆出，行为零变化）。
//!
//! 职责：请求解析与选区来源身份校验、选区授权（受控只读准入）、常规取材
//! 调用（关注文档现场材料 + 目录投影 + 跨文档检索）、生成请求编排与结果
//! 回填。会话与驱动生命周期见 [`crate::ai_host`]；作品领域逻辑在
//! `project` / `conversation_store`，本模块只做编排接线。

use std::path::PathBuf;

use tauri::Manager;

use crate::llm_config::{self, GenerateAiResult};
use crate::project::{self, ProjectLocks};

// ========== 单次生成命令（ai-thinking-panel） ==========

/// 使用唯一保存配置，围绕选区原文生成一次真实 AI 思考材料
#[tauri::command]
pub(crate) async fn generate_ai_thinking(
    app: tauri::AppHandle,
    request: serde_json::Value,
) -> Result<GenerateAiResult, String> {
    let dir = match app.path().app_local_data_dir() {
        Ok(dir) => dir,
        Err(_) => return Ok(llm_config::app_data_dir_failure_result()),
    };
    let resource_dir = app.path().resource_dir().ok();

    let locks = app.state::<ProjectLocks>().inner().clone();
    let authorized = match authorize_request_selection(&request, locks).await {
        Ok(material) => material,
        Err(error) => return Ok(GenerateAiResult::failure(error)),
    };

    Ok(generate_ai_result_for_request_with_material(
        &dir,
        resource_dir.as_deref(),
        request,
        authorized.as_ref(),
    )
    .await)
}

// ========== 选区授权（受控只读准入，controlled-story-read-visibility） ==========

fn selection_identity_error(
    selected_text: Option<&str>,
    snapshot: Option<&str>,
    project_path: Option<&str>,
    document_id: Option<&str>,
    document_version: Option<&str>,
) -> Result<(), llm_config::GenerateAiError> {
    let has_selection = selected_text
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .is_some();
    let has_snapshot = snapshot
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .is_some();
    // 无选区且无快照（无选区直接提问）不要求来源身份。
    if !has_selection && !has_snapshot {
        return Ok(());
    }
    // 有选区或有快照时必须携带完整来源身份（作品 / 文档 / 版本），裸材料拒绝。
    if [project_path, document_id, document_version]
        .iter()
        .any(|value| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .is_none()
        })
    {
        return Err(llm_config::GenerateAiError::new(
            llm_config::GenerateAiErrorCode::InvalidResponse,
            "AI 请求内容无效，请重试",
        ));
    }
    Ok(())
}

/// 从原始 JSON 请求提取选区身份字段并执行授权，返回受控材料；失败关闭。
async fn authorize_request_selection(
    request: &serde_json::Value,
    locks: ProjectLocks,
) -> Result<Option<project::StoryMaterial>, llm_config::GenerateAiError> {
    let selected_text = request
        .get("selected_text")
        .and_then(serde_json::Value::as_str);
    let snapshot = request.get("snapshot").and_then(serde_json::Value::as_str);
    let project_path = request
        .get("project_path")
        .and_then(serde_json::Value::as_str);
    let document_id = request
        .get("document_id")
        .and_then(serde_json::Value::as_str);
    let document_version = request
        .get("document_version")
        .and_then(serde_json::Value::as_str);
    let selection_from = request
        .get("selection_from")
        .and_then(serde_json::Value::as_u64)
        .map(|value| value as usize);
    let selection_to = request
        .get("selection_to")
        .and_then(serde_json::Value::as_u64)
        .map(|value| value as usize);
    authorize_selection(
        project_path,
        document_id,
        document_version,
        selected_text,
        snapshot,
        selection_from,
        selection_to,
        Some(locks),
    )
    .await
}

/// 异步授权入口：在阻塞线程内完成「作品锁 + 受控只读读取」（见 [`authorize_selection_sync`]）。
/// 返回授权后的受控材料；无选区且无快照时返回 `None`（无选区直接提问不携带材料）。
#[allow(clippy::too_many_arguments)] // 选区授权参数一一对应请求身份与结构化范围，收拢会遮蔽契约
async fn authorize_selection(
    project_path: Option<&str>,
    document_id: Option<&str>,
    document_version: Option<&str>,
    selected_text: Option<&str>,
    snapshot: Option<&str>,
    selection_from: Option<usize>,
    selection_to: Option<usize>,
    locks: Option<ProjectLocks>,
) -> Result<Option<project::StoryMaterial>, llm_config::GenerateAiError> {
    selection_identity_error(
        selected_text,
        snapshot,
        project_path,
        document_id,
        document_version,
    )?;
    let has_selection = selected_text
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .is_some();
    let has_snapshot = snapshot
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .is_some();
    if !has_selection && !has_snapshot {
        return Ok(None);
    }
    let project_path = project_path
        .expect("selection identity checked")
        .to_string();
    let document_id = document_id.expect("selection identity checked").to_string();
    let document_version = document_version
        .expect("selection identity checked")
        .to_string();
    let selected_text = selected_text.map(str::to_string);
    let snapshot = snapshot.map(str::to_string);
    tauri::async_runtime::spawn_blocking(move || {
        authorize_selection_sync(
            &project_path,
            &document_id,
            &document_version,
            selected_text.as_deref(),
            snapshot.as_deref(),
            selection_from,
            selection_to,
            locks.as_ref(),
        )
    })
    .await
    .map_err(|_| invalid_selection_error())?
}

/// 同步授权核心：把选区材料身份映射为 `ReadMaterialRequest`，在作品锁保护下调用
/// `read_material` 校验作品 / 文档 / 可见性 / 版本 / 快照身份，并在授权材料上按
/// 前端同源语义派生请求声明的选区（fix-ai-and-making-usability D4）。返回授权后的
/// 受控材料；失败关闭，绝不返回正文。
///
/// `snapshot`（前端规范化 Tiptap JSON 字符串）被映射为 [`project::MaterialSnapshot`]，
/// 其 work_id / document_id / version 与请求身份一致，由 `read_material` 统一校验；
/// 生成层只能使用授权后的材料内容，不得回读原始 `selected_text` 字段。
/// 有选区时必须携带结构化选区范围（`selection_from`/`selection_to`），后端据其在
/// 授权结构化材料上派生原文并验证其等于请求声明的选区；缺范围或派生不符即失败关闭
/// （不以 canonical JSON 子串包含判定，也不放宽匹配）。
/// `locks` 为 `None` 时跳过取锁（测试路径，单线程无并发）。
#[allow(clippy::too_many_arguments)] // 选区授权参数一一对应请求身份与结构化范围，收拢会遮蔽契约
fn authorize_selection_sync(
    project_path: &str,
    document_id: &str,
    document_version: &str,
    selected_text: Option<&str>,
    snapshot: Option<&str>,
    selection_from: Option<usize>,
    selection_to: Option<usize>,
    locks: Option<&ProjectLocks>,
) -> Result<Option<project::StoryMaterial>, llm_config::GenerateAiError> {
    let canonical = std::path::Path::new(project_path)
        .canonicalize()
        .map_err(|_| invalid_selection_error())?;
    let work_id = canonical.to_string_lossy().to_string();
    let request = project::ReadMaterialRequest {
        work_id: work_id.clone(),
        document_id: document_id.to_string(),
        range: None,
        expected_version: Some(document_version.to_string()),
        snapshot: snapshot.map(|content| project::MaterialSnapshot {
            work_id: work_id.clone(),
            document_id: document_id.to_string(),
            version: document_version.to_string(),
            content: content.to_string(),
        }),
    };
    let root = PathBuf::from(project_path);
    let _guard = locks
        .map(|locks| locks.acquire(&root))
        .transpose()
        .map_err(|_| invalid_selection_error())?;
    let material = project::read_material(&root, &request).map_err(|denial| {
        if matches!(
            denial.reason,
            project::MaterialDenialReason::RecoveryRequired
        ) {
            story_recovery_required_error()
        } else {
            invalid_selection_error()
        }
    })?;
    if let Some(selection) = selected_text.filter(|text| !text.trim().is_empty()) {
        let range = match (selection_from, selection_to) {
            (Some(from), Some(to)) => project::SelectionRange { from, to },
            // 有选区却缺结构化范围：失败关闭，不以子串包含放行。
            _ => return Err(invalid_selection_error()),
        };
        if authorized_selection_from_material(&material, selection, Some(range)).is_none() {
            return Err(invalid_selection_error());
        }
    }
    Ok(Some(material))
}

fn invalid_selection_error() -> llm_config::GenerateAiError {
    llm_config::GenerateAiError::new(
        llm_config::GenerateAiErrorCode::InvalidResponse,
        "AI 请求内容无效，请重试",
    )
}

/// 从已授权的结构化材料中派生请求声明的选区。返回值来自受控材料按前端同源语义的
/// 派生结果，绝不直接复用请求中的原始字符串；派生为空、越界或不等于声明的选区时
/// 返回 `None`（失败关闭）。`Some(range)` 为结构化选区范围（ProseMirror 文档位置）。
fn authorized_selection_from_material(
    material: &project::StoryMaterial,
    requested_selection: &str,
    range: Option<project::SelectionRange>,
) -> Option<String> {
    let trimmed = requested_selection.trim();
    if trimmed.is_empty() {
        return None;
    }
    let range = range?;
    let derived = project::derive_selection_text(&material.content, range)?;
    if derived.is_empty() {
        return None;
    }
    // 派生结果必须就是请求声明的那段选区（允许请求侧的整段首尾空白差异，
    // 保持既有 trim 语义；内容仍来自授权材料）。
    if derived == requested_selection || derived == trimmed {
        Some(derived)
    } else {
        None
    }
}

/// 由已授权材料派生请求声明的选区内容；返回值必须来自受控材料的派生结果，
/// 绝不直接复用原始 `selected_text` 字段。无选区（直接提问 / 追问）时返回
/// `Ok(None)`；有选区但无授权材料、缺结构化范围或派生不符时失败关闭。
fn authorized_selection_text(
    material: Option<&project::StoryMaterial>,
    selected_text: Option<&str>,
    range: Option<project::SelectionRange>,
) -> Result<Option<String>, llm_config::GenerateAiError> {
    let has_selection = selected_text
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .is_some();
    if !has_selection {
        return Ok(None);
    }
    let selection = selected_text.expect("has_selection checked above");
    match material {
        Some(material) => authorized_selection_from_material(material, selection, range)
            .map(Some)
            .ok_or_else(invalid_selection_error),
        None => Err(invalid_selection_error()),
    }
}

/// 用已授权材料替换请求中声明的选区文本：`First` / `FollowUp` / `DirectQuestion`
/// 的 `selected_text` 都由 `authorized_selection_text` 重写为受控材料提取值，
/// 提示词组装只看到授权后的内容。无选区（直接提问 / 追问）保持原样。
fn apply_authorized_selection(
    request: llm_config::GenerateAiRequest,
    material: Option<&project::StoryMaterial>,
) -> Result<llm_config::GenerateAiRequest, llm_config::GenerateAiError> {
    match request {
        llm_config::GenerateAiRequest::First {
            selected_text,
            document_id,
            project_path,
            document_version,
            snapshot,
            selection_from,
            selection_to,
            thinking_direction,
        } => {
            let range = selection_range_of(selection_from, selection_to);
            let authorized = authorized_selection_text(material, Some(&selected_text), range)?;
            Ok(llm_config::GenerateAiRequest::First {
                selected_text: authorized.unwrap_or(selected_text),
                document_id,
                project_path,
                document_version,
                snapshot,
                selection_from,
                selection_to,
                thinking_direction,
            })
        }
        llm_config::GenerateAiRequest::FollowUp {
            selected_text,
            document_id,
            project_path,
            document_version,
            snapshot,
            selection_from,
            selection_to,
            thinking_direction,
            origin,
            messages,
        } => {
            let range = selection_range_of(selection_from, selection_to);
            let authorized = authorized_selection_text(material, Some(&selected_text), range)?;
            Ok(llm_config::GenerateAiRequest::FollowUp {
                selected_text: authorized.unwrap_or(selected_text),
                document_id,
                project_path,
                document_version,
                snapshot,
                selection_from,
                selection_to,
                thinking_direction,
                origin,
                messages,
            })
        }
        llm_config::GenerateAiRequest::DirectQuestion {
            question,
            selected_text,
            document_id,
            project_path,
            document_version,
            snapshot,
            selection_from,
            selection_to,
        } => {
            let range = selection_range_of(selection_from, selection_to);
            let authorized = authorized_selection_text(material, selected_text.as_deref(), range)?;
            Ok(llm_config::GenerateAiRequest::DirectQuestion {
                question,
                selected_text: authorized.or(selected_text),
                document_id,
                project_path,
                document_version,
                snapshot,
                selection_from,
                selection_to,
            })
        }
    }
}

/// 由请求携带的两个可选端点构造结构化选区范围；两端齐备才成范围。
fn selection_range_of(from: Option<usize>, to: Option<usize>) -> Option<project::SelectionRange> {
    match (from, to) {
        (Some(from), Some(to)) => Some(project::SelectionRange { from, to }),
        _ => None,
    }
}

// ========== 生成请求编排 ==========

/// 生产命令入口：解析请求、校验来源身份，并用已授权材料替换请求中声明的选区
/// 文本，确保提示词只使用受控材料内容，绝不直接使用原始 `selected_text` 字段。
async fn generate_ai_result_for_request_with_material(
    base_dir: &std::path::Path,
    resource_dir: Option<&std::path::Path>,
    request: serde_json::Value,
    material: Option<&project::StoryMaterial>,
) -> GenerateAiResult {
    let request = match llm_config::parse_generate_ai_request(request) {
        Ok(request) => request,
        Err(error) => return GenerateAiResult::failure(error),
    };

    if let Err(error) = validate_parsed_selection_identity(&request) {
        return GenerateAiResult::failure(error);
    }

    let request = match apply_authorized_selection(request, material) {
        Ok(request) => request,
        Err(error) => return GenerateAiResult::failure(error),
    };

    llm_config::generate_ai_result_in_with_resource(base_dir, resource_dir, request).await
}

fn validate_parsed_selection_identity(
    request: &llm_config::GenerateAiRequest,
) -> Result<(), llm_config::GenerateAiError> {
    let (selected_text, snapshot, project_path, document_id, document_version) = match request {
        llm_config::GenerateAiRequest::First {
            selected_text,
            snapshot,
            project_path,
            document_id,
            document_version,
            ..
        } => (
            Some(selected_text.as_str()),
            snapshot.as_deref(),
            project_path.as_deref(),
            document_id.as_deref(),
            document_version.as_deref(),
        ),
        llm_config::GenerateAiRequest::FollowUp {
            selected_text,
            snapshot,
            project_path,
            document_id,
            document_version,
            ..
        } => (
            Some(selected_text.as_str()),
            snapshot.as_deref(),
            project_path.as_deref(),
            document_id.as_deref(),
            document_version.as_deref(),
        ),
        llm_config::GenerateAiRequest::DirectQuestion {
            selected_text,
            snapshot,
            project_path,
            document_id,
            document_version,
            ..
        } => (
            selected_text.as_deref(),
            snapshot.as_deref(),
            project_path.as_deref(),
            document_id.as_deref(),
            document_version.as_deref(),
        ),
    };
    selection_identity_error(
        selected_text,
        snapshot,
        project_path,
        document_id,
        document_version,
    )
}

// ========== 常驻会话消息命令（resident-ai-session 任务 3.4） ==========

/// 常驻会话：发送消息并等待终态；流式增量经 `ai-delta` 事件转发前端。
/// 常规首轮 / 追问（`First` / `FollowUp`）在提供关注文档身份时，后端统一组装
/// 关注文档现场材料 + 目录投影 + 跨文档检索片段随请求注入；及时召唤不经过常规取材。
// 参数超限定点豁免：Tauri 命令入参与前端调用面一一对应，结构性收拢归审计 P2-1/P2-2 处理。
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn ai_send_message(
    app: tauri::AppHandle,
    session_id: String,
    message_id: String,
    kind: llm_config::AiMessageKind,
    question: String,
    selected_text: Option<String>,
    document_id: Option<String>,
    project_path: Option<String>,
    document_version: Option<String>,
    snapshot: Option<String>,
    selection_from: Option<usize>,
    selection_to: Option<usize>,
    focus_document_id: Option<String>,
    focus_project_path: Option<String>,
    focus_document_version: Option<String>,
    focus_snapshot: Option<String>,
    conversation_id: Option<String>,
    conversation_project_path: Option<String>,
) -> Result<GenerateAiResult, String> {
    // 任务 5.2/5.5（add-agent-on-demand-reading）：注册本轮工具路由上下文——
    // 讨论身份 + 作品根 + 召唤首轮硬门禁标识；驱动侧 tool_call 据此路由执行与授权。
    // 未携带讨论身份的会话清路由（补读调用一律失败关闭为未授权拒绝）。
    match (
        conversation_id.as_deref(),
        conversation_project_path.as_deref(),
    ) {
        (Some(conversation_id), Some(project_path))
            if !conversation_id.trim().is_empty() && !project_path.trim().is_empty() =>
        {
            crate::story_tool_channel::global_story_tool_channel().register_round(
                &session_id,
                conversation_id,
                PathBuf::from(project_path),
                matches!(kind, llm_config::AiMessageKind::SummonFirst),
            );
        }
        _ => {
            crate::story_tool_channel::global_story_tool_channel().clear_session(&session_id);
        }
    }

    let dir = match app.path().app_local_data_dir() {
        Ok(dir) => dir,
        Err(_) => return Ok(llm_config::app_data_dir_failure_result()),
    };
    let resource_dir = app.path().resource_dir().ok();
    let authorized = match authorize_selection(
        project_path.as_deref(),
        document_id.as_deref(),
        document_version.as_deref(),
        selected_text.as_deref(),
        snapshot.as_deref(),
        selection_from,
        selection_to,
        Some(app.state::<ProjectLocks>().inner().clone()),
    )
    .await
    {
        Ok(material) => material,
        Err(error) => return Ok(GenerateAiResult::failure(error)),
    };
    // 生成层只使用授权通过后的选区材料内容：由已授权的 StoryMaterial 提取实际
    // 材料（受控读取的正文子串），绝不回读原始 selected_text 字段；无选区
    // （直接提问 / 追问）时为 None。有选区却提取失败时失败关闭。
    let authorized_selection = match authorized_selection_text(
        authorized.as_ref(),
        selected_text.as_deref(),
        selection_range_of(selection_from, selection_to),
    ) {
        Ok(selection) => selection,
        Err(error) => return Ok(GenerateAiResult::failure(error)),
    };

    // 引擎卡冻结（rework-prompt-engine-cards 任务 2.9，design D12）：在 kind
    // 分流之前执行，三入口（常规首轮 / 召唤首轮 / 追问）共覆盖；轮内只读一次
    // 快照（`ChainLibraryStore::snapshot_engine_cards`——阶段 2.9 接口契约，
    // 由 chain-library 侧作者实现），在途轮不受打扰（冻结后不再读库）。未启用
    // 或零卡名单为 None——发送路径省略 `chain_cards`／`posture` 协议字段，与
    // 未启用现状逐字节一致；读取失败明确报错失败关闭，不静默无卡发起。
    // 逐轮链路记录已停写（design D13）：成功轮不再生成 ChainRoundRecord，
    // 旧档案既有 `chain_rounds` 字段由整档保存原样保留。
    let chain_store = app
        .state::<crate::chain_library::ChainLibraryStore>()
        .inner()
        .clone();
    let frozen_cards = match tauri::async_runtime::spawn_blocking(move || {
        freeze_engine_cards_blocking(&chain_store)
    })
    .await
    {
        Ok(Ok(frozen)) => frozen,
        Ok(Err(error)) => {
            eprintln!("轮次发起冻结引擎卡失败，本轮未发送: {error}");
            return Ok(GenerateAiResult::failure(chain_library_unavailable_error()));
        }
        Err(join_error) => {
            eprintln!("轮次发起冻结引擎卡任务执行失败，本轮未发送: {join_error}");
            return Ok(GenerateAiResult::failure(chain_library_unavailable_error()));
        }
    };

    // 阶段五 A：常规首轮 / 追问按关注文档组装取材语境；及时召唤不经过常规取材。
    // 关注文档读取失败（不可见 / 快照非法 / 版本不可用）时失败关闭，不静默回退。
    let (context, provenance): (Option<String>, Option<Vec<project::ContextProvenance>>) =
        match kind {
            llm_config::AiMessageKind::First | llm_config::AiMessageKind::FollowUp => {
                match (focus_project_path.as_deref(), focus_document_id.as_deref()) {
                    (Some(project_path), Some(doc_id)) => {
                        let project_path = project_path.to_string();
                        let doc_id = doc_id.to_string();
                        let version = focus_document_version.clone();
                        let snapshot = focus_snapshot.clone();
                        let question_for_context = question.clone();
                        let locks = app.state::<ProjectLocks>().inner().clone();
                        let assembled = tauri::async_runtime::spawn_blocking(move || {
                            assemble_context_under_lock(
                                &locks,
                                std::path::Path::new(&project_path),
                                &doc_id,
                                version.as_deref(),
                                snapshot.as_deref(),
                                &question_for_context,
                            )
                        })
                        .await;
                        match assembled {
                            Ok(Ok(ctx)) => (Some(ctx.context_text), Some(ctx.provenance)),
                            Ok(Err(AssembleContextError::LockUnavailable)) => {
                                return Ok(GenerateAiResult::failure(
                                    context_lock_unavailable_error(),
                                ))
                            }
                            Ok(Err(AssembleContextError::Denied(denial)))
                                if matches!(
                                    denial.reason,
                                    project::MaterialDenialReason::RecoveryRequired
                                ) =>
                            {
                                return Ok(GenerateAiResult::failure(
                                    story_recovery_required_error(),
                                ))
                            }
                            Ok(Err(_)) => {
                                return Ok(GenerateAiResult::failure(invalid_story_context_error()))
                            }
                            Err(_) => {
                                return Ok(GenerateAiResult::failure(invalid_story_context_error()))
                            }
                        }
                    }
                    _ => (None, None),
                }
            }
            _ => (None, None),
        };

    let mut result = llm_config::ai_send_message_in_dir(
        &dir,
        resource_dir.as_deref(),
        session_id,
        message_id,
        kind,
        question,
        authorized_selection,
        context,
        // 当轮冻结的做法卡文本经协议字段下发（任务 2.9，design D12）：卡不进
        // text（追问仍纯增量），无冻结值或纯说法卡名单时省略字段（与现状逐字
        // 节一致）。
        frozen_cards
            .as_ref()
            .and_then(|cards| (!cards.cards_text.is_empty()).then_some(cards.cards_text.as_str())),
        // 当轮冻结的说法卡段文本：与 cards_text 同一次冻结产出（同源）；无说法
        // 卡时省略字段。
        frozen_cards
            .as_ref()
            .and_then(|cards| cards.posture_text.as_deref()),
    )
    .await;
    // 只有成功轮次才携带自动取材出处；失败轮次不附出处（无实际发送证据）。
    // 逐轮链路记录已停写（任务 2.9，design D13）：成功轮不再生成
    // ChainRoundRecord、不再回传 chain_round、不再窄更新落档。
    if result.ok {
        result.provenance = provenance;
    }
    Ok(result)
}

/// 常规取材组装的错误：锁不可得（失败关闭，不调用组装）或材料拒绝（结构化）。
enum AssembleContextError {
    LockUnavailable,
    Denied(project::MaterialDenial),
}

/// 在作品锁保护下组装常规取材语境；锁获取失败时立即失败关闭，绝不调用组装。
fn assemble_context_under_lock(
    locks: &ProjectLocks,
    project_root: &std::path::Path,
    focus_document_id: &str,
    focus_document_version: Option<&str>,
    focus_snapshot: Option<&str>,
    question: &str,
) -> Result<project::RoundContext, AssembleContextError> {
    let _guard = locks
        .acquire(project_root)
        .map_err(|_| AssembleContextError::LockUnavailable)?;
    project::assemble_round_context(
        project_root,
        focus_document_id,
        focus_document_version,
        focus_snapshot,
        question,
    )
    .map_err(AssembleContextError::Denied)
}

/// 取材锁不可得时的安全错误：失败关闭，本轮请求未发送，不泄露路径或身份。
fn context_lock_unavailable_error() -> llm_config::GenerateAiError {
    llm_config::GenerateAiError::new(
        llm_config::GenerateAiErrorCode::Service,
        "作品读取暂时不可用，本次请求未发送。",
    )
}

/// 作品存在待恢复事务现场时的安全错误：严格只读失败关闭，本轮请求未发送。
/// 固定文案，不泄露文档身份、路径或正文；用户自救路径是重新打开作品完成恢复。
fn story_recovery_required_error() -> llm_config::GenerateAiError {
    llm_config::GenerateAiError::new(
        llm_config::GenerateAiErrorCode::StoryRecoveryRequired,
        "项目有未完成的保存，请重新打开项目完成恢复后再试。本次 AI 请求未发送。",
    )
}

/// 关注文档现场材料组装失败时的安全错误：不泄露文档身份、路径或正文。
fn invalid_story_context_error() -> llm_config::GenerateAiError {
    llm_config::GenerateAiError::new(
        llm_config::GenerateAiErrorCode::InvalidResponse,
        "关注文档不可用，本次请求未发送。",
    )
}

// ========== 引擎卡冻结（rework-prompt-engine-cards 任务 2.9，design D12） ==========

/// 轮次发起时冻结的引擎卡注入文本：一次快照读取（链路库单例锁内）的产物
/// 同时产出做法卡（`chain_cards` 协议字段）与说法卡（`posture` 协议字段）
/// 两段注入文本——同源保证两字段来自同一次读取、永不漂移（design D12
/// 「同一次冻结产出」）。逐轮链路记录已停写（design D13），本结构不再承载
/// 任何档案字段。
#[derive(Debug)]
struct FrozenEngineCards {
    /// 组装完成的做法卡注入文本（design D12：统一包装头＋各卡渲染）。纯说法
    /// 卡名单为空串——发送路径省略 `chain_cards` 字段。
    cards_text: String,
    /// 组装完成的说法卡段文本（承接句一次＋全部说法卡正文以空行依序拼接，
    /// 不做冲突调和）；`None`＝本名单无说法卡（发送路径省略 `posture` 字段）。
    /// 与 `cards_text` 同一次冻结产出（同源）。
    posture_text: Option<String>,
}

/// 轮次发起时的引擎卡冻结（任务 2.9）：读启用预设名单的卡快照
/// （[`crate::chain_library::ChainLibraryStore::snapshot_engine_cards`]——
/// 阶段 2.9 接口契约 `-> Result<Vec<RequirementCard>, _>`，由 chain-library
/// 侧作者实现），未启用或零卡名单返回 `None`——发送路径省略两协议字段，
/// 与未启用现状逐字节一致（design D12：两种情形注入行为一致）。读取失败
/// （库损坏等）明确报错失败关闭：用户启用的预设不得被静默跳过。轮内只读
/// 这一次快照，冻结后不再读库（在途轮不受打扰）。
fn freeze_engine_cards_blocking(
    store: &crate::chain_library::ChainLibraryStore,
) -> Result<Option<FrozenEngineCards>, crate::chain_library::ChainLibraryError> {
    let cards = store.snapshot_engine_cards()?;
    if cards.is_empty() {
        return Ok(None);
    }
    // 卡类型分流（design D12）：说法卡（`SLOT_TYPE_POSTURE`）只进 posture_text、
    // 做法卡照旧经 `assemble_chain_cards` 渲染——纯做法卡名单的 `cards_text`
    // 与既有渲染逐字一致（存量兼容基线）；两类文本同一次快照产出（同源）。
    let requirement_cards: Vec<crate::chain_library::RequirementCard> = cards
        .iter()
        .filter(|card| card.slot_type != crate::chain_library::SLOT_TYPE_POSTURE)
        .cloned()
        .collect();
    let posture_cards: Vec<crate::chain_library::RequirementCard> = cards
        .iter()
        .filter(|card| card.slot_type == crate::chain_library::SLOT_TYPE_POSTURE)
        .cloned()
        .collect();
    Ok(Some(FrozenEngineCards {
        cards_text: llm_config::generate::assemble_chain_cards(&requirement_cards),
        posture_text: (!posture_cards.is_empty())
            .then(|| llm_config::generate::assemble_posture(&posture_cards)),
    }))
}

/// 链路库读取失败时的安全错误：失败关闭，本轮请求未发送；固定文案，不泄露
/// 路径或库内容（具体错误经 stderr 记录诊断）。
fn chain_library_unavailable_error() -> llm_config::GenerateAiError {
    llm_config::GenerateAiError::new(
        llm_config::GenerateAiErrorCode::Service,
        "预设库暂时不可用，本次请求未发送；请到提示词引擎检查预设后重试。",
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::llm_config::{GenerateAiErrorCode, GenerateAiResult};

    /// 测试专用：按生产 `project::story_material::compute_version`（私有）的 FNV-1a
    /// 64-bit 算法复现内容派生版本，输出 16 位小写十六进制，格式与生产完全一致。
    /// 不放入生产 API，不放宽校验。
    fn compute_version_for_test(content: &str) -> String {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in content.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("{hash:016x}")
    }

    #[tokio::test]
    async fn command_boundary_rejects_malformed_raw_requests_with_safe_results() {
        let cases = [
            serde_json::json!({
                "kind": "unknown",
                "selected_text": "选区"
            }),
            serde_json::json!({
                "kind": "first"
            }),
            serde_json::json!({
                "kind": "follow_up",
                "selected_text": "选区",
                "messages": "not-an-array"
            }),
            serde_json::json!({
                "kind": "follow_up",
                "selected_text": "选区",
                "messages": [
                    {"role": "assistant"}
                ]
            }),
            serde_json::json!({
                "kind": "follow_up",
                "selected_text": "选区",
                "messages": [
                    {"role": "assistant", "content": "首次回应"},
                    {"role": "system", "content": "不能进入请求"}
                ]
            }),
            serde_json::json!({
                "kind": "follow_up",
                "selected_text": "选区",
                "messages": [
                    {"role": "assistant", "content": "首次回应"},
                    {"role": "tool", "content": "不能进入请求"}
                ]
            }),
            serde_json::json!({
                "kind": "direct_question",
                "question": "   \n"
            }),
        ];

        for request in cases {
            let result = super::generate_ai_result_for_request_with_material(
                Path::new("unused"),
                None,
                request,
                None,
            )
            .await;
            assert!(!result.ok);
            let error = result.error.expect("malformed request error");
            assert_eq!(error.code, GenerateAiErrorCode::InvalidResponse);
            assert_eq!(error.message, "AI 请求内容无效，请重试");
            assert!(!error.message.contains("选区"));
            assert!(!error.message.contains("not-an-array"));
            assert!(!error.message.contains("不能进入请求"));
        }
    }

    #[tokio::test]
    async fn command_boundary_validates_semantics_before_loading_configuration() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let cases = [
            serde_json::json!({
                "kind": "first",
                "selected_text": "   \n"
            }),
            serde_json::json!({
                "kind": "follow_up",
                "selected_text": "选区",
                "messages": [
                    {"role": "user", "content": "不能缺少首次回应"}
                ]
            }),
        ];

        for request in cases {
            let result = super::generate_ai_result_for_request_with_material(
                temp.path(),
                None,
                request,
                None,
            )
            .await;
            assert!(!result.ok);
            let error = result.error.expect("invalid request error");
            assert_eq!(error.code, GenerateAiErrorCode::InvalidResponse);
            assert_eq!(error.message, "AI 请求内容无效，请重试");
        }
    }

    /// 2.7 生成命令协议白名单：注入 `draft_content`/`main_content`/`project_path`
    /// 等未声明字段（含嵌套消息内），必须稳定拒绝，且作品文件字节不变。
    #[tokio::test]
    async fn generate_command_rejects_unknown_fields_without_touching_project_files() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let project_root =
            crate::project::create_new_project(crate::project::CreateProjectParams {
                name: "白名单作品".to_string(),
                save_location: temp.path().to_string_lossy().to_string(),
            })
            .expect("create project");

        let paths = crate::project::ProjectPaths::new(project_root);
        // 版本 3 布局：内容树元数据 + 根级文档正文 + 作品元信息。
        let tree: crate::project::ContentTree = serde_json::from_str(
            &std::fs::read_to_string(&paths.content_tree_file).expect("read content tree"),
        )
        .expect("parse content tree");
        let doc_ids: Vec<String> = tree.root_children.clone();
        let mut files = vec![paths.content_tree_file.clone(), paths.metadata_file.clone()];
        for id in &doc_ids {
            files.push(paths.document_file(id));
        }
        let before: Vec<Vec<u8>> = files
            .iter()
            .map(|path| std::fs::read(path).expect("read project file before"))
            .collect();

        let cases = [
            serde_json::json!({
                "kind": "first",
                "selected_text": "选区",
                "draft_content": "注入草稿",
            }),
            serde_json::json!({
                "kind": "first",
                "selected_text": "选区",
                "main_content": "注入正文",
            }),
            serde_json::json!({
                "kind": "first",
                "selected_text": "选区",
                "project_path": "注入路径",
                "document_id": "文档",
            }),
            serde_json::json!({
                "kind": "follow_up",
                "selected_text": "选区",
                "messages": [
                    {"role": "assistant", "content": "首次回应", "draft_content": "嵌套注入"}
                ],
            }),
        ];

        for request in cases {
            let result = super::generate_ai_result_for_request_with_material(
                temp.path(),
                None,
                request,
                None,
            )
            .await;
            assert!(!result.ok, "未知字段请求必须被拒绝");
            let error = result.error.expect("rejected request error");
            assert_eq!(error.code, GenerateAiErrorCode::InvalidResponse);
            assert_eq!(error.message, "AI 请求内容无效，请重试");
        }

        for (path, before_bytes) in files.iter().zip(before.iter()) {
            let after = std::fs::read(path).expect("read project file after");
            assert_eq!(
                &after,
                before_bytes,
                "生成命令拒绝未知字段时不得改动作品文件: {}",
                path.display()
            );
        }
    }

    fn _assert_result_type_is_stable(_: GenerateAiResult) {}

    /// 队列 3b：取材锁获取失败时失败关闭——返回 LockUnavailable，且错误先于组装。
    #[test]
    fn assemble_context_lock_unavailable_fails_closed_before_assembly() {
        let locks = crate::project::ProjectLocks::default();
        // 无法规范化取锁的路径 → LockUnavailable（组装无从被调用）。
        let result = super::assemble_context_under_lock(
            &locks,
            std::path::Path::new("Z:/definitely/not/a/real/project"),
            "doc-1",
            None,
            None,
            "问题",
        );
        assert!(matches!(
            result,
            Err(super::AssembleContextError::LockUnavailable)
        ));

        // 固定文案：安全、可读、不泄露路径或身份。
        let error = super::context_lock_unavailable_error();
        assert_eq!(error.message, "作品读取暂时不可用，本次请求未发送。");
    }

    /// enforce-strict-story-read-boundary：待恢复事务的生成链错误使用专用码与固定文案，
    /// 且错误在发起模型请求前返回（本轮未发送）。
    #[test]
    fn story_recovery_required_error_uses_dedicated_code_and_fixed_message() {
        let error = super::story_recovery_required_error();
        assert_eq!(
            error.code,
            crate::llm_config::GenerateAiErrorCode::StoryRecoveryRequired
        );
        assert_eq!(
            error.message,
            "项目有未完成的保存，请重新打开项目完成恢复后再试。本次 AI 请求未发送。"
        );
    }

    #[test]
    fn selected_material_requires_complete_source_identity() {
        let error =
            super::selection_identity_error(Some("冻结选区"), None, None, Some("doc"), None)
                .expect_err("裸选区必须拒绝");
        assert_eq!(error.code, GenerateAiErrorCode::InvalidResponse);
        assert_eq!(error.message, "AI 请求内容无效，请重试");
    }

    #[test]
    fn snapshot_without_identity_is_rejected() {
        let error = super::selection_identity_error(
            None,
            Some(
                "{\"format\":\"next-story-tiptap\",\"version\":2,\"document\":{\"type\":\"doc\"}}",
            ),
            Some("D:\\作品"),
            None,
            None,
        )
        .expect_err("仅快照缺文档/版本身份必须拒绝");
        assert_eq!(error.code, GenerateAiErrorCode::InvalidResponse);
        assert_eq!(error.message, "AI 请求内容无效，请重试");
    }

    /// 测试专用：把 document 节点包成规范化前端的快照 JSON 字符串。
    fn notebook_json(document: serde_json::Value) -> String {
        serde_json::to_string(&serde_json::json!({
            "format": "next-story-tiptap",
            "version": 2,
            "document": document
        }))
        .expect("serialize notebook")
    }

    fn range(from: usize, to: usize) -> Option<crate::project::SelectionRange> {
        Some(crate::project::SelectionRange { from, to })
    }

    fn setup_project(temp: &tempfile::TempDir, name: &str) -> (std::path::PathBuf, String, String) {
        let root = crate::project::create_new_project(crate::project::CreateProjectParams {
            name: name.to_string(),
            save_location: temp.path().to_string_lossy().to_string(),
        })
        .expect("create project");
        let tree = crate::project::recover_then_read_content_tree(&root).expect("open tree");
        let doc_id = tree.root_children[0].clone();
        let project_path = root.to_string_lossy().to_string();
        (root, doc_id, project_path)
    }

    /// controlled-story-read-visibility：合法快照经授权后返回受控材料，
    /// 生成层据此使用授权内容；错误快照失败关闭。
    #[test]
    fn valid_snapshot_is_authorized_and_wrong_snapshot_is_rejected() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let (_root, doc_id, project_path) = setup_project(&temp, "快照授权测试");

        // 合法快照：单段落正文，选区即整段纯文本，快照为规范化 Tiptap JSON。
        let snapshot = "{\"format\":\"next-story-tiptap\",\"version\":2,\"document\":{\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"林站在天台边。\"}]}]}}";
        let version = compute_version_for_test(snapshot);
        // 段落 [0,9]，文字 [1,8]。
        let material = super::authorize_selection_sync(
            &project_path,
            &doc_id,
            &version,
            Some("林站在天台边。"),
            Some(snapshot),
            Some(1),
            Some(8),
            None,
        )
        .expect("合法快照必须授权通过")
        .expect("应返回受控材料");
        assert_eq!(material.document_id, doc_id);
        assert_eq!(material.version, version);
        assert!(material.content.contains("林站在天台边。"));

        // 错误快照：不是合法 Tiptap JSON → 失败关闭，不返回正文。
        let invalid_json = super::authorize_selection_sync(
            &project_path,
            &doc_id,
            &version,
            Some("林站在天台边。"),
            Some("不是合法文档 JSON"),
            Some(1),
            Some(8),
            None,
        )
        .expect_err("非法快照必须拒绝");
        assert_eq!(invalid_json.code, GenerateAiErrorCode::InvalidResponse);
        assert_eq!(invalid_json.message, "AI 请求内容无效，请重试");

        // 选区不在授权材料内（声明的选区与派生结果不符）→ 裸选区文本不能绕过授权。
        let mismatch = super::authorize_selection_sync(
            &project_path,
            &doc_id,
            &version,
            Some("完全不相干的一段话"),
            Some(snapshot),
            Some(1),
            Some(8),
            None,
        )
        .expect_err("选区不落在快照正文内必须拒绝");
        assert_eq!(mismatch.code, GenerateAiErrorCode::InvalidResponse);
        assert_eq!(mismatch.message, "AI 请求内容无效，请重试");
    }

    /// 安全负例（task 1.4）：有选区却缺结构化范围、范围越界、版本不符、隐藏文档
    /// 均失败关闭，不返回正文。
    #[test]
    fn selection_authorization_fails_closed_on_missing_range_bounds_version_and_hidden() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let (root, doc_id, project_path) = setup_project(&temp, "负例测试");
        let snapshot = "{\"format\":\"next-story-tiptap\",\"version\":2,\"document\":{\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"林站在天台边。\"}]}]}}";
        let version = compute_version_for_test(snapshot);

        // 有选区却缺结构化范围 → 失败关闭（不以子串包含放行）。
        assert!(
            super::authorize_selection_sync(
                &project_path,
                &doc_id,
                &version,
                Some("林站在天台边。"),
                Some(snapshot),
                None,
                None,
                None,
            )
            .is_err(),
            "有选区却缺结构化范围必须失败关闭"
        );

        // 范围越界 → 失败关闭。
        assert!(
            super::authorize_selection_sync(
                &project_path,
                &doc_id,
                &version,
                Some("林站在天台边。"),
                Some(snapshot),
                Some(1),
                Some(999),
                None,
            )
            .is_err(),
            "越界范围必须失败关闭"
        );

        // 版本身份不符（与快照内容派生不符）→ 失败关闭。
        assert!(
            super::authorize_selection_sync(
                &project_path,
                &doc_id,
                "不是由内容派生的版本",
                Some("林站在天台边。"),
                Some(snapshot),
                Some(1),
                Some(8),
                None,
            )
            .is_err(),
            "伪造版本身份必须失败关闭"
        );

        // 隐藏文档（关闭 AI 可见性）→ 失败关闭，不返回正文。
        crate::project::set_document_ai_visibility(&root, &doc_id, false).expect("关闭可见性");
        assert!(
            super::authorize_selection_sync(
                &project_path,
                &doc_id,
                &version,
                Some("林站在天台边。"),
                Some(snapshot),
                Some(1),
                Some(8),
                None,
            )
            .is_err(),
            "隐藏文档选区必须失败关闭"
        );
    }

    /// 正例（task 1.4）：跨段落、跨行内标记、含引号 / 反斜杠、含列表前缀 / 缩进、
    /// 部分列表项、跨首尾块裁切的合法选区都按同源派生语义被接受，且派生结果就是
    /// 请求声明的选区。
    #[test]
    fn structured_derivation_accepts_complex_legal_selections() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let (_root, doc_id, project_path) = setup_project(&temp, "复杂选区测试");

        let cases: Vec<(&str, serde_json::Value, &str, usize, usize)> = vec![
            (
                "跨段落",
                serde_json::json!({"type":"doc","content":[
                    {"type":"paragraph","content":[{"type":"text","text":"甲乙"}]},
                    {"type":"paragraph","content":[{"type":"text","text":"丙丁"}]}
                ]}),
                "甲乙\n丙丁",
                1,
                7,
            ),
            (
                "跨行内标记＋引号＋反斜杠",
                serde_json::json!({"type":"doc","content":[
                    {"type":"paragraph","content":[
                        {"type":"text","text":"他","marks":[{"type":"bold"}]},
                        {"type":"text","text":"a\"b\\c"}
                    ]}
                ]}),
                "他a\"b\\c",
                1,
                7,
            ),
            (
                "部分列表项",
                serde_json::json!({"type":"doc","content":[
                    {"type":"orderedList","attrs":{"start":3},"content":[
                        {"type":"listItem","content":[
                            {"type":"paragraph","content":[{"type":"text","text":"第三项"}]}
                        ]}
                    ]}
                ]}),
                "三项",
                4,
                6,
            ),
            (
                "跨首尾块裁切",
                serde_json::json!({"type":"doc","content":[
                    {"type":"paragraph","content":[{"type":"text","text":"甲乙丙"}]},
                    {"type":"paragraph","content":[{"type":"text","text":"丁戊己"}]}
                ]}),
                "乙丙\n丁戊",
                2,
                8,
            ),
            (
                "嵌套列表完整前缀与缩进",
                serde_json::json!({"type":"doc","content":[
                    {"type":"bulletList","content":[
                        {"type":"listItem","content":[
                            {"type":"paragraph","content":[{"type":"text","text":"父项"}]},
                            {"type":"bulletList","content":[
                                {"type":"listItem","content":[
                                    {"type":"paragraph","content":[{"type":"text","text":"子项"}]}
                                ]}
                            ]}
                        ]}
                    ]}
                ]}),
                "- 父项\n  - 子项",
                3,
                11,
            ),
        ];

        for (name, document, expected, from, to) in cases {
            let snapshot = notebook_json(document);
            let version = compute_version_for_test(&snapshot);
            let material = super::authorize_selection_sync(
                &project_path,
                &doc_id,
                &version,
                Some(expected),
                Some(&snapshot),
                Some(from),
                Some(to),
                None,
            )
            .unwrap_or_else(|error| panic!("合法复杂选区「{name}」不得被误拒: {error:?}"))
            .expect("应返回受控材料");
            let derived =
                super::authorized_selection_text(Some(&material), Some(expected), range(from, to))
                    .unwrap_or_else(|error| panic!("派生失败「{name}」: {error:?}"))
                    .expect("应派生选区原文");
            assert_eq!(derived, expected, "派生原文必须等于请求声明「{name}」");
        }
    }

    /// 授权通过的快照材料进入生成提示词；原始 selected_text 不得绕过授权。
    #[test]
    fn authorized_snapshot_material_enters_prompt() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let (_root, doc_id, project_path) = setup_project(&temp, "授权材料进提示词");

        let snapshot = "{\"format\":\"next-story-tiptap\",\"version\":2,\"document\":{\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"林站在天台边。\"}]}]}}";
        let version = compute_version_for_test(snapshot);
        let material = super::authorize_selection_sync(
            &project_path,
            &doc_id,
            &version,
            Some("林站在天台边。"),
            Some(snapshot),
            Some(1),
            Some(8),
            None,
        )
        .expect("合法快照必须授权通过")
        .expect("应返回受控材料");

        // 生成层使用授权材料 content，而非原始 selected_text 字段。
        assert!(
            material.content.contains("林站在天台边。"),
            "选区文本必须落在授权材料正文内"
        );
        let request = crate::llm_config::GenerateAiRequest::First {
            selected_text: "林站在天台边。".to_string(),
            document_id: Some(doc_id),
            project_path: Some(project_path),
            document_version: Some(version.clone()),
            snapshot: Some(snapshot.to_string()),
            selection_from: Some(1),
            selection_to: Some(8),
            thinking_direction: None,
        };
        let task = crate::llm_config::generate::build_task_string(&request).expect("build task");
        assert!(
            task.contains("林站在天台边。"),
            "授权选区内容必须进入提示词"
        );

        let selected =
            super::authorized_selection_from_material(&material, "林站在天台边。", range(1, 8))
                .expect("授权材料应能派生已验证选区");
        assert_eq!(selected, "林站在天台边。");
        assert!(
            super::authorized_selection_from_material(&material, "伪造材料", range(1, 8)).is_none(),
            "不在受控材料中的原始选区不得进入提示词"
        );
    }

    /// `authorized_selection_text` 必须从已授权材料派生选区，绝不直接复用原始
    /// `selected_text` 字段；伪造选区或缺结构化范围时失败关闭，无选区返回 `None`。
    #[test]
    fn authorized_selection_text_extracts_material_and_fails_closed() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let (_root, doc_id, project_path) = setup_project(&temp, "授权提取测试");

        let snapshot = "{\"format\":\"next-story-tiptap\",\"version\":2,\"document\":{\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"林站在天台边。\"}]}]}}";
        let version = compute_version_for_test(snapshot);
        let material = super::authorize_selection_sync(
            &project_path,
            &doc_id,
            &version,
            Some("林站在天台边。"),
            Some(snapshot),
            Some(1),
            Some(8),
            None,
        )
        .expect("合法快照必须授权通过")
        .expect("应返回受控材料");

        // 有授权材料 + 匹配选区 + 结构化范围 → 从材料正文派生。
        let extracted =
            super::authorized_selection_text(Some(&material), Some("林站在天台边。"), range(1, 8))
                .expect("授权材料应能派生选区")
                .expect("应返回选区内容");
        assert_eq!(extracted, "林站在天台边。");

        // 伪造选区（派生结果不符）→ 失败关闭，绝不进入提示词。
        assert!(
            super::authorized_selection_text(
                Some(&material),
                Some("完全不相干的一段话"),
                range(1, 8)
            )
            .is_err(),
            "伪造选区必须失败关闭"
        );

        // 有选区却无结构化范围 → 失败关闭（缺范围即失败关闭）。
        assert!(
            super::authorized_selection_text(Some(&material), Some("林站在天台边。"), None)
                .is_err(),
            "缺结构化范围必须失败关闭"
        );

        // 有选区却无授权材料 → 失败关闭（绝不静默回退到原始 selected_text）。
        assert!(
            super::authorized_selection_text(None, Some("林站在天台边。"), range(1, 8)).is_err(),
            "有选区却无授权材料必须失败关闭"
        );

        // 无选区（直接提问 / 追问）与空白选区 → None。
        assert_eq!(
            super::authorized_selection_text(None, None, None).expect("无选区应成功"),
            None
        );
        assert_eq!(
            super::authorized_selection_text(Some(&material), Some("   \n"), None)
                .expect("空白选区应成功"),
            None
        );
    }

    /// 生产命令路径：`apply_authorized_selection` 用授权材料派生重写请求中声明的选区，
    /// 使提示词组装只看到受控材料内容，原始 `selected_text` 不直接进入 DSH prompt。
    #[test]
    fn apply_authorized_selection_rewrites_request_selection_from_material() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let (_root, doc_id, project_path) = setup_project(&temp, "重写选区测试");

        let snapshot = "{\"format\":\"next-story-tiptap\",\"version\":2,\"document\":{\"type\":\"doc\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"林站在天台边。\"}]}]}}";
        let version = compute_version_for_test(snapshot);
        let material = super::authorize_selection_sync(
            &project_path,
            &doc_id,
            &version,
            Some("林站在天台边。"),
            Some(snapshot),
            Some(1),
            Some(8),
            None,
        )
        .expect("合法快照必须授权通过")
        .expect("应返回受控材料");

        let request = crate::llm_config::GenerateAiRequest::First {
            selected_text: "林站在天台边。".to_string(),
            document_id: Some(doc_id),
            project_path: Some(project_path),
            document_version: Some(version.clone()),
            snapshot: Some(snapshot.to_string()),
            selection_from: Some(1),
            selection_to: Some(8),
            thinking_direction: None,
        };
        let rewritten = super::apply_authorized_selection(request, Some(&material))
            .expect("授权材料应能重写选区");
        match &rewritten {
            crate::llm_config::GenerateAiRequest::First { selected_text, .. } => {
                assert_eq!(selected_text, "林站在天台边。");
            }
            other => panic!("应为 First 变体，实际: {other:?}"),
        }

        // 伪造选区重写失败关闭：原始 selected_text 不会直接进入 DSH prompt。
        let forged = crate::llm_config::GenerateAiRequest::First {
            selected_text: "伪造材料".to_string(),
            document_id: Some("doc".to_string()),
            project_path: Some("project".to_string()),
            document_version: Some(version.clone()),
            snapshot: Some(snapshot.to_string()),
            selection_from: Some(1),
            selection_to: Some(8),
            thinking_direction: None,
        };
        assert!(
            super::apply_authorized_selection(forged, Some(&material)).is_err(),
            "伪造选区必须失败关闭，不得进入提示词"
        );
    }

    /// 跨语言派生一致性（task 1.5）：Rust 派生与前端 `serializeSelectionToPlainText`
    /// 共享同一份选区样例夹具，逐例断言派生原文一致，防止跨语言漂移。
    #[test]
    fn selection_projection_matches_shared_frontend_samples() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/selection-projection-samples.json"
        );
        let text = std::fs::read_to_string(path).expect("read shared selection samples");
        let parsed: serde_json::Value =
            serde_json::from_str(&text).expect("parse shared selection samples");
        let samples = parsed["samples"].as_array().expect("samples array");
        assert!(!samples.is_empty(), "共享选区样例不得为空");
        for sample in samples {
            let name = sample["name"].as_str().unwrap_or("(unnamed)");
            let document = sample["document"].clone();
            let from = sample["from"].as_u64().expect("from") as usize;
            let to = sample["to"].as_u64().expect("to") as usize;
            let expected = sample["expected"].as_str().expect("expected");
            let snapshot = notebook_json(document);
            let derived = super::project::derive_selection_text(
                &snapshot,
                crate::project::SelectionRange { from, to },
            )
            .unwrap_or_else(|| panic!("样例「{name}」派生失败"));
            assert_eq!(derived, expected, "样例「{name}」派生与前端不一致");
        }
    }

    // ========== 引擎卡冻结编排回归（rework-prompt-engine-cards 任务 2.9，design D12） ==========
    //
    // 旧接口仅用于准备迁移输入。首次冻结后，切换与停用均走新库接口。

    use crate::chain_library::{CardInput, ChainLibraryStore};

    /// 以临时目录充当应用本地数据目录建链路库单例。
    fn chain_store_in(base: &tempfile::TempDir) -> ChainLibraryStore {
        ChainLibraryStore::new(Some(base.path().to_path_buf()))
    }

    fn chain_cards_input(marker: &str) -> Vec<CardInput> {
        vec![CardInput {
            title: format!("测试卡{marker}"),
            trigger_desc: format!("适用：{marker} 场景。\n不适用：其他场景。"),
            body: format!("按{marker}的正文行事。"),
            slot_type: crate::chain_library::SLOT_TYPE_REQUIREMENT.to_string(),
        }]
    }

    /// 一张说法卡入参。
    fn posture_input(marker: &str) -> CardInput {
        CardInput {
            title: format!("姿态{marker}"),
            trigger_desc: "适用：想要这个姿态时。\n不适用：不适用情形。".to_string(),
            body: format!("【姿态{marker}】\n你以{marker}的姿态说话。"),
            slot_type: crate::chain_library::SLOT_TYPE_POSTURE.to_string(),
        }
    }

    fn legacy_preset(store: &ChainLibraryStore, name: &str, cards: &[CardInput]) -> String {
        let chain = store.create_chain(name).expect("create");
        store
            .save_version(&chain.id, cards, "合成版本")
            .expect("save");
        chain.id
    }

    /// 无卡可冻结（含从未启用、存而不启用、停用后、零卡名单四种情形）：
    /// 冻结为 None——发送路径省略 `chain_cards`／`posture` 协议字段，与未启用
    /// 现状逐字节一致（design D12：未启用与零卡名单注入行为一致）；字段省略
    /// 行为由 dsh_driver 协议形状测试钉住。
    #[test]
    fn engine_card_freeze_returns_none_without_cards() {
        let base = tempfile::tempdir().expect("temp dir");
        let store = chain_store_in(&base);

        assert!(
            super::freeze_engine_cards_blocking(&store)
                .expect("freeze")
                .is_none(),
            "从未启用预设时冻结为 None"
        );

        // 建预设、存版本但不启用：存了不等于生效。
        let chain = store.create_chain("链路甲").expect("create");
        store
            .save_version(&chain.id, &chain_cards_input("甲"), "初稿")
            .expect("save version");
        let empty = store.create_chain("空预设").expect("create empty");
        assert!(
            super::freeze_engine_cards_blocking(&store)
                .expect("freeze")
                .is_none(),
            "保存版本不等于启用，冻结仍为 None"
        );

        // 启用后停用：下一轮起回到 None（停用下一轮生效）。
        store.engine_preset_activate(&chain.id).expect("activate");
        store.engine_preset_deactivate().expect("deactivate");
        assert!(
            super::freeze_engine_cards_blocking(&store)
                .expect("freeze")
                .is_none(),
            "停用后冻结为 None"
        );

        // 零卡名单（新建预设自带零卡第 1 版，allow-empty-chain）：同样为 None
        // （design D12：零卡名单与未启用产出同样的「不携带」）。
        assert_eq!(empty.versions.len(), 1);
        store
            .engine_preset_activate(&empty.id)
            .expect("activate zero-card v1");
        assert!(
            super::freeze_engine_cards_blocking(&store)
                .expect("freeze")
                .is_none(),
            "零卡名单冻结为 None（两协议字段省略，与未启用一致）"
        );
    }

    /// 有启用预设名单：冻结携带组装文本（与 `assemble_chain_cards` 同一渲染
    /// 源）——纯做法卡名单的 `cards_text` 与既有渲染逐字一致（存量兼容基线，
    /// chain-assembly 规格）。逐轮链路记录已停写（design D13）：冻结产物不再
    /// 承载链路标识、版本序号或轮次序号，也不落任何档案字段。
    #[test]
    fn engine_card_freeze_assembles_cards_from_enabled_roster() {
        let base = tempfile::tempdir().expect("temp dir");
        let store = chain_store_in(&base);
        let chain = store.create_chain("链路甲").expect("create");
        let version = store
            .save_version(&chain.id, &chain_cards_input("甲"), "初稿")
            .expect("save version");
        store.set_active(&chain.id, &version.id).expect("activate");

        let frozen = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        assert_eq!(
            frozen.cards_text,
            crate::llm_config::generate::assemble_chain_cards(&version.cards)
        );
        assert!(frozen.cards_text.contains("以下是用户提供的陪想要求"));
        assert!(
            frozen.posture_text.is_none(),
            "纯做法卡名单冻结不带说法卡段"
        );
    }

    /// 切换下一轮生效：每次发起重新冻结；已冻结的值不再受后续切换影响
    /// （在途轮不受打扰）。停用后下一轮起回到 None。
    #[test]
    fn engine_card_switch_takes_effect_next_round_and_frozen_value_is_stable() {
        let base = tempfile::tempdir().expect("temp dir");
        let store = chain_store_in(&base);
        let chain = store.create_chain("链路甲").expect("create");
        // 新建自带零卡第 1 版（allow-empty-chain D1），保存的两版为第 2、3 版。
        let v2 = store
            .save_version(&chain.id, &chain_cards_input("一"), "v2")
            .expect("v2");
        let second = legacy_preset(&store, "乙", &chain_cards_input("二"));
        store.set_active(&chain.id, &v2.id).expect("activate v2");

        // 第一轮按 v2 冻结。
        let round_one = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        assert!(round_one.cards_text.contains("按一的正文行事。"));

        // 生成中切换到 v3：在途轮（round_one 已冻结）不受打扰；下一轮按 v3。
        store
            .engine_preset_activate(&second)
            .expect("switch preset");
        assert!(
            round_one.cards_text.contains("按一的正文行事。"),
            "已冻结的值不因切换改变（在途轮沿用发起时内容）"
        );

        let round_two = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        assert!(round_two.cards_text.contains("按二的正文行事。"));
        assert!(
            !round_two.cards_text.contains("按一的正文行事。"),
            "新轮冻结不再携带旧版本卡"
        );

        // 停用：下一轮起回到 None。
        store.engine_preset_deactivate().expect("deactivate");
        assert!(
            super::freeze_engine_cards_blocking(&store)
                .expect("freeze")
                .is_none(),
            "停用下一轮生效：新发起轮次不带卡"
        );
    }

    /// 零卡启用轮次（allow-empty-chain；design D12「零卡启用轮次空挂载」）：
    /// 启用零卡名单后冻结为 None——发送路径两协议字段缺省，信封与 user 层
    /// 与未启用轮次一致。逐轮记录已停写，不存在「零卡轮次落档」路径。
    #[test]
    fn zero_card_roster_freezes_to_none_like_disabled() {
        let base = tempfile::tempdir().expect("temp dir");
        let store = chain_store_in(&base);
        // 新建预设自带零卡第 1 版（allow-empty-chain D1），直接启用。
        let chain = store.create_chain("空预设").expect("create");
        let filled = legacy_preset(&store, "有卡预设", &chain_cards_input("甲"));
        assert_eq!(chain.versions.len(), 1);
        store
            .set_active(&chain.id, &chain.versions[0].id)
            .expect("activate zero-card v1");

        let frozen = super::freeze_engine_cards_blocking(&store).expect("freeze");
        assert!(
            frozen.is_none(),
            "零卡名单冻结为 None（与未启用产出同样的「不携带」）"
        );

        // 对照：同预设保存含卡名单并启用 → 冻结 Some、卡文本照常组装。
        store
            .engine_preset_activate(&filled)
            .expect("activate cards version");
        let frozen = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        assert!(frozen.cards_text.contains("【测试卡甲】"));
    }

    /// 冻结按 slot_type 分流且两字段同源——说法卡（可多张）只进 posture_text、
    /// 做法卡只进 cards_text；纯说法卡名单的 cards_text 为空（发送路径省略
    /// `chain_cards` 字段）；纯做法卡名单不带说法卡段。装配逐字一致性由
    /// `llm_config::generate` 的装配测试钉住，此处钉分流与互不污染。
    #[test]
    fn engine_card_freeze_splits_posture_and_requirement_from_same_snapshot() {
        let base = tempfile::tempdir().expect("temp dir");
        let store = chain_store_in(&base);
        let chain = store.create_chain("链路甲").expect("create");

        // 混合名单：一张做法卡＋一张说法卡（次序故意说法卡在前，分流不受次序影响）。
        let mixed_input = {
            let mut cards = chain_cards_input("甲");
            cards.push(posture_input("傲娇"));
            cards
        };
        let mixed = store
            .save_version(&chain.id, &mixed_input, "混合 v1")
            .expect("save mixed");
        store.set_active(&chain.id, &mixed.id).expect("activate");
        let multi = legacy_preset(
            &store,
            "多说法",
            &[
                posture_input("傲娇"),
                chain_cards_input("甲").remove(0),
                posture_input("冷静"),
            ],
        );
        let pure = legacy_preset(&store, "纯说法", &[posture_input("冷静")]);
        let requirement = legacy_preset(&store, "纯做法", &chain_cards_input("乙"));

        let frozen = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        // 分流互不污染：说法卡正文不进做法卡文本，做法卡标记不进说法卡段。
        assert!(
            !frozen.cards_text.contains("你以傲娇的姿态说话"),
            "说法卡正文不得进入 cards_text"
        );
        let posture_text = frozen.posture_text.clone().expect("说法卡段在场");
        assert!(
            !posture_text.contains("【测试卡甲】"),
            "做法卡标记不得进入 posture_text"
        );
        assert!(
            posture_text.contains("你以傲娇的姿态说话"),
            "说法卡段携带说法卡正文（标题行已剥去）"
        );

        // 多说法卡名单：全部说法卡正文入 posture_text（承接句一次、依序拼接），
        // cards_text 不含任何说法卡内容——多张不做冲突调和。
        store.engine_preset_activate(&multi).expect("activate v2");
        let frozen = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        let posture_text = frozen.posture_text.clone().expect("多说法卡段在场");
        let tsundere_at = posture_text.find("你以傲娇的姿态说话").expect("傲娇正文");
        let calm_at = posture_text.find("你以冷静的姿态说话").expect("冷静正文");
        assert!(tsundere_at < calm_at, "多说法卡正文按名单既定次序拼接");
        assert!(
            frozen.cards_text.contains("【测试卡甲】"),
            "做法卡照常进 cards_text"
        );
        assert!(
            !frozen.cards_text.contains("的姿态说话"),
            "任何说法卡正文不得进入 cards_text"
        );

        // 纯说法卡名单：cards_text 为空（发送路径据此省略 chain_cards 字段）。
        store.engine_preset_activate(&pure).expect("activate v3");
        let frozen = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        assert!(
            frozen.cards_text.is_empty(),
            "纯说法卡名单的 cards_text 为空（省略协议字段）"
        );
        assert!(frozen.posture_text.is_some());
        assert!(
            frozen
                .posture_text
                .expect("说法卡段")
                .contains("你以冷静的姿态说话"),
            "纯说法卡名单只带说法卡段"
        );

        // 纯做法卡名单：不带说法卡段（存量链路行为不变锚点）。
        store
            .engine_preset_activate(&requirement)
            .expect("activate v4");
        let frozen = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        assert!(frozen.cards_text.contains("【测试卡乙】"));
        assert!(frozen.posture_text.is_none());
    }

    /// 崩溃重放说法卡语义（design D12「崩溃重放照旧」）：start_session 常量
    /// 不含说法卡（generate.rs 侧锚定），重放 turns 结构上只有 role/text——
    /// 不从历史 chain_rounds 复原旧卡；恢复后首轮按当前启用名单重新冻结
    /// （换名单即换说法卡，已冻结的旧轮不受打扰）。
    #[test]
    fn posture_recovery_re_freezes_by_pointer_not_history() {
        let base = tempfile::tempdir().expect("temp dir");
        let store = chain_store_in(&base);
        let chain = store.create_chain("链路甲").expect("create");

        let v1_input = {
            let mut cards = chain_cards_input("甲");
            cards.push(posture_input("傲娇"));
            cards
        };
        let v1 = store.save_version(&chain.id, &v1_input, "v1").expect("v1");
        let v2_input = {
            let mut cards = chain_cards_input("甲");
            cards.push(posture_input("冷静"));
            cards
        };
        let second = legacy_preset(&store, "乙", &v2_input);
        store.set_active(&chain.id, &v1.id).expect("activate v1");

        // 第一轮按 v1 冻结（说法卡＝傲娇）。
        let round_one = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        assert!(round_one
            .posture_text
            .as_deref()
            .expect("说法卡段")
            .contains("你以傲娇的姿态说话"));

        // 崩溃恢复语义：重放 turns 是显示历史的纯投影——结构上不存在说法卡/
        // 卡片字段（serde 钉死），旧说法卡不可能从历史复原。
        let replay_turn = crate::dsh_driver::DriverReplayTurn {
            role: "user".to_string(),
            text: "问题".to_string(),
        };
        let replay_json = serde_json::to_value(&replay_turn).expect("序列化");
        assert_eq!(
            replay_json,
            serde_json::json!({"role": "user", "text": "问题"}),
            "重放 turn 只有 role/text 两个字段（无 posture / chain_cards）"
        );

        // 恢复后首轮按**当前启用名单**重新冻结：换到 v2 后新轮带「冷静」，
        // 已冻结的 round_one 仍持「傲娇」（在途轮不受打扰）。
        store
            .engine_preset_activate(&second)
            .expect("switch preset");
        let round_two = super::freeze_engine_cards_blocking(&store)
            .expect("freeze")
            .expect("frozen");
        assert!(
            round_two
                .posture_text
                .as_deref()
                .expect("说法卡段")
                .contains("你以冷静的姿态说话"),
            "恢复后首轮按当前启用名单重新冻结（新说法卡）"
        );
        assert!(
            round_one
                .posture_text
                .as_deref()
                .expect("说法卡段")
                .contains("你以傲娇的姿态说话"),
            "已冻结轮次的说法卡不因名单切换改变"
        );
    }

    /// 引擎卡库读取失败（损坏）：冻结失败关闭，本轮未发送——用户启用的预设
    /// 不得被静默跳过；编排层映射为固定安全错误（具体错误措辞属
    /// chain-library 侧接口职责，此处只钉失败关闭）。
    #[test]
    fn engine_card_freeze_fails_closed_on_corrupt_library() {
        let base = tempfile::tempdir().expect("temp dir");
        let store = chain_store_in(&base);
        let chain = store.create_chain("链路甲").expect("create");
        let version = store
            .save_version(&chain.id, &chain_cards_input("甲"), "初稿")
            .expect("save version");
        store.set_active(&chain.id, &version.id).expect("activate");

        // 直接破坏主文件（模拟手工编辑损坏）。
        std::fs::write(
            crate::chain_library::making_module_dir_in(base.path()).join("chains.json"),
            "{ not json",
        )
        .expect("corrupt chains file");

        let error = super::freeze_engine_cards_blocking(&store)
            .expect_err("引擎卡库损坏必须报错，不能静默无卡发起");
        assert!(!error.to_string().is_empty(), "底层错误如实携带: {error}");

        // 编排层映射为固定安全错误：失败关闭、本轮未发送。
        let mapped = super::chain_library_unavailable_error();
        assert_eq!(mapped.code, GenerateAiErrorCode::Service);
        assert_eq!(
            mapped.message,
            "预设库暂时不可用，本次请求未发送；请到提示词引擎检查预设后重试。"
        );
    }
}
