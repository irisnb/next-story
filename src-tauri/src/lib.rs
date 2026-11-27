pub mod ai_host;
pub mod ai_orchestration;
pub mod capability_gateway;
pub mod chain_library;
pub mod conversation_store;
pub mod dsh_driver;
pub mod dsh_sidecar;
pub mod dsh_version;
pub mod llm_config;
pub mod making_session;
pub mod pdf_print;
pub mod project;
pub mod recent_works;
pub mod runtime_contract;
// 按需补读的两个领域模块（fix-story-tool-channel-failures-and-split D3 自
// story_tool_channel 拆分）：私有模块，公开项经 story_tool_channel 门面
// re-export，外部路径（story_tool_channel::X）保持不变。
mod story_tool_authorization;
pub mod story_tool_channel;
mod story_tool_round_state;
pub mod story_tools;
pub mod trial_session;

use std::path::PathBuf;

use tauri::Manager;

use llm_config::{LlmConfig, LlmConfigSummary};
use project::{
    ContentTree, CreateProjectParams, ExportFileResult, ExportScope, ProjectLocks,
    ProjectOpenResult,
};

#[cfg(test)]
mod tests {
    /// controlled-story-read-visibility：受控读取与文档可见性命令都是受控前端服务，
    /// 绝不注册为 AI 可调用工具；AI 路径不获得任何写入能力，读取与目录投影命令
    /// 也不含写入语义。未知工具名一律拒绝（fail closed）。
    #[test]
    fn read_and_visibility_commands_are_not_ai_callable_tools() {
        use super::capability_gateway::{authorize_tool, ToolAuthorization};

        for name in [
            "read_material",
            "set_document_ai_visibility",
            "ai_directory_projection",
        ] {
            assert!(
                !super::capability_gateway::READ_ONLY_STORY_TOOLS.contains(&name),
                "受控读取/可见性命令不应出现在只读作品工具集合: {name}"
            );
            assert_eq!(
                authorize_tool(name),
                ToolAuthorization::Unknown,
                "受控读取/可见性命令作为工具名应被拒绝: {name}"
            );
        }
    }

    /// controlled-story-read-visibility：受控只读拒绝必须失败关闭，映射为固定中文
    /// 文案，绝不携带正文、文档名、ID 或路径等可推断身份的任何细节。
    #[test]
    fn read_material_denial_messages_are_fixed_and_never_leak_details() {
        use super::project::{MaterialDenial, MaterialDenialReason};

        let cases = [
            (MaterialDenialReason::WorkMismatch, "作品身份无效"),
            (MaterialDenialReason::DocumentMissing, "文档不可用"),
            (MaterialDenialReason::DocumentNotVisible, "文档当前不可查看"),
            (MaterialDenialReason::DocumentRecycled, "文档已删除"),
            (MaterialDenialReason::NotADocument, "目标不是文档"),
            (MaterialDenialReason::VersionUnavailable, "文档版本不可用"),
            (MaterialDenialReason::InvalidRange, "读取范围无效"),
            (MaterialDenialReason::InvalidSnapshot, "未保存快照无效"),
            (
                MaterialDenialReason::RecoveryRequired,
                "作品有未完成的保存，请重新打开作品完成恢复后再试",
            ),
        ];

        for (reason, expected) in cases {
            let message = super::read_material_denial_message(&MaterialDenial::new(reason));
            assert_eq!(message, expected, "拒绝原因 {reason:?} 的文案不匹配");
            for sensitive in ["doc-", "作品文本", "documents", "林站", "绝密"] {
                assert!(
                    !message.contains(sensitive),
                    "固定文案不得含敏感痕迹 {sensitive:?}: {message}"
                );
            }
        }
    }

