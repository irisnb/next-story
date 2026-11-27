# 阶段三 Rust 存储与会话接口回归

2026-11-27 在 Windows 工作区执行 `cargo test --manifest-path src-tauri/Cargo.toml --workspace --lib --quiet`。共 585 项，583 项通过，0 项失败，2 项忽略，0 项被过滤。

## 已核对

- `src-tauri/src/lib.rs` 的生产 `tauri::generate_handler!` 注册了 10 个 `engine::storage::ipc` 命令和 4 个卡会话生成命令。`making_session.rs` 通过 `pub use single_card::*` 导出生成命令。测试构建成功解析了这些注册路径。
- `serde_accepts_legacy_and_tagged_turns_with_card_owner` 使用生产类型读取 JSON。缺少 `kind` 的旧轮次得到 `None`，显式 `kind="trial"` 得到原值。卡归属对象接受 `card_id`，将嵌套字段误写为 `cardId` 的输入按预期被拒绝。
- `card_sessions_reopen_independently_and_copy_has_no_archives` 在临时库保存带 `kind="chat"` 的轮次，重建存储实例后按原会话读回，逐轮比对通过。用例还覆盖同卡多会话隔离、跨卡读取拒绝、复制卡的空历史和空会话、过时影响名单拒绝保存，以及会话删除后的迟到写入。

## 留给集成验收

本轮验证覆盖 Rust 注册路径、字段解析与磁盘读写。桌面 WebView 实际发起命令时的顶层参数、真实生成事件回传、退出桌面进程后重开会话，以及首存中途强杀后的恢复，仍需相应的集成演练证据。
