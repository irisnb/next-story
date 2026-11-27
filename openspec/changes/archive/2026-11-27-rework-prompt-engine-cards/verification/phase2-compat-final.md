# 阶段二兼容性补验与命令目录 · 2026-11-27

## 2.8 旧发布构建拒读 v3

本机保留了 11 月 14 日的 Windows release 产物。`target/release/next-story.exe` 的产品版本为 `0.2.2`，同目录构建的 `deps/libnext_story_lib.rlib` 的 SHA-256 为 `94DF8FE9880A594C73F091BB1A2084D9E47E7085C20DFE7E04816C9506BD6662`。用 `rustc --extern` 将探针链接到这份已编译的旧库，直接调用旧构建的 `ChainLibraryStore::load`，工作目录指向独立临时副本。[旧发布构建探针](verify-old-release.rs)

1. 正对照读取预检留存的 v2 普通副本，结果为 `release-read-v2`。
2. 当前隔离桌面用同源副本执行迁移，确认磁盘 `chains.json.format_version == 3`。将整树再次复制进临时目录供旧探针读取，返回 `UnsupportedFormat(3)`。拒读前后比对相对路径、目录项和各文件 SHA-256，全树一致。
3. 当前实现的迁移测试组 `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib chain_library::migration_v3::tests --quiet` 返回 10 通过、1 个显式演练入口忽略。通过项包含高版本拒读、同类型同名卡保守配对和存量空字段恢复。

## 2.14 旧记录桌面只读回看

在独立桌面 `com.nextstory.phase217` 中，经「提示词引擎 → 预设库 → 旧记录」逐个打开列表中的 9 项。将详情实际渲染的整段文本与源档预期显示文本逐字作摘要比对，9/9 相符。问答正文、标题和档案文件名均未进入输出。[桌面验证脚本](verify-compat-desktop.mjs)

| 来源 | 数量 | 核对结果 |
| --- | ---: | --- |
| 预检留存的真实 v2 普通副本 `conversations/` | 8 | 逐轮核对角色、顺序和全文。 |
| 旧结构合成试问 | 1 | 真实副本的 `trials/` 为空。补入一条归属已删除预设的试问，核对预设名、问题、回复及反馈全文。 |
| 合成损坏会话 | 1 | 列表显示指向该样本的读取警示，其余 9 项可打开。 |

打开详情期间只读弹层内的输入框、文本域和可编辑元素计数为零。回看前后，迁移库整树清单及预检输入清单各自一致。临时探针目录与补验桌面目录已清理，用户原有窗口 PID 35156 保持运行。本次模型请求为零。备份、历史恢复和回滚的磁盘证据见[迁移记录](phase2-migration-drill.md)和[桌面记录](phase-2-writing-desktop.md)。

## 2.10 当前命令与后续接口目录

阶段二引擎页面通过 `src/making/engine-api.ts` 调用以下 7 个 `engine_*` 命令。名称与参数已对照 `src-tauri/src/chain_library/engine.rs` 和 `src-tauri/src/lib.rs` 的注册清单。

| 前端封装 | 已注册命令 | 参数与用途 |
| --- | --- | --- |
| `read` | `engine_library_read` | 无参数，读取卡、预设、在用指针及警示。 |
| `legacyIndex` | `engine_legacy_index` | 无参数，返回旧档索引和读取警示。 |
| `activate` / `deactivate` | `engine_preset_activate` / `engine_preset_deactivate` | 启用传 `presetId`，停用无参数。 |
| `rename` | `engine_preset_rename` | `presetId, name`，修改预设名称。 |
| `history` | `engine_card_history` | `cardId`，读取该卡历史。 |
| `restore` | `engine_card_restore` | `cardId, seq, baseline`，以起草基线校验恢复目标。 |

上述七条已注册。`read` 返回 `EngineLibrary`，`legacyIndex` 返回 `{records,warnings}`，启停和改名返回 `void`，`history` 返回 `CardHistoryEntry[]`，`restore` 在 Rust 端返回 `CardCurrent`。读取损坏或超限、目标缺失、恢复基线过时均以中文原因拒绝。启用超限时返回总字数与上限，保留原在用状态。旧记录详情沿用 `making_conversation_load` 和 `trial_get`。阶段二页面的库读写走 `src/making/engine-api.ts`，该封装复用 `project-api.ts` 的 `InvokeFn`。

### 阶段三、四 IPC 定稿约定

下表定义后续阶段须注册的 Tauri 命令。已有 `ChainLibraryStore` 的首存、修改、删除和恢复方法可供命令调用，注册情况以上述七条为准。顶层入参用 camelCase，嵌套对象和返回字段用 snake_case。拒绝调用时返回可显示的中文错误。读取列表时可跳过的坏档随 `warnings:string[]` 告知。单文件读写上限 1 MiB。所有修改按稳定编号在库锁内执行。

- `Draft` 含 `slot_type`、`name`、`body` 和做法卡的 `use_when`、`avoid_when`。类别固定为 `posture` 或 `requirement`。新草稿卡名、正文必填，正文最多 2000 字。做法卡两项情形必填且合计最多 400 字。说法卡省略两项。
- `Impact` 为 `{preset_ids:string[],active_preset_id:string|null}`，取自打开确认时的引用名单及在用状态。`baseline` 为起草所据的完整 `CardCurrent`。确认时若目标或影响发生变化，停止并保留候选，供用户重新确认。
- `owner` 为 `{kind:'pending'}` 或 `{kind:'card',card_id:string}`。`Session` 含 `id,title,slot_type,created_at,updated_at,turns` 和可空的 `card_id`。`Summary` 省略 `turns`。时间使用 RFC3339。同一会话的整档保存与试问归档按发起顺序串行。下表的 `void` 表示成功无载荷。