    /// controlled-story-read-visibility：隐藏文档的读取拒绝走真实链路，错误文案不
    /// 泄露被拒文档的名称、ID 或路径，正文也绝不被返回。
    #[test]
    fn read_material_denial_hides_hidden_document_identity() {
        let temp = tempfile::TempDir::new().expect("create temp dir");
        let root = super::project::create_new_project(super::project::CreateProjectParams {
            name: "隐藏读取测试".to_string(),
            save_location: temp.path().to_string_lossy().to_string(),
        })
        .expect("create project");

        let tree = super::project::recover_then_read_content_tree(&root).expect("open tree");
        let doc_id = tree.root_children[0].clone();
        let secret_name = "绝密角色档案";
        super::project::rename_node(&root, &doc_id, secret_name).expect("rename");
        super::project::set_document_ai_visibility(&root, &doc_id, false).expect("hide");

        let request = super::project::ReadMaterialRequest {
            work_id: root.canonicalize().unwrap().to_string_lossy().to_string(),
            document_id: doc_id.clone(),
            range: None,
            expected_version: None,
            snapshot: None,
        };

        let denial =
            super::project::read_material(&root, &request).expect_err("隐藏文档必须被拒绝");
        let message = super::read_material_denial_message(&denial);

        assert_eq!(message, "文档当前不可查看");
        assert!(!message.contains(secret_name), "错误文案不得泄露文档名称");
        assert!(!message.contains(&doc_id), "错误文案不得泄露文档 ID");
        assert!(!message.contains("作品文本"), "错误文案不得泄露路径");
    }
}

// ========== Tauri Commands ==========

