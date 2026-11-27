export interface ProjectMetadata {
  name: string;
  created_at: string;
  updated_at: string;
  version: number;
}

export interface ProjectOpenResult {
  metadata: ProjectMetadata;
  tree: ContentTree;
}

export interface LlmConfig {
  api_base_url: string;
  /**
   * 仅当用户主动输入新密钥时携带；省略时后端复用钥匙串中的旧密钥。
   * 前端从不回填明文密钥。
   */
  api_key?: string;
  model: string;
  /**
   * 可选的单次生成 max_tokens 上限（add-agent-on-demand-reading 任务 8.1）：
   * 省略（空输入）= 维持驱动默认 131072；配置时必须是 1–1048576 的整数
   * （前端表单与后端校验同规则）。
   */
  max_tokens?: number;
}

/**
 * `load_llm_config` 的非敏感返回契约：不含明文 `api_key`，
 * 只回传服务地址、模型名与「是否已有已保存密钥」布尔值。
 */
export interface LlmConfigSummary {
  api_base_url: string;
  model: string;
  /** 已保存的可选 max_tokens 上限；未配置时省略。 */
  max_tokens?: number;
  has_api_key: boolean;
}

/** 作品打开后就绪的前端状态：路径、名称与整棵内容树。正文按需用 `read_document` 读取。 */
export interface ProjectTreeState {
  projectPath: string;
  projectName: string;
  tree: ContentTree;
  /** 由文件管理候选分配，两侧共同安装；不持久化。 */
  loadIdentity?: ProjectLoadIdentity;
}

/** Runtime identity of one project load; same path can have multiple loads. */
export interface ProjectLoadIdentity {
  projectPath: string;
  loadGeneration: number;
}

/** 仅用于一棵刷新候选；准备结束后复核，安装段不得 await。 */
export interface TreeRefreshAcceptance {
  isCurrent(): boolean;
  installPeer(): void;
  onAccepted?(): void;
}

/** 内容树节点类型：文件夹只负责组织，文档只负责写作。 */
export type NodeKind = "Folder" | "Document";

/** 内容树中的单个节点（后端 `ContentTreeNode` 的 serde 序列化契约）。 */
export interface ContentTreeNode {
  id: string;
  name: string;
  kind: NodeKind;
  /** 子节点 ID 列表（文档恒为空）。 */
  children: string[];
  /**
   * 文档级 AI 可见性（仅文档节点有意义；文件夹不保存该字段）。
   * 缺省按「允许 AI 查看」处理（旧作品迁移前 / 旧树无该字段）。
   */
  ai_visible?: boolean;
}

/**
 * 文档是否允许 AI 查看。字段缺省（旧树 / 迁移前）按允许处理；
 * 文件夹不拥有该语义，此判断只对文档节点有意义。
 */
export function isDocumentAiVisible(node: ContentTreeNode | null | undefined): boolean {
  return node === null || node === undefined || node.ai_visible !== false;
}

/**
 * 从内容树派生「不允许 AI 查看」的文档 ID 集合（controlled-story-read-visibility 集成点）。
 * 供讨论/会话层判定受限讨论与派发前复核使用；只统计文档节点（文件夹无该语义）。
 * 树为空 / 缺失时返回空集（不引入任何受限）。
 */
export function hiddenDocumentIdsFromTree(tree: ContentTree | null | undefined): ReadonlySet<string> {
  const ids = new Set<string>();
  if (!tree) return ids;
  for (const [id, node] of Object.entries(tree.nodes)) {
    if (node.kind === "Document" && !isDocumentAiVisible(node)) ids.add(id);
  }
  return ids;
}

/** 回收站中被删除的子树条目。 */
export interface RecycleBinEntry {
  root_id: string;
  original_parent: string | null;
  original_index: number;
  nodes: Record<string, ContentTreeNode>;
}

/** 整棵内容树结构（后端 `ContentTree` 的 serde 序列化契约）。 */
export interface ContentTree {
  root_children: string[];
  nodes: Record<string, ContentTreeNode>;
  recycle_bin: RecycleBinEntry[];
}