### 阶段三 · 单卡和会话

| 命令与顶层入参 | 成功返回 | 调用与失败边界 |
| --- | --- | --- |
| `making_creation_begin({slotType,title})` | `Session` | 创建未绑定暂存档案，后端生成会话编号。未确认时只续聊。 |
| `making_card_conversation_create({cardId,title})` | `Session` | 为现存卡新开独立会话。卡已删则拒绝。 |
| `making_card_conversation_list({owner})` | `{records:Summary[],warnings:string[]}` | 列出该卡的会话或待续的暂存会话。空组返回空数组。 |
| `making_card_conversation_load({owner,conversationId})` | `Session` | 校验所属对象并读取全文。缺失、归属不符、坏档或超限报错。 |
| `making_card_conversation_save({owner,conversationId,title,turns})` | `{state:'saved'\|'discarded_deleted'}` | 只保存原归属的会话。卡已删则丢弃迟到保存。已确认归属的暂存档拒绝迟到覆盖。 |
| `making_card_conversation_delete({owner,conversationId})` | `void` | 确认后删除指定档案。放弃暂存同时放弃其确认意图，已分配编号保留。 |
| `card_confirm_creation({conversationId,draft})` | `CardCurrent` | 仅显式确认调用。先持久化目标编号、完整草稿和确认时间，再建卡、归属会话、清暂存。重试返回原卡。意图冲突或目标已删则保留暂存并说明原因。 |
| `card_save({cardId,baseline,impact,draft})` | `CardCurrent` | 校验草稿和确认基线。一致内容幂等，变更先写历史再替换当前原文。删除墓碑优先于保存。 |
| `card_copy({cardId,baseline})` | `CardCurrent` | 核对来源后复制当前原文，新编号、原类别、空历史和空会话。来源已删或已变则拒绝。 |
| `card_delete({cardId,baseline,impact})` | `void` | 核对确认影响，先原子写删除记录，再删卡目录和各预设引用。删除记录写失败即中止。后续步骤中断由启动自检补完。 |

历史列表继续调用 `engine_card_history`。阶段三保存影响确认接线时，`engine_card_restore({cardId,seq,baseline,impact})` 沿用已注册命令，新增 `impact` 供锁内核对，成功仍返回恢复后的 `CardCurrent`。序号缺失、目标已删或确认失效均拒绝。卡详情、引用名单和浏览切换用 `engine_library_read` 的快照，浏览不触发写操作。

| 阶段三生成命令与入参 | 成功返回 | 调用与失败边界 |
| --- | --- | --- |
| `making_card_session_start({owner,conversationId})` | `{session_id:string}` | 按归属打开调整会话。仅新会话经发送通道附上本卡现状，附言失败可继续聊天。重开放行普通历史，排除试问轮。 |
| `making_card_message_send({sessionId,requestId,text,mode})` | `{request_id:string}` | `mode='chat'` 只聊天，`'draft'` 才解析单卡候选。受理后按所属请求流式返回增量及一个终态。类别不符、失败或取消时保留既有候选。保存另需确认。 |
| `making_card_message_cancel({sessionId,requestId})` / `making_card_session_end({sessionId})` | 各为 `void` | 分别取消指定生成、结束驱动会话。校验身份，迟到事件不应用到新请求，会话档案保留。 |

### 阶段四 · 预设名单与试问

| 命令与顶层入参 | 成功返回 | 调用与失败边界 |
| --- | --- | --- |
| `preset_create({name,cardIds})` | `EnginePreset` | 后端分配稳定编号。名称必填，名单按传入顺序保存，允许空数组。重复、缺失或已删卡返回错误。 |
| `preset_set_cards({presetId,baselineCardIds,cardIds})` | `EnginePreset` | 原名单须与基线逐项同序。一次替换勾选和排序，移出只删引用。预设已删、名单冲突或目标卡无效均拒绝。12000 字合计只在启用时检查。 |
| `preset_delete({presetId})` | `void` | 先记录稳定编号、原名和删除时间，写失败中止。再删除组合并清除其在用指针，卡与旧档案保留。已删预设的迟到修改拒绝。 |
| `preset_deleted_list({})` | `{records:{preset_id:string,name:string,deleted_at:string}[]}` | 只读删除索引，供旧记录显示原名。缺文件返回空数组，损坏或超限报错。 |
| `trial_card_start({owner,conversationId,requestId,question,draft,focus})` | `{request_id:string}` | 只接受用户过目并明确发起的问题。`draft:Draft|null` 优先，无草稿取本卡原文，两者皆无则拒绝。`focus` 含当前项目、关注文档编号及可空的未保存编辑快照，宿主在项目锁内校验身份、可见性与快照并只读取材。缺项目、缺关注文档、归属不符或材料不可读均报错。按全局生成上限准入。 |
| `trial_card_cancel({conversationId,requestId})` | `void` | 只取消指定会话的这一轮。流式事件携带会话和请求编号，成功、失败、取消均有明确终态，驱动崩溃不重发。 |
| `trial_card_list({cardId})` | `{records:{conversation_id:string,turn_index:number,question:string,answer:string}[],warnings:string[]}` | 从本卡各会话聚合 `kind='trial'` 的问答，只读。卡缺失报错，单个会话损坏随警示返回。 |

试问草稿仅供该次注入。宿主使用固定身份、红线、单张所试卡和当前关注文档，关闭目录、检索、补读和 story 工具。模型调用或归档失败均如实返回。成功问答在原会话归档一份，只存问答文本和最少轮次状态。材料、快照及出处只在当次请求内使用。重开、崩溃重放和摘要均排除试问轮。旧 `trial_get` 只读历史证据，新试问没有独立重放入口。