/// 创建新作品。同步目录创建放在阻塞线程；新目录创建本身互斥（同名已存在即拒绝），
/// 无需作品锁（作品根尚不存在，无法规范化取锁）。
#[tauri::command]
async fn create_project(params: CreateProjectParams) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || project::create_new_project(params))
        .await
        .map_err(|e| format!("创建作品任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
        .map(|root| root.to_string_lossy().to_string())
}

/// 打开作品：在阻塞线程内取作品锁并覆盖整个「迁移 + 校验 + 读取」流程，
/// 返回整棵内容树结构；同一作品的打开/保存/迁移在进程内串行化。
#[tauri::command]
async fn open_project(
    app: tauri::AppHandle,
    project_path: String,
) -> Result<ProjectOpenResult, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        let opened = project::open_existing_project(&project_root)?;
        if let Err(error) = conversation_store::clear_conversation_trash(&project_root) {
            eprintln!("打开作品时清理讨论回收区失败: {error}");
        }
        Ok::<_, project::ProjectError>(opened)
    })
    .await
    .map_err(|e| format!("打开作品任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

// ========== 内容树命令（前端文件管理） ==========

/// 读取整棵内容树结构：在阻塞线程内取作品锁后读取并校验。
#[tauri::command]
async fn open_content_tree(
    app: tauri::AppHandle,
    project_path: String,
) -> Result<ContentTree, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::recover_then_read_content_tree(&project_root)
    })
    .await
    .map_err(|e| format!("读取内容树任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 按文档 ID 读取单篇文档正文：在阻塞线程内取作品锁后读取并校验。
#[tauri::command]
async fn read_document(
    app: tauri::AppHandle,
    project_path: String,
    document_id: String,
) -> Result<String, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::read_document(&project_root, &document_id)
    })
    .await
    .map_err(|e| format!("读取文档任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 按文档 ID 保存单篇文档正文：在阻塞线程内取作品锁后覆盖整个保存事务。
#[tauri::command]
async fn save_document(
    app: tauri::AppHandle,
    project_path: String,
    document_id: String,
    content: String,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::save_document(&project_root, &document_id, &content)
    })
    .await
    .map_err(|e| format!("保存文档任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 在指定父级（含根级）下创建文件夹，返回新节点 ID。
#[tauri::command]
async fn create_folder(
    app: tauri::AppHandle,
    project_path: String,
    parent: Option<String>,
) -> Result<String, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::create_folder(&project_root, parent.as_deref())
    })
    .await
    .map_err(|e| format!("创建文件夹任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 在指定父级（含根级）下创建文档，返回新节点 ID。
#[tauri::command]
async fn create_document(
    app: tauri::AppHandle,
    project_path: String,
    parent: Option<String>,
) -> Result<String, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::create_document(&project_root, parent.as_deref())
    })
    .await
    .map_err(|e| format!("创建文档任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 重命名节点：校验新名称合法性后事务提交，失败保持原名。
#[tauri::command]
async fn rename_node(
    app: tauri::AppHandle,
    project_path: String,
    id: String,
    name: String,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::rename_node(&project_root, &id, &name)
    })
    .await
    .map_err(|e| format!("重命名节点任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 移动节点到另一父级（含根级）：禁止循环，事务提交。
#[tauri::command]
async fn move_node(
    app: tauri::AppHandle,
    project_path: String,
    id: String,
    new_parent: Option<String>,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::move_node(&project_root, &id, new_parent.as_deref())
    })
    .await
    .map_err(|e| format!("移动节点任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 重排父级内子节点顺序：顺序列表须完整覆盖且不重复，事务提交。
#[tauri::command]
async fn reorder_children(
    app: tauri::AppHandle,
    project_path: String,
    parent: Option<String>,
    order: Vec<String>,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::reorder_children(&project_root, parent.as_deref(), order)
    })
    .await
    .map_err(|e| format!("重排子节点任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 删除节点（含完整子树）进回收站：正文文件保持原位，事务提交。
#[tauri::command]
async fn delete_node(
    app: tauri::AppHandle,
    project_path: String,
    id: String,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::delete_node(&project_root, &id)
    })
    .await
    .map_err(|e| format!("删除节点任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 从回收站恢复被删除的子树：层级、顺序与名称保持删除前状态，事务提交。
#[tauri::command]
async fn restore_node(
    app: tauri::AppHandle,
    project_path: String,
    id: String,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::restore_node(&project_root, &id)
    })
    .await
    .map_err(|e| format!("恢复节点任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

// ========== 文档 AI 可见性命令（controlled-story-read-visibility） ==========

/// 设置单篇文档的 AI 可见性（二元开关）。只作用于文档，文件夹无此状态；
/// 正文文件绝不触碰。这是受控应用服务的前端命令，绝不注册为 AI 可调用工具。
#[tauri::command]
async fn set_document_ai_visibility(
    app: tauri::AppHandle,
    project_path: String,
    document_id: String,
    ai_visible: bool,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::set_document_ai_visibility(&project_root, &document_id, ai_visible)
    })
    .await
    .map_err(|e| format!("设置文档可见性任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 查询提供给 AI 路径的作品目录投影：只含允许查看的文档与必要文件夹路径，
/// 并返回匿名隐藏文件数量。不泄露隐藏文档的名称、ID、路径或正文。
#[tauri::command]
async fn ai_directory_projection(
    app: tauri::AppHandle,
    project_path: String,
) -> Result<project::DirectoryProjection, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::read_directory_projection(&project_root)
    })
    .await
    .map_err(|e| format!("读取目录投影任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

// ========== 受控只读作品材料命令（controlled-story-read-visibility） ==========

/// 把受控只读拒绝映射为安全的中文错误：固定文案，绝不携带正文、文档名、ID 或路径。
/// 失败关闭原则：任何被拒材料都只返回稳定文案，不泄露可推断身份的任何细节。
fn read_material_denial_message(denial: &project::MaterialDenial) -> String {
    use project::MaterialDenialReason::*;
    match denial.reason {
        WorkMismatch => "作品身份无效",
        DocumentMissing => "文档不可用",
        DocumentNotVisible => "文档当前不可查看",
        DocumentRecycled => "文档已删除",
        NotADocument => "目标不是文档",
        VersionUnavailable => "文档版本不可用",
        InvalidRange => "读取范围无效",
        InvalidSnapshot => "未保存快照无效",
        RecoveryRequired => "作品有未完成的保存，请重新打开作品完成恢复后再试",
    }
    .to_string()
}

/// 受控只读读取单篇作品材料（供未来 AI 读取路径使用）：在作品锁保护下校验作品、
/// 文档、回收站、AI 可见性、版本、范围与未保存快照身份后返回结构化材料。
/// 任何拒绝都失败关闭，返回固定中文文案且不泄露被拒材料内容或身份；
/// 绝不注册为 AI 可调用工具，也不具备任何写入能力。
#[tauri::command]
async fn read_material(
    app: tauri::AppHandle,
    project_path: String,
    request: project::ReadMaterialRequest,
) -> Result<project::StoryMaterial, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || -> Result<project::StoryMaterial, String> {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        project::read_material(&project_root, &request)
            .map_err(|denial| read_material_denial_message(&denial))
    })
    .await
    .map_err(|e| format!("读取作品材料任务执行失败: {e}"))?
}

// ========== 讨论档案命令（conversation-persistence 任务 2.2） ==========

/// 列出当前作品的已保存讨论（摘要视图）。损坏/超限档案被跳过并如实返回提示。
#[tauri::command]
async fn conversation_list(
    app: tauri::AppHandle,
    project_path: String,
) -> Result<conversation_store::ListResult, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::list_conversations(&project_root).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("读取讨论列表任务执行失败: {e}"))?
}

/// 打开讨论时按需读取完整正文；列表不再携带全文。
#[tauri::command]
async fn conversation_read(
    app: tauri::AppHandle,
    project_path: String,
    conversation_id: String,
) -> Result<conversation_store::ConversationRecord, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::read_conversation(&project_root, &conversation_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("读取讨论任务执行失败: {e}"))?
}

/// 标题 / 置顶窄更新；不让前端为列表操作传回整份旧正文。
#[tauri::command]
async fn conversation_update_meta(
    app: tauri::AppHandle,
    project_path: String,
    conversation_id: String,
    title: Option<String>,
    pinned: Option<bool>,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::conversation_update_meta(&project_root, &conversation_id, title, pinned)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("更新讨论标题或置顶任务执行失败: {e}"))?
}

/// 关闭文档可见性后锁存普通出处，不改变补读出处权限语义。
#[tauri::command]
async fn latch_conversation_restrictions(
    app: tauri::AppHandle,
    project_path: String,
    document_id: String,
) -> Result<Vec<String>, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::latch_conversation_restrictions(&project_root, &document_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("锁存讨论限制任务执行失败: {e}"))?
}

/// 保存（原子写入）一份讨论档案到作品系统目录，与作品正文分开存放。
#[tauri::command]
async fn conversation_save(
    app: tauri::AppHandle,
    project_path: String,
    record: conversation_store::ConversationRecord,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::save_conversation(&project_root, &record).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("保存讨论任务执行失败: {e}"))?
}

/// 删除一份讨论档案（幂等：不存在视为成功）。
#[tauri::command]
async fn conversation_delete(
    app: tauri::AppHandle,
    project_path: String,
    conversation_id: String,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::delete_conversation(&project_root, &conversation_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("删除讨论任务执行失败: {e}"))?
}

/// 撤销删除：从回收区恢复档案与索引，成功后清除删除墓碑。
#[tauri::command]
async fn conversation_restore(
    app: tauri::AppHandle,
    project_path: String,
    conversation_id: String,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::restore_conversation(&project_root, &conversation_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("撤销删除讨论任务执行失败: {e}"))?
}

// ========== 按需补读授权命令（add-agent-on-demand-reading 任务 7；最小命令面） ==========

/// 开启 / 关闭指定讨论的按需补读授权（讨论内授权开关，任务 7.2）。
/// 关闭立即阻止后续补读工具调用（宿主逐次从档案校验授权）；
/// 关闭不清除已读内容（补读出处原样保留在档案）。
/// 受控应用服务命令，绝不注册为 AI 可调用工具。
#[tauri::command]
async fn conversation_set_on_demand_reading(
    app: tauri::AppHandle,
    project_path: String,
    conversation_id: String,
    granted: bool,
) -> Result<(), String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::set_on_demand_reading(&project_root, &conversation_id, granted)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("设置按需补读授权任务执行失败: {e}"))?
}