/**
 * 与具体编辑器控件解耦的选区快照。
 * 点击“召唤 AI”时冻结；`from/to` 为 Tiptap 有序选区位置，仅用于本次来源
 * 标识与界面锚定，不发送给模型、不持久化。`documentId` 是选区来源的文档 ID。
 * `projectPath` / `documentVersion` 为可选来源身份（作品 / 版本身份），由捕获时
 * 从作品上下文注入，供后端统一授权校验使用；缺省表示未附带身份。
 */
export interface SelectionSnapshot {
  documentId: string;
  selectedText: string;
  from: number;
  to: number;
  /** 来源作品身份（作品根路径），供后端统一授权校验。 */
  projectPath?: string;
  /** 来源文档的版本身份（内容派生），供后端版本校验。 */
  documentVersion?: string;
  /**
   * 冻结时捕获的当前文档规范化正文快照（`canonicalNotebookJson` 输出的合法 Tiptap JSON
   * 字符串）。与 `documentVersion` 同源：版本身份正是该快照的内容派生散列。
   * 无选区（直接提问不带选区）时缺省，后端不得把缺省当作必须项要求补齐。
   */
  bodySnapshot?: string;
}

/**
 * 选区材料可见性复核结果：前端在发送前用作品树的文档 `ai_visible` 事实复核。
 */
export interface SelectionVisibilityCheck {
  /** 是否允许发送该选区材料。 */
  allowed: boolean;
  /** 拒绝时的中文提示；不得包含隐藏文档名称、ID 或路径。 */
  deniedMessage?: string;
}

export type GenerateAiErrorCode =
  | "configuration_required"
  | "authentication"
  | "timeout"
  | "network"
  | "request_too_large"
  | "service"
  | "invalid_response"
  | "document_not_visible"
  | "story_recovery_required"
  | "conversation_busy"
  | "capacity_exceeded";

/**
 * 生成错误的稳定契约。前端只依据 `code` 切换状态，不解析 `message`。
 * `message` 是经过安全清洗、不含 API Key / Authorization / 请求正文 / 完整远端响应的中文说明。
 */
export interface GenerateAiError {
  code: GenerateAiErrorCode;
  message: string;
}

export interface GenerateAiMessage {
  role: "user" | "assistant";
  content: string;
}

export type GenerateAiRequest =
  | {
      kind: "summon";
      /** 冻结的选区材料；召唤没有用户输入的问题文本，前端不伪造默认问题。 */
      selected_text: string;
      document_id?: string;
      project_path?: string;
      document_version?: string;
      /** 未保存正文快照（`canonicalNotebookJson` 输出）；与 `document_version` 同源。 */
      snapshot?: string;
      /**
       * 结构化选区范围（ProseMirror 文档位置，fix-ai-and-making-usability D4）：
       * 与来源身份一起携带，供后端在授权结构化材料上按前端同源语义派生选区；
       * 不是 canonical JSON 字符串偏移。有选区且有来源身份时必带。
       */
      selection_from?: number;
      selection_to?: number;
      /** 关注文档身份（阶段五 A：后端据此组装关注文档现场材料 + 目录投影 + 检索）。 */
      focus_document_id?: string;
      /** 关注文档所属作品根路径（与 `focus_document_id` 一起透传）。 */
      focus_project_path?: string;
      /** 关注文档版本身份（内容派生散列，仅在附带快照时一起透传）。 */
      focus_document_version?: string;
      /** 关注文档未保存快照（`canonicalNotebookJson` 输出）；仅当关注文档是当前编辑器文档且未保存时透传。 */
      focus_snapshot?: string;
    }
  | {
      kind: "follow_up";
      selected_text: string;
      /**
       * 追问来源：`direct_question`（直接提问首轮成功后进入统一对话）；
       * 召唤来源默认省略。
       */
      origin?: "direct_question";
      /** 来源文档身份（与首轮一致，从冻结锚点/首轮材料透传）。 */
      document_id?: string;
      /** 来源作品身份（作品根路径，从冻结锚点/首轮材料透传）。 */
      project_path?: string;
      /** 来源文档的版本身份（内容派生，从冻结锚点/首轮材料透传）。 */
      document_version?: string;
      messages: GenerateAiMessage[];
      /** 首轮冻结时捕获的未保存正文快照（追问增量发送时随请求保留）。 */
      snapshot?: string;
      /** 结构化选区范围（ProseMirror 文档位置）；见 `summon` 同名说明。 */
      selection_from?: number;
      selection_to?: number;
      /** 关注文档身份（阶段五 A：后端据此组装关注文档现场材料 + 目录投影 + 检索）。 */
      focus_document_id?: string;
      /** 关注文档所属作品根路径（与 `focus_document_id` 一起透传）。 */
      focus_project_path?: string;
      /** 关注文档版本身份（内容派生散列，仅在附带快照时一起透传）。 */
      focus_document_version?: string;
      /** 关注文档未保存快照（`canonicalNotebookJson` 输出）；仅当关注文档是当前编辑器文档且未保存时透传。 */
      focus_snapshot?: string;
    }
  | {
      kind: "direct_question";
      /** 必填的直接提问。 */
      question: string;
      /** 可选选区重点材料；无选区时省略。 */
      selected_text?: string;
      document_id?: string;
      project_path?: string;
      document_version?: string;
      /** 未保存正文快照（`canonicalNotebookJson` 输出）；无选区直接提问时缺省。 */
      snapshot?: string;
      /** 结构化选区范围（ProseMirror 文档位置）；见 `summon` 同名说明。 */
      selection_from?: number;
      selection_to?: number;
      /** 关注文档身份（阶段五 A：后端据此组装关注文档现场材料 + 目录投影 + 检索）。 */
      focus_document_id?: string;
      /** 关注文档所属作品根路径（与 `focus_document_id` 一起透传）。 */
      focus_project_path?: string;
      /** 关注文档版本身份（内容派生散列，仅在附带快照时一起透传）。 */
      focus_document_version?: string;
      /** 关注文档未保存快照（`canonicalNotebookJson` 输出）；仅当关注文档是当前编辑器文档且未保存时透传。 */
      focus_snapshot?: string;
    };

