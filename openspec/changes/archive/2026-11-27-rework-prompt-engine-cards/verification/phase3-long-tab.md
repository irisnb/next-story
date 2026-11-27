# 3.12 长会话滚动与键盘复测 · 2026-11-28

重新运行 `npm run build` 并以 `tauri/custom-protocol` 离线构建桌面库。独立标识 `com.nextstory.stage3tab` 加载正式页面。Tauri 主窗口外框 1040×709，原生客户区、WebView 视口和 document 滚动尺寸均为 1024×670。以下为自动化桌面操作。

**长会话通过。** 合成档案含 160 条消息。转录区可视高 305 px，内容高 15870 px。聚焦转录区按 PageDown 后，其滚动位置为 266 px，整页为 0。输入合成文本，按 Escape，切到预设库，再从卡片库重开原会话。转录区恢复到 266 px，整页仍为 0，输入逐字一致。

**键盘焦点有一处缺口。** 给合成档案置入候选，使「核对候选」可见。以输入框为起点，通过 CDP 发送真实 Tab 键事件，每键读取 `document.activeElement`，所得完整循环如下。

| 按键 | 实际顺序 |
| --- | --- |
| Tab | 输入 → 发送 → 根据对话起草 → 核对候选 → **BODY** → 关闭 → 转录 → 输入 |
| Shift+Tab | 输入 → 转录 → 关闭 → **BODY** → 核对候选 → 根据对话起草 → 发送 → 输入 |

全部可用控件均能到达。在首尾控件之间，焦点有一键落到文档 BODY，弹层内缺少对应的焦点控件。无候选时也观察到同一现象。当时末项为「根据对话起草」。完整模态内循环断言失败，脚本退出码 1。3.12 保持待核，用户已确认的四项见 [阶段三检查](phase3-check.md)。[复测脚本](verify-long-tab.mjs)

## 修复与独立重新构建复验 · 2026-11-28

保留原生 dialog/showModal/cancel/close 机制，仅在 Tab 首尾边界执行显式聚焦，过滤隐藏、禁用及不可见控件；引擎弹窗和候选预览复用 `engine-dialog-focus.ts`。事件按最近 dialog 归属，嵌套窗口不被外层接管。补充候选预览关闭后先解除父窗忙碌状态，再归还「核对候选」焦点。

第一次重新构建后，原正反 Tab 与长会话检查通过；新增嵌套 Escape 检查发现返回按钮仍禁用，焦点归位失败。修复关闭顺序并加入测试，重新执行总检查和桌面构建后，下列断言全部通过。

| 状态 | Tab（从输入开始） | Shift+Tab（从输入开始） |
| --- | --- | --- |
| 有候选 | 发送 → 根据对话起草 → 核对候选 → 关闭 → 转录 → 输入 | 转录 → 关闭 → 核对候选 → 根据对话起草 → 发送 → 输入 |
| 无候选 | 发送 → 根据对话起草 → 关闭 → 转录 → 输入 | 转录 → 关闭 → 根据对话起草 → 发送 → 输入 |

- 嵌套候选预览：确认保存 Tab 回卡名，卡名 Shift+Tab 回确认保存；Escape 仅关闭预览，父会话仍 open，焦点回「核对候选」。
- 160 条消息：转录 `[scrollTop,clientHeight,scrollHeight,scrollY]` 切换前后均为 `[266,305,15870,0]`；未发送输入逐字一致。
- 新构建原生桌面外框 1040×709，客户区和 document 均 1024×670；未使用前端临时注入。
- 标识通过真实 IPC 断言为 `com.nextstory.stage3tab`。最终独立进程 PID 39020，调试端口 19486；原用户窗口未关闭或操作。无模型调用。

执行环境：`CARGO_TARGET_DIR=D:\Next Story\src-tauri\target\phase2-final`，`TAURI_CONFIG={"identifier":"com.nextstory.stage3tab"}`。最终顺序执行：

```text
npm run check
cargo build --offline --manifest-path src-tauri/Cargo.toml --features tauri/custom-protocol
node openspec/changes/rework-prompt-engine-cards/verification/verify-long-tab.mjs --reuse
```

三者均退出码 0。首次隔离目录无夹具，`--reuse` 报缺 cards 目录；改为不带 --reuse 初始化合成夹具，后续复用；这是夹具准备失败，不是产品结果。

定向测试 25 通过；总检查 typecheck/lint/build/fmt/clippy 全过，前端 1511、可靠性 121、驱动 33、验证工具 78 项全部通过；Rust 库 586 通过、2 忽略，各集成组零失败（另有 3 忽略）。最终构建与总检查日志在 `%TEMP%/opencode/phase3-tab-build.log`，结果文件 `phase3-tab-result.json` 为 code 0。

本记录证明自动化独立桌面复验通过，不代替用户真实点击与主助手最终核对；3.12 总项保持待核。