/// 查询使用过指定文档的讨论（任务 7.5：关闭文档 AI 可见性前的影响提示数据）。
/// 只读；覆盖常规材料出处与按需补读出处两类来源。
#[tauri::command]
async fn conversations_using_document(
    app: tauri::AppHandle,
    project_path: String,
    document_id: String,
) -> Result<Vec<conversation_store::ConversationUsage>, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::conversations_using_document(&project_root, &document_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("查询受影响讨论任务执行失败: {e}"))?
}

/// 读取指定讨论的按需补读状态（授权 + 补读出处；任务 7.4「本次参考了什么」刷新用）。
/// 只读。
#[tauri::command]
async fn conversation_on_demand_reading(
    app: tauri::AppHandle,
    project_path: String,
    conversation_id: String,
) -> Result<conversation_store::OnDemandReadingState, String> {
    let project_root = PathBuf::from(&project_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root).map_err(|e| e.to_string())?;
        conversation_store::on_demand_reading_state(&project_root, &conversation_id)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("读取按需补读状态任务执行失败: {e}"))?
}

/// 按所选范围导出作品为 Word 文档：只读取已保存内容，生成真正的 `.docx` 并写入
/// 用户选择的目标路径。命令始终返回稳定的 `ExportFileResult`（成功 / 失败都带中文
/// 说明），前端据此区分结果，不依赖 Tauri 错误序列化细节。
#[tauri::command]
async fn export_project_to_word(
    app: tauri::AppHandle,
    project_path: String,
    scope: ExportScope,
    target_path: String,
) -> Result<ExportFileResult, String> {
    let project_root = PathBuf::from(&project_path);
    let target = PathBuf::from(&target_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::export_project_to_word(&project_root, &scope, &target)
    })
    .await
    .map_err(|e| format!("导出作品任务执行失败: {e}"))?;

    Ok(match result {
        Ok(success) => success,
        Err(error) => ExportFileResult::failure(error.to_string()),
    })
}