/**
 * 一轮自动取材的最小出处元数据（阶段五 A）：只含文档身份 / 类型 / 版本 / 匹配词，
 * 不复制正文。由后端 `assemble_round_context` 产出并随生成结果返回。
 */
export interface RoundProvenanceEntry {
  document_id: string;
  material_type: string;
  version: string;
  matched_term?: string;
  /** 关注文档现场材料是否来自未保存快照（仅 `focus_document` 有意义）。 */
  from_unsaved_snapshot?: boolean;
  /** 本轮跨文档检索结果状态（挂在 `focus_document` 条目上）：`hit` / `not_found` / `no_query_terms`。 */
  search_status?: string;
  /** 本轮检索是否达到输出硬上限（本次检索受限，非全量检索）。 */
  search_limited?: boolean;
}

/**
 * 一轮链路轮次引用（历史字段，add-making-module-core 任务 7.7，字段名按锁定
 * 契约不可变）：讨论档案记录级 `chain_rounds` 条目的形状。阶段 2.9
 * （rework-prompt-engine-cards design D13）起停写停显：成功轮不再生成该记录，
 * 结果载荷不再回传；此类型仅用于旧档案字段的读取与整档保存时的原样携带
 * （显示层不再消费）。
 */
export interface ChainRoundRef {
  /** 所属轮次（首轮为 0，与 `MaterialProvenance::turn_index` 同一约定）。 */
  turn_index: number;
  chain_id: string;
  /** 链路名称快照（链路日后删除，历史记录仍可读）。 */
  chain_name: string;
  /** 版本序号（「第 N 版」显示用）。 */
  version_index: number;
  /**
   * 该轮冻结的链路版本是否含卡（allow-empty-chain）：仅 `false` 表示零卡轮次，
   * 显示层据此不显示「本轮链路」行；`undefined`／`true` 一律按有卡处理
   * （旧档案无字段＝有卡，与后端 serde default=true 对齐）。
   */
  has_cards?: boolean;
}

/**
 * AI 生成命令的窄返回。命令始终成功返回该枚举，
 * 便于前端在不依赖 Tauri 错误序列化细节的情况下区分成功与失败。
 * `chain_round` 回传字段已随阶段 2.9（design D13）移除：成功轮不再生成
 * 链路轮次记录，旧档案既有 `chain_rounds` 字段由档案层原样保留。
 */
export type GenerateAiResult =
  | {
      ok: true;
      content: string;
      provenance?: RoundProvenanceEntry[];
      sent_confirmed?: boolean;
    }
  | { ok: false; error: GenerateAiError };
