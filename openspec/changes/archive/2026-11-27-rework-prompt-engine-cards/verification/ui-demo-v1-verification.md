# UI 演示 v1 验证记录

日期：2026-11-27。范围仅任务 0.1 的独立原型；未修改正式应用、规格、design 或 tasks，未勾选 0.1／0.2。交主助手校验后处理 0.1，用户认可属于 0.2。

## 打开与边界

直接在浏览器打开本目录 `ui-demo-v1.html`。单文件内置 HTML、CSS、JavaScript，无依赖；全部虚构数据，模拟草稿和试问，不调用模型、不读取项目、不联网。数据仅存页面内存，刷新即重置。CSP 禁止连接和外部资源。

参照 proposal、design D1–D17 与附录、tasks 0.1、七份 delta；外观参照 `src/styles.css` 中 v5 中性灰白令牌及 `src/ui-v5.css` 的细边框、小圆角、黑色主操作、轻底色选择状态。

已定的信息归属：两库同级、创建先选固定类别、卡的会话与单草稿、显式保存、共享影响、预设组合及显式启停。原型呈现建议：卡详情与会话在同一内容区切换；会话顶部返回卡详情；从预设名单或导图进入卡详情时保留返回预设入口；导图直接放在预设详情中。这些具体布局与返回形式仍待用户试用认可。

## 执行方式

先用浏览器工具打开本地 HTML：`browser_open_tab(file:///D:/Next%20Story/openspec/changes/rework-prompt-engine-cards/verification/ui-demo-v1.html)`，随后执行 click/type/query。创建做法卡和共享说法卡修改可操作；工具点击期间曾出现目标与后续页面不符、勾选后名单为空的现象，未据此宣称组合路径通过。改用独立 Edge headless，明确检查复选框实际状态并重跑四路径。

环境确认：本机 Edge 位于 `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`；项目无 playwright、playwright-core、puppeteer、puppeteer-core 可用包。未安装依赖。

启动命令（PowerShell，先确认临时目录与 verification 父目录存在）：

```powershell
Start-Process -FilePath 'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe' -ArgumentList '--headless=new','--remote-debugging-port=9337','--user-data-dir=C:\Users\Administrator\AppData\Local\Temp\opencode\prompt-ui-demo-edge','--no-first-run','--disable-background-networking','--window-size=1024,670','about:blank'
node "openspec/changes/rework-prompt-engine-cards/verification/verify-ui-demo-v1.mjs"
```

脚本使用 Node 原生 WebSocket 连接本机 CDP，通过真实浏览器 DOM click/input 驱动页面，不依赖 jsdom 或页面之外的模型。CDP 固定客户区 1024×670、DPR 1。测试驱动的 localhost 连接不属于演示页网络能力。

## 结果

最终重跑：19 项检查全部通过；完整结果及浏览器版本见 `ui-demo-v1-browser-results.json`。

| 路径 | 已实际检查 |
|---|---|
| 创建卡片 | 做法卡选择→输入→模拟单草稿；两项适用情形存在；首存前不建卡；返回创建入口后可继续；取消保存不建卡；确认后会话归新卡且不自动启用 |
| 修改卡片 | 共享说法卡→会话→模拟草稿；只有卡名、正文；草稿不改原文；确认同时列出日常陪想、人物讨论及下一轮影响；确认后仅该卡变化，旧原文进入历史，另一张卡逐字不变 |
| 组合预设 | 起名→勾选两张已有卡→检查两个复选框已选→创建；两张卡准确进入名单，仍未启用；导图进入同一卡片，并可返回预设；会话往返保留未发送输入 |
| 启用预设 | 查看不启用；取消启用不改变状态；确认启用才更新全局状态；再次明确停用后保留预设与卡片 |

另检查：1024 宽度的页面及预设内容无横向溢出；刷新回到三张卡、两份预设与默认在用状态；未捕获运行时异常；网络记录只有本地 HTML 文件请求。

截图：`ui-demo-v1-initial-1024.png`、`ui-demo-v1-shared-confirm-1024.png`、`ui-demo-v1-preset-1024.png`。初次截图发现顶栏文字垂直位置不齐，已修正 align-items；页面切换滚动改为立即归顶，随后重跑同一组检查通过。已目检修正后初始截图：双库、主操作、正文与共享影响说明可见，剩余内容通过内容区纵向滚动访问。

## 限制

- 自动验证是 Edge headless 中的 DOM 点击与输入事件，不是用户物理鼠标点击，不等于用户视觉认可。
- 本次未运行正式应用、npm 总门禁、Tauri、后端、真实模型、文件持久化、迁移或崩溃恢复验证；这些不属于独立原型任务。
- 刷新重置是演示边界，不代表正式应用可丢弃会话。原型只在当前打开期间保留创建会话和输入。
- 附带的复制、删除、历史恢复、旧记录与模拟试问供手动探索，未将其列为本次四路径的完整自动验收。旧记录为固定虚构样本。
- 会话草稿字段可直接调整属于演示便利，不代表已批准正式应用增加手工改卡表单。模型澄清、生成耗时及失败均未真实模拟；本页明确标注模拟回复。
- 过期草稿保护只用于原型内存演示，不是完整并发实现；正式系统以批准规格为准。