/// 按所选范围导出作品为 Markdown 文件：只读取已保存内容，UTF-8 单文件原子写入。
/// 返回契约与 Word 导出一致。
#[tauri::command]
async fn export_project_to_markdown(
    app: tauri::AppHandle,
    project_path: String,
    scope: ExportScope,
    target_path: String,
) -> Result<ExportFileResult, String> {
    let project_root = PathBuf::from(&project_path);
    let target = PathBuf::from(&target_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::export_project_to_markdown(&project_root, &scope, &target)
    })
    .await
    .map_err(|e| format!("导出作品任务执行失败: {e}"))?;

    Ok(match result {
        Ok(success) => success,
        Err(error) => ExportFileResult::failure(error.to_string()),
    })
}

/// 按所选范围导出作品为 PDF：作品锁内完成只读范围投影，再经全局串行打印队列在
/// 常驻隐藏打印窗口上执行 WebView2 `PrintToPdf`（见 `pdf_print` 模块）。错误一律
/// 折进稳定结果结构（中文说明）。
#[tauri::command]
async fn export_project_to_pdf(
    app: tauri::AppHandle,
    project_path: String,
    scope: ExportScope,
    target_path: String,
) -> Result<ExportFileResult, String> {
    let project_root = PathBuf::from(&project_path);
    let target = PathBuf::from(&target_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    let projection = tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::load_scoped_export_project(&project_root, &scope)
    })
    .await
    .map_err(|e| format!("导出 PDF 任务执行失败: {e}"))?;

    let export_project = match projection {
        Ok(export_project) => export_project,
        Err(error) => return Ok(ExportFileResult::failure(error.to_string())),
    };

    let result = tauri::async_runtime::spawn_blocking(move || {
        pdf_print::run_print_job(&app, &export_project, &target)
    })
    .await
    .map_err(|e| format!("导出 PDF 任务执行失败: {e}"))?;

    Ok(result)
}

// ========== 文档导入命令（add-word-import 建立，add-markdown-import 泛化） ==========

