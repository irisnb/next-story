# 阶段二自动门禁与清单核对 · 2026-11-27

在 Windows 工作区执行 `cargo fmt --manifest-path src-tauri/Cargo.toml`，整理了 `chain_library/{card_store,engine,migration_v3}.rs` 和 `llm_config/mod.rs`。首次 `npm run check` 在 Clippy 的 `empty_line_after_doc_comments` 停止。清理 `conversation_store.rs` 内已删除函数的遗留文档注释后，从头重跑 `npm run check`，十步全部通过。Rust 库测试 573 项通过、2 项忽略，各集成测试组零失败，另有 3 项忽略。本次运行未启动默认应用。

| 已勾选 | 核对依据 |
| --- | --- |
| 2.1、2.4、2.5 | 删除记录落盘后，即使计数文件丢失也跳过已删编号。并发确认复用同一编号，同基线并发修改只产生一条历史。草稿保存、会话归属与历史恢复均覆盖迟到写入。[存储专项](phase2-storage-final.md) |
| 2.7 | `engine` 自检测试核对悬空指针和名单的磁盘修复、损坏和双目录报错。首存三个中断点均复用原编号，未确认及目标已删的会话保留于暂存目录。`making-engine.test.ts` 核对顶部提示去重、刷新保留和手动关闭。[存储专项](phase2-storage-final.md) |
| 2.8 | 旧发布库探针读 v2 成功，读迁移副本返回 `UnsupportedFormat(3)`，拒读前后全树一致。[兼容专项](phase2-compat-final.md) |
| 2.14 | 隔离桌面逐字回看 8 个真实旧会话和 1 个合成旧试问，另一个损坏样本产生可见警示。副本原试问目录为空。迁移边界由隔离夹具补验，备份、历史恢复和旧构建拒读有独立磁盘核对。[兼容专项](phase2-compat-final.md) · [迁移记录](phase2-migration-drill.md) · [写作桌面记录](phase-2-writing-desktop.md) |
| 2.2、2.3 | `card_store` 隔离用例覆盖 Windows 安全化、路径预算、稳定编号定位、旧目录名下保存并重试改名、重复编号目录报错。`engine` 迁移读取用例核对预设名单中的卡编号。 |
| 2.6 | `migration_v3` 用例覆盖选版、零版、存量字段、同名配对、迁移中断状态和墓碑重入。真实副本的备份及磁盘核对见 [迁移演练](phase2-migration-drill.md) 和 [隔离桌面记录](phase-2-writing-desktop.md)。 |
| 2.9 | 新库冻结读取、下一轮切换、旧字段容忍与停写的回归通过，驱动字段与挂载顺序测试通过。隔离桌面在 HTTP 请求处逐字核对了恢复后的卡，详见 [写作侧记录](phase-2-writing-desktop.md)。 |
| 2.13 | 总门禁通过，包含 `legacy_index_reads_all_archives_and_reports_bad_files` 和前端三组旧记录的只读打开用例。 |
| 2.17 | 历史恢复、真实带卡写作轮次、用户桌面点验、卡目录改名及以下两项本机桌面补验通过。[真实模型记录](phase-2-writing-desktop.md) |
| 2.15 | 提交前强杀后重跑成功。重建提交后残留标记的现场，重跑只删标记。无标记的混合布局返回 `ModeConflict`，拒绝前后全树清单一致。[迁移演练](phase2-migration-drill.md) |
| 2.16 | 从迁移备份恢复后，旧格式读端读出 2 个预设、8 个版本。除保留的备份目录外，全树与输入副本一致。[回滚磁盘核对](phase2-migration-drill.md) |

| 本轮勾选 | 专项证据和适用范围 |
| --- | --- |
| 2.10 | 七条已注册命令逐一对应前端调用。阶段三卡与会话、阶段四名单与试问的命令名称、参数、返回和失败行为已定稿。小窗实测覆盖现有读库、浏览和只读旧档路径。[接口目录](phase2-compat-final.md) · [小窗复测](phase2-window-final.md) |
| 2.11 | 正式桌面客户区 1024×670，document/body 均保持视口尺寸。两类卡各 30 张、60 个预设和三组各 30 条旧记录均可滚到末项并打开。结果、正文和详情在各自容器内滚动，关闭后返回预设页。[小窗复测](phase2-window-final.md) |
| 2.12 | 正式桌面选中未在用预设时主按钮显示 `启用「窗口预设9」`。在用状态下显示「停用当前预设」。预设名单按类只读查看。状态条区分未启用、启用空名单与启用有卡名单。`making-engine` 用例核对启用取消和失败路径，`activate_validates_total_limit_and_keeps_current_active` 核对总数、12000 上限及原在用指针。[小窗复测](phase2-window-final.md) · [启停桌面记录](phase-2-writing-desktop.md) |

阶段二 2.1–2.17 全部已有勾选及对应记录，交主助手验收。阶段三、四按定稿接口继续实施。

### 本轮最终门禁

运行中的验收窗口占用默认 `target/debug/next-story.exe`。改用 `CARGO_TARGET_DIR=src-tauri/target/phase2-final` 的绝对路径从头执行 `npm run check`，十步全部通过，退出码 0。Rust 库测试 579 项通过、2 项忽略，各集成组零失败，另有 3 项忽略。`openspec validate rework-prompt-engine-cards --strict` 通过。

### 2.17 用户桌面点验与独立存储演练

- **启停后实际载荷**。独立桌面 `com.nextstory.phase217` 通过 Tauri 命令启用合成预设，发送首轮，再停用预设，在同一会话发送追问。本机 HTTP 接收器共收到两个请求。第一个请求的系统消息逐字包含卡名、适用条件和正文，第二个请求全包均无卡正文标记。两轮均核对了对应问题和模拟发送回执。
- **重开旧讨论**。通过 WebView 自动操作进入合成项目的写作页，从讨论列表打开含 `chain_rounds` 的档案，核对已存回答可见，展开「本次参考了什么」后可见轮次材料，面板内无「本轮预设」行或旧预设名称。重读磁盘，旧记录的轮次、预设编号、名称、版本及 `has_cards` 全部等于原值。本次外部模型请求为零，单独的演练进程和数据目录已清理，原验收窗口仍在运行。[演练脚本](phase217-local.mjs)

- **用户点验**。在隔离验收项目的提示词引擎中，说法卡与做法卡的导航均能进入对应卡片，预设库「旧记录」可打开并阅读正文，启用「验收预设乙」后在用状态显示正确。用户确认以上三项正常。
- **独立存储演练**。在 Windows 临时库迁移并启用只引用一张合成卡的预设，调用真实 `save_card` 将卡从 `First` 改名为 `Second`，确认旧目录消失、新目录含 `current.json`。随后以不共享删除的句柄打开目录，实际阻止目录重命名，再保存为 `Third`。保存成功，目录仍为 `Second`，`load_current` 按原编号读出完整的新原文。释放句柄、原样再保存后，目录更新为 `Third`。受阻期间和重试成功后，均核对 `preset.json` 逐字节一致，`snapshot_engine_cards` 仍读到同一名单中的新卡名。探针退出码 0，临时库清理成功。[演练源码](card-folder-drill.rs)
