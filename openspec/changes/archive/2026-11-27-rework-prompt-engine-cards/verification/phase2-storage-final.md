# 阶段二 Rust 存储验证 · 2026-11-27

在 Windows 执行 `cargo test --manifest-path src-tauri/Cargo.toml --lib chain_library::engine::`，16 项通过，0 项失败，565 项被过滤。每个用例使用独立的临时目录，创建会话、草稿、预设与旧档案均为合成数据。

| 用例 | 检查的磁盘结果与返回值 |
| --- | --- |
| `simultaneous_confirmations_share_one_id_and_stale_save_cannot_overwrite` | 两线程同时确认同一会话，返回同一张卡。两个修改请求再持同一起草基线写入，只有一个成功，另一个收到基线变化提示。磁盘历史只有一条。 |
| `recover_each_confirmation_boundary_and_keep_unconfirmed_session` | 分别构造确认意图已写、当前原文已写、会话已归属三个中断点。读取库后均得到 `card-7`，已确认的暂存文件清除，已归属会话的更新仍在。重复确认得到原编号，未确认会话继续留在暂存目录。 |
| `deletion_guards_late_writes_and_reserves_id_after_counter_loss` | 旧基线不能删除改名后的卡。删除后保存草稿和回到历史均报告已删除，迟到的会话保存返回丢弃状态。带删除记录的首存意图保留于暂存目录并返回提示。移除编号计数文件后，新卡仍跳过已删编号。 |
| `preset_tombstone_precedes_cleanup_and_protects_legacy_archives` | 删除卡时拒绝过时的受影响名单。删除预设后可读回原名，迟到的改名、启用被拒；卡与旧试问文件保留，在用指针清除。 |

新增操作入口位于 `ChainLibraryStore`。启动恢复沿用 `engine_library_read()` 的 `warnings`。中断用例以实际文件构造中间状态。桌面进程强杀演练和全仓门禁由主助手总验。