/// 文档导入预检：按扩展名分发（`.docx`→ZIP 校验＋docx 管线，`.md`→UTF-8＋
/// Markdown 管线），解析并返回预览（字数、拟创建结构、损耗清单、拆分建议、
/// 内容哈希），零写入。作品锁内走严格只读校验，任何取消／失败都无副作用。
#[tauri::command]
async fn import_document_preview(
    app: tauri::AppHandle,
    project_path: String,
    file_path: String,
) -> Result<project::ImportPreview, String> {
    let project_root = PathBuf::from(&project_path);
    let file = PathBuf::from(&file_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::import_document_preview(&project_root, &file)
    })
    .await
    .map_err(|e| format!("导入预检任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

/// 文档导入提交：重新解析并校验内容哈希（不一致返回 `hash_mismatch:` 前缀
/// 错误，前端提示重新预检），经单次映射式事务创建文档落盘，失败无残留。
#[tauri::command]
async fn import_document_commit(
    app: tauri::AppHandle,
    project_path: String,
    file_path: String,
    parent_id: Option<String>,
    split: bool,
    expected_hash: String,
) -> Result<project::ImportCommitResult, String> {
    let project_root = PathBuf::from(&project_path);
    let file = PathBuf::from(&file_path);
    let locks = app.state::<ProjectLocks>().inner().clone();

    tauri::async_runtime::spawn_blocking(move || {
        let _guard = locks.acquire(&project_root)?;
        project::import_document_commit(
            &project_root,
            &file,
            parent_id.as_deref(),
            split,
            &expected_hash,
        )
    })
    .await
    .map_err(|e| format!("导入落盘任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

// ========== LLM 配置命令 ==========

/// 在系统默认浏览器中打开 http/https 链接；其它地址拒绝。
#[tauri::command]
async fn open_url(url: String) -> Result<(), String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("不是 http/https 地址".to_string());
    }
    tauri::async_runtime::spawn_blocking(move || open::that(&url))
        .await
        .map_err(|e| format!("打开链接任务执行失败: {e}"))?
        .map_err(|e| format!("无法打开链接: {e}"))
}

/// 保存 LLM 配置：同步目录/文件/钥匙串操作放在阻塞线程，事务化保存由
/// `llm_config::save_llm_config` 内部的进程内互斥串行化。
#[tauri::command]
async fn save_llm_config(app: tauri::AppHandle, config: LlmConfig) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || llm_config::save_llm_config(&dir, &config))
        .await
        .map_err(|e| format!("保存配置任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
}

/// 加载已保存的 LLM 配置摘要：不含明文 API Key，只含非敏感字段与 `has_api_key`。
#[tauri::command]
async fn load_llm_config(app: tauri::AppHandle) -> Result<Option<LlmConfigSummary>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || llm_config::load_llm_config_summary(&dir))
        .await
        .map_err(|e| format!("读取配置任务执行失败: {e}"))?
        .map_err(|e| e.to_string())
}

/// 测试 LLM 配置连接：未输入新密钥时由后端复用钥匙串中的旧密钥。
#[tauri::command]
async fn test_llm_connection(config: LlmConfig) -> Result<(), String> {
    let config = llm_config::resolve_effective_config(&config).map_err(|e| e.to_string())?;
    llm_config::test_llm_connection(&config)
        .await
        .map_err(|e| e.to_string())
}

// ========== 最近作品命令（batch-improvement-candidates 任务组 3④） ==========

/// 读取最近作品列表：后端完成有效性检查与自愈（失效条目顺手从存储移除）；
/// 文件缺失或损坏失败开放为空列表，不影响启动。同步文件操作放在阻塞线程。
#[tauri::command]
async fn load_recent_works(
    app: tauri::AppHandle,
) -> Result<Vec<recent_works::RecentWorkEntry>, String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || recent_works::load_recent_works(&dir))
        .await
        .map_err(|e| format!("读取最近作品任务执行失败: {e}"))
}

/// 记录一次成功的打开/新建：按路径去重移顶、至多保留 8 条、原子写回。
#[tauri::command]
async fn record_recent_work(
    app: tauri::AppHandle,
    name: String,
    path: String,
) -> Result<(), String> {
    let dir = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        recent_works::record_recent_work(&dir, &name, &path)
    })
    .await
    .map_err(|e| format!("记录最近作品任务执行失败: {e}"))?
    .map_err(|e| e.to_string())
}

// ========== 应用更新命令（change: add-auto-updater） ==========

/// 更新安装前显式停止 DSH sidecar（design.md D5 修正）：优雅 3 秒→强杀，幂等；
/// 与 `RunEvent::Exit` 清理是同一函数，两条退出路径先后触发无害。不触发面向
/// 前端的崩溃恢复通知——进程退出时该代已被 take、不再是当前代（幂等语义）。
/// 优雅停机最长阻塞约 3 秒，放阻塞线程执行，不占主线程。
#[tauri::command]
async fn stop_driver_for_update() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        crate::dsh_driver::global_driver_manager().shutdown_best_effort();
    })
    .await
    .map_err(|e| format!("停止常驻驱动任务执行失败: {e}"))
}

