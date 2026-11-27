# 3.2 首存中断演练 · 2026-11-27

Windows 临时目录内运行链接当前 `next_story_lib` 的独立进程。每次确认、启动自检、重试及删除均通过生产 `ChainLibraryStore` 执行。探针要求工作目录位于 `%TEMP%/opencode` 下且具有合成夹具标记。所有会话数据由脚本新建。[探针](phase3-interrupt.rs) · [演练脚本](phase3-interrupt.py)

| 中断位置 | 本次取得现场的方式 | 新进程结果 |
| --- | --- | --- |
| 确认意图已写，尚未写入 `current.json` | 第一次尝试捕获暂存文件的原子替换，强杀正在执行 `confirm_creation` 的进程，退出码 1。读回确认意图的目标为 `card-1`。 | 自检返回 1 张卡、1 条提示。重复确认仍返回 `card-1`。再次自检返回 1 张卡、0 条提示。 |
| `current.json` 已写，会话尚未归属 | 模拟。复制已恢复的临时树，放回强杀现场的暂存文件原始字节，移除归属会话目录。 | 同上。 |
| 会话已归属，暂存尚未清除 | 模拟。复制已恢复的临时树，保留当前卡和归属会话，放回同一暂存文件。 | 同上。 |

三个现场均核对磁盘仅有一份 `current.json` 和一份归属会话。卡编号、会话编号、正文和会话标题均吻合，暂存已清空，历史条目为零。

未确认对照组在自检前后保留逐字节相同的暂存档，卡数和提示数均为零。删除对照组先经生产入口删除 `card-1`，再放回强杀时留存的意图。自检返回零卡、一条提示，显式重试报告「已删除」。删除记录仍含 `card-1`，暂存内容逐字节一致。

复跑时先执行 `cargo build --manifest-path src-tauri/Cargo.toml --lib`。用 `rustc --edition 2021` 编译同目录的 Rust 探针，`--extern next_story_lib=src-tauri/target/debug/libnext_story_lib.rlib`，添加 `-L dependency=src-tauri/target/debug/deps` 及本机 Cargo 缓存 `windows_x86_64_msvc-*/lib`、WebView2 x64 原生库的 `-Lnative` 路径。输出到 `%TEMP%/opencode/phase3-interrupt.exe`，再运行 `python openspec/changes/rework-prompt-engine-cards/verification/phase3-interrupt.py`。本次脚本退出码 0，临时数据树已清除。
