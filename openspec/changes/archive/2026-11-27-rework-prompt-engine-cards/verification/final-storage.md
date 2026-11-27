# 5.1、5.2、5.6 隔离复验 · 2026-11-28

工作树基线 `f84965dcd072cd904ce2d1a26e27529b3afe3f6f`，未提交改动包含当前存储实现，包版本 `0.2.2`。当前工作树重新编译的 Rust 单测程序 SHA-256 为 `1C4AC0005560307386AAC49CB6141D6AD08DD94B10B887E192F676AF8AF20352`。进程演练探针链接第四阶段最终隔离构建的 `libnext_story_lib.rlib`，摘要 `22C1EAFA590477D13A7E0867E42E076F56A4E7EAFC98EBCF4041DB57430185C9`。仓库写入限于本组 verification 文件。数据读自阶段二留存副本，演练写入新建临时目录。无 git 提交、历史改写或正式库操作。

## 5.1 迁移、冲突与数据回滚

| 场景 | 本轮执行和判定 |
|---|---|
| 模式判定与选版 | `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib chain_library::`，77 通过、0 失败、1 个专用演练入口随后单跑。覆盖空库、已迁移、异常高版本、损坏与超限、混合布局冲突。在用链按在用版，其余按最新版。`conservative_history_pairs_same_type_and_name_by_relative_order` 检查同类型同名按次序配对。逐用例见 `final-storage-tests.log`。 |
| 兼容四形 | `legacy_empty_fields_migrate_verbatim_and_migrated_history_restores`、`zero_version_chain_migrates_to_named_empty_preset` 等合成盘例通过。覆盖空正文、空 avoid_when、缺类型和零版，折算历史可恢复。 |
| 旧库副本 | 单设 `NEXT_STORY_MIGRATION_DRILL_SOURCE` 指向 `%TEMP%/opencode/phase2-rehearsal-20261127T112533Z/making-module`，运行 `--lib migration_drill -- --ignored --nocapture`，1/1 通过。9 个输入文件，2 个预设、1 张卡、1 条历史、8 个旧会话、0 个旧试问，备份目录含报告和原主文件。输入全树 SHA-256 清单摘要 `2db78219382eb8ad288cc53411953fd75fe1dd9ed06eba5fd8a2576bef3a091e`，与阶段二一致。 |
| 提交前强杀与重跑 | `python .../verification/final-storage-run.py`。出现 cards 目录后杀迁移子进程，退出码 1，v2 原文件和标记在位。另起进程，清除残留哨兵，得到 v3、1 份备份、预期卡和历史数量。 |
| 提交后残标记、手动恢复冲突 | 在已提交的磁盘树补放标记后重跑，只有标记消失。手动恢复 v2 并留下非空 cards、无标记，迁移报 `ModeConflict`，拒绝前后全树逐项相同。 |
| 备份回滚 | 移除副本内新布局，从迁移备份恢复主文件。独立旧发布库重新读出 v2 的 2 个预设、合计 8 个版本。除留存的备份目录外，整树路径和文件 SHA-256 与输入一致。 |
| 旧档与缺口 | 当前构建的 `legacy_index_reads_all_archives_and_reports_bad_files` 通过。真实副本没有旧试问。旧会话、已删旧试问和未归属详情的逐项桌面证据来自阶段二及最终 4.8（`phase2-compat-final.md`、`p48-authorized-desktop.md`）。本轮未在迁移后的同一桌面副本逐条打开这些详情。 |

## 5.2 代码回滚与数据回滚分开验证

本 change 尚未提交。创建干净的 detached HEAD worktree 核对旧基线，结束后正常移除。执行端采用阶段二留存的独立旧 Windows release 库，`src-tauri/target/release/deps/libnext_story_lib.rlib` 的 SHA-256 为 `94DF8FE9880A594C73F091BB1A2084D9E47E7085C20DFE7E04816C9506BD6662`。独立探针 `final-storage-old.rs` 直接链接此旧库。首次编译用了内部函数名，改用公开项目入口后通过。

1. **仅切旧代码，保留迁移后数据**。同一旧探针先读出 v2 正对照，再在 v3 上读到原样错误「链路库文件由更新版本创建（格式版本 3），当前应用无法安全读取，请先升级应用」。同一进程随后创建合成项目、重开内容树并读取初始文档成功。v3 库全树读前读后完全相同。
2. **再回滚数据**。恢复备份后用相同旧程序读出 `v2 presets=2 versions=8`，磁盘回到上述输入清单。
3. **范围**。旧工作树用于基线核对，实际执行的是独立旧 release 后端。旧桌面写作页输入、保存、重开与回滚后预设页显示尚无本轮界面证据。未执行 `git revert`。

## 5.6 并发、中断和冲突

| 核对点 | 实际结果与证据边界 |
|---|---|
| 在途冻结 | 单跑 `engine_card_switch_takes_effect_next_round_and_frozen_value_is_stable` 通过，冻结结果在切换后保持，下轮读取新状态。本轮没有在真实生成尚未结束时操作桌面改写同卡正文。 |
| 历史先行与首存强杀 | `crash_window_between_history_and_current_is_tolerated` 通过。首存另用 `final-storage-phase3-interrupt.exe` 真杀，首次捕获已确认意图、原文尚未落地的边界，退出码 1。其余两个边界由磁盘重建。三者重开与重试均只得一张卡、一个归属会话。删除后重试不复活。历史先行的修改保存窗口用构造现场验证。 |
| 同刻保存与迟到写入 | `simultaneous_confirmations_share_one_id_and_stale_save_cannot_overwrite` 和删除保护用例通过。共享库锁的两个线程持同一基线，只有一个变更落盘。实际双桌面窗口同刻点击、迟到窗口可见候选仍可复制，未在本轮复点。此前界面记录见 `phase3-resume-conflict.md`。 |
| 改名失败再试 | 新链接的 `final-storage-card-folder-drill.exe` 以 Windows 目录句柄阻止改名，保存仍成功，按编号读到新正文，预设引用不变。松锁后再次保存，目录改名成功。 |
| 重复编号 | `two_folders_for_one_id_report_conflict_without_writing` 通过，重复目录报冲突并保留现场。该用例证明拒写，未在本轮执行操作者排除多余目录后的恢复演练。 |

首轮直接调用两个历史 Python 入口时，它们使用默认旧探针。本报告的强杀、重跑和回滚结果取自再次执行的 `final-storage-run.py`，它明确选择本轮新链接的二进制。该次全部断言通过，退出码 0。`final-storage-tests.log` 开头的 PowerShell `NativeCommandError` 来自 Cargo 进度写到 stderr，最终测试汇总为零失败。任务勾选由主助手验收。