// ========== Application Entry Point ==========

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // 单实例插件必须最先注册（官方要求：插件按注册顺序运行，第二实例
        // 须在其余 setup 之前被拦截）。重复启动时不创建窗口、立即退出，
        // 并把已有主窗口恢复置前（show 覆盖隐藏，unminimize 覆盖最小化）。
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        // 应用自动更新（add-auto-updater）：最小形态注册，读 tauri.conf.json 的
        // updater 配置（2.11.0 连裸 init() 也不提供，Builder::new().build() 即
        // 官方等价形态，不带任何自定义钩子）；sidecar 停止不走插件钩子——插件
        // 2.11.0 无插件级 on_before_exit（实证见 design.md D5 修正），改由前端在
        // 安装前经 stop_driver_for_update 命令显式优雅停止。
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        // 进程内作品锁注册表：同一作品的操作串行化。
        .manage(ProjectLocks::default())
        // 关闭 WebView2 的浏览器快捷键拦截（默认会吞掉 Ctrl+U/Ctrl+F 等，前端 keydown 收不到）。
        .setup(|app| {
            // 常驻驱动生命周期接线：流式增量与驱动丢失事件转发前端（ai_host，
            // resident-ai-session 任务 3.4 / 4.4）。
            ai_host::install_driver_event_bridge(app.handle());

            // 制作助手会话通道（add-making-module-core 任务组 5）：制作会话
            // 注册表（进程内 制作会话 id → 驱动会话 id）＋制作增量事件分发
            // （making- 前缀会话 → making-message-event；日常会话保持 ai-delta
            // 事件名与载荷不变）。必须在 install_driver_event_bridge 之后安装
            // （分发 sink 替换直通 sink，安装次序即契约）。
            app.manage(making_session::MakingSessionRegistry::default());
            making_session::install_making_event_bridge(app.handle());

            // 试问机制（add-making-module-core 任务组 6，design D5 方案二）：
            // 试问会话注册表（进程内 试问 id → 驱动会话 id，兼作同试问不可
            // 重复轮次的在场守卫）＋试问事件分发（trial- 前缀会话 →
            // trial-message-event；试问身份的授权请求 → trial-authorization-
            // request，其余授权请求委托既有 ai-reading-request 转发）。必须在
            // install_making_event_bridge 之后安装（分发 sink 替换制作分发，
            // 安装次序即契约）。
            app.manage(trial_session::TrialSessionRegistry::default());
            trial_session::install_trial_event_bridge(app.handle());

            // 链路库单例（add-making-module-core 任务组 1）：数据在应用本地
            // 数据目录全局侧 making-module/，与作品数据完全隔离；目录不可得时
            // 仍注册单例（命令返回明确中文错误，不 panic）。
            app.manage(chain_library::ChainLibraryStore::new(
                app.path().app_local_data_dir().ok(),
            ));

            // 主窗口销毁时同步销毁常驻隐藏打印窗口：Tauri 在全部窗口关闭后才退出，
            // 不清理会把应用生命周期拖在不可见的 print-window 上。
            if let Some(main_window) = app.get_webview_window("main") {
                let app_handle = app.handle().clone();
                main_window.on_window_event(move |event| {
                    if matches!(event, tauri::WindowEvent::Destroyed) {
                        if let Some(print_window) = app_handle.get_webview_window("print-window") {
                            let _ = print_window.destroy();
                        }
                    }
                });
            }

            #[cfg(windows)]
            {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.with_webview(|webview| {
                        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
                        use windows_core::Interface;
                        let controller = webview.controller();
                        // SAFETY: 窗口附加完成后 controller 已初始化非空；
                        // CoreWebView2() 是同步 COM getter，调用期间对象存活。
                        if let Ok(core) = unsafe { controller.CoreWebView2() } {
                            // SAFETY: core 在上一步 getter 成功后存活；Settings()
                            // 是同步 COM getter，返回指针仅在当前块内解引用。
                            if let Ok(settings) = unsafe { core.Settings() } {
                                if let Ok(settings3) = settings.cast::<ICoreWebView2Settings3>() {
                                    // SAFETY: settings3 由 Settings() cast 而来，
                                    // 仅在 WebView2 环境下触达该路径（非 WebView2
                                    // 平台不进入此分支）。
                                    let _ = unsafe {
                                        settings3.SetAreBrowserAcceleratorKeysEnabled(false)
                                    };
                                }
                            }
                        }
                    });
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            create_project,
            open_project,
            open_content_tree,
            read_document,
            save_document,
            create_folder,
            create_document,
            rename_node,
            move_node,
            reorder_children,
            delete_node,
            restore_node,
            set_document_ai_visibility,
            ai_directory_projection,
            read_material,
            export_project_to_word,
            export_project_to_markdown,
            export_project_to_pdf,
            import_document_preview,
            import_document_commit,
            open_url,
            save_llm_config,
            load_llm_config,
            test_llm_connection,
            load_recent_works,
            record_recent_work,
            stop_driver_for_update,
            ai_orchestration::generate_ai_thinking,
            ai_host::ai_start_session,
            ai_orchestration::ai_send_message,
            ai_host::ai_cancel_message,
            ai_host::ai_end_session,
            ai_host::ai_resolve_reading_request,
            ai_host::ai_replay_history,
            ai_host::ai_replay_done,
            conversation_list,
            conversation_read,
            conversation_update_meta,
            latch_conversation_restrictions,
            conversation_save,
            conversation_delete,
            conversation_restore,
            conversation_set_on_demand_reading,
            conversations_using_document,
            conversation_on_demand_reading,
            chain_library::chain_library_load,
            chain_library::chain_create,
            chain_library::chain_save_version,
            chain_library::making_chain_ensure_for_conversation,
            chain_library::chain_set_active,
            chain_library::chain_rollback,
            chain_library::chain_deactivate,
            chain_library::chain_delete,
            chain_library::chain_rename,
            chain_library::engine::engine_library_read,
            chain_library::engine::engine_legacy_index,
            chain_library::engine::engine_preset_activate,
            chain_library::engine::engine_preset_deactivate,
            chain_library::engine::engine_preset_rename,
            chain_library::engine::engine_card_history,
            chain_library::engine::engine_card_restore,
            chain_library::engine::storage::ipc::making_creation_begin,
            chain_library::engine::storage::ipc::making_card_conversation_create,
            chain_library::engine::storage::ipc::making_card_conversation_list,
            chain_library::engine::storage::ipc::making_card_conversation_load,
            chain_library::engine::storage::ipc::making_card_conversation_save,
            chain_library::engine::storage::ipc::making_card_conversation_delete,
            chain_library::engine::storage::ipc::card_confirm_creation,
            chain_library::engine::storage::ipc::card_save,
            chain_library::engine::storage::ipc::card_copy,
            chain_library::engine::storage::ipc::card_delete,
            chain_library::engine::storage::presets::preset_create,
            chain_library::engine::storage::presets::preset_set_cards,
            chain_library::engine::storage::presets::preset_delete,
            chain_library::engine::storage::presets::preset_deleted_list,
            making_session::making_card_session_start,
            making_session::making_card_message_send,
            making_session::making_card_message_cancel,
            making_session::making_card_session_end,
            making_session::making_start_session,
            making_session::making_send_message,
            making_session::making_cancel_message,
            making_session::making_end_session,
            making_session::making_conversation_list,
            making_session::making_conversation_load,
            making_session::making_conversation_save,
            making_session::making_conversation_delete,
            trial_session::trial_send_message,
            trial_session::trial_card_start,
            trial_session::trial_card_cancel,
            chain_library::engine::storage::ipc::trial_card_list,
            trial_session::trial_cancel_message,
            trial_session::trial_authorization_respond,
            trial_session::trial_get,
            trial_session::trial_list_for_version,
            trial_session::trial_set_feedback
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    // 运行应用：退出时经 ai_host 优雅关停常驻驱动进程（design.md D3 生命周期表）。
    ai_host::run_app_with_driver_shutdown(app);
}
