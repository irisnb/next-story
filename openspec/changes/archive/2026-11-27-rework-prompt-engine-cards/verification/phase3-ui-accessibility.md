# 阶段三卡详情与导航专项

执行日期：2026-11-28。前端子助手执行，主助手验收。未修改 tasks。

## 环境和准确边界

- 原用户窗口 PID 35156、启动时间 2026-11-27 22:27:15 保持不变，未操作它。
- 单独启动临时目录内 `stage3resume.exe`，PID 18124；通过真实 IPC `plugin:app|identifier` 断言为 `com.nextstory.stage3resume`。调试端口 19379。
- 本次不是重打包：在该隔离桌面的正式 HTML 壳层中，通过 CDP 注入由 esbuild 打包的**当前工作树** `engine-page.ts` 及其依赖，并应用当前 `ui-v5.css`。控制器直接调用真实 Tauri IPC，没有替代 invoke、没有模拟回复。
- 测试数据为隔离应用中的合成卡片；空库时通过真实 `making_creation_begin` 和 `card_confirm_creation` 建立 100 行合成正文。创建修改会话只写隔离会话档案。输入未发送，模型调用为零。
- 1024×670 是 CDP 设置的 WebView 内容视口，包含应用顶栏／两库导航，不含 Windows 非客户区标题栏。原生外框最小尺寸与重新打包验证留给主助手。

## 发现与修复

1. 卡对象头原先缺引用预设、更多菜单；现将引用预设移入吸顶对象头，复制／删除收进「更多」，保留「修改卡片」主操作，增加阶段三「试问记录 → 尚无试问记录」空态。
2. 从预设打开卡片补「返回来源预设」。正文按对象保存滚动位置，会话转录区按会话保存滚动位置；未发送输入仍沿用各会话独立内存状态。
3. 真实桌面发现选卡后弹层异步 close 事件把焦点拉回顶栏。现触发按钮在位时返回按钮；因对象切换而移除时聚焦正文，使用 preventScroll 避免改变阅读位置。
4. 截图发现弹层位于左上角，补 `margin:auto` 后复测居中。

## 实测结果

脚本：`phase3-ui-accessibility.mjs`，最终退出码 0。

| 核对 | 结果 |
| --- | --- |
| 卡详情对象头 | 引用区域存在，复制不再直接显示在正文主区 |
| 卡片库选择后焦点 | 当前正文 `.engine-main` |
| 历史窗口键盘 Escape | 关闭后 activeElement 为「历史版本」触发按钮 |
| 未发送输入切换 | 输入合成文本，关闭会话，切到预设库再回卡片库，重开同一卡的会话，输入逐字一致 |
| 最小视口排版 | innerWidth/innerHeight = 1024/670；document scrollWidth/scrollHeight = 1024/670 |
| 会话窗位置 | x=152、y=35、right=872、bottom=635；完整位于视口内且居中 |
| 输入区 | 下边界 y=548，输入及操作可见；截图可见输入框焦点轮廓 |

截图保留于 `C:\Users\Administrator\AppData\Local\Temp\opencode\phase3-ui-accessibility.png`。测试结束保留独立窗口，停在含未发送合成输入的会话；可供主助手查看。

## 自动测试

`npm run typecheck` 通过。

`node --test tests/making-engine.test.ts tests/engine-conversation.test.ts tests/engine-card-preview.test.ts`：**19 通过，0 失败**。新增对象头引用、更多菜单、关闭焦点、来源预设返回与正文滚动位置断言；现有候选归属、切换不串消息、候选恢复与基线冲突测试保持通过。

未执行总门禁（此次仅授权对应测试）。没有完成用户手动点击、全 Tab 顺序遍历、原生外框尺寸和重新打包回归，不能把此专项写成这些项目已通过。会话长转录滚动位置已接线，本次桌面未构造长转录实测。阶段四试问聚合尚未接入，空态属于阶段三范围。

## 复跑辅助

临时打包脚本 `C:\Users\Administrator\AppData\Local\Temp\opencode\phase3-ui-bundle.mjs` 将当前前端打到同目录 `phase3-ui-bundle.js`，再运行本目录验收脚本。最初尝试从 localhost Vite 动态 import 被桌面安全策略拒绝；改 CDP 注入打包脚本后通过，产品 CSP 未改。临时开发服务器不参与最终验证。
