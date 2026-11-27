# 阶段三工作树总检查

## 2026-11-28 结项核对 · 待主助手终核

在最新工作树以独立 `CARGO_TARGET_DIR=src-tauri/target/phase2-final` 完整运行 `npm run check`，十步全部通过，退出码 0。Rust 库测试 586 项通过、2 项忽略，各集成组零失败，另有 3 项忽略。当前 change 的 OpenSpec 严格校验通过。

| 任务 | 核对结果及证据 |
| --- | --- |
| 3.1 | 多场会话独立归属。候选与起草基线落盘后，退出并重新启动桌面进程，重开可读。[存储](phase3-storage.md) · [冷启动](phase3-resume-conflict.md) |
| 3.2 | 三个中断点均已实际强杀。新进程恢复及再次确认只得原卡和一份会话。未确认会话继续暂存，已删目标受墓碑保护。[首次强杀](phase3-interrupt.md) · [余下两处强杀](phase3-kill-delete.md) |
| 3.3 | 普通发送即使收到合法草稿块也只展示聊天回复，显式起草才生成候选。两类卡均有桌面证据。[说法卡](phase3-desktop-record.md) · [做法卡](phase3-resume-conflict.md) |
| 3.4 | 此前的首条需求透传缺口已闭合。`engine-conversation.ts` 冻结本次提交并在新会话启动时传 `requirement`。`engine-conversation.test.ts` 覆盖新会话、开场失败、存档失败和继续旧会话。Rust 专项覆盖附言失败后继续发送。 |
| 3.5 | Rust 解析并校验固定类别、单块及字段顺序，前端按所属会话、模式和类别接收结构化候选。两侧用例均随本次总门禁通过。 |
| 3.6 | 卡详情对象头、更多菜单、来源预设返回及历史窗口关闭后的焦点均有专项证据。试问区按阶段三空态验收。[卡详情与导航](phase3-ui-accessibility.md) |
| 3.7 | 共享影响同窗展示，取消保留候选。并发修改后，冷启动重开仍按原基线拒绝覆盖。[桌面确认](phase3-desktop-record.md) · [基线冲突](phase3-resume-conflict.md) |
| 3.8 | 副本使用新编号，复制原文及适用情形。原卡整树和两个预设名单均与复制前一致。[复制与删除](phase3-copy-delete.md) |
| 3.9 | 单窗列齐删除影响。取消后全库摘要一致，确认后清理名单。故障注入核对先写墓碑、再删卡、最后改名单，迟到保存被拦截。[桌面与磁盘](phase3-copy-delete.md) · [删除顺序](phase3-kill-delete.md) |
| 3.10 | 1024×670 内容视口内两库导航可达，切换后未发送输入保留，Escape 后焦点回到历史按钮，正文滚动位置有测试断言。专项使用 CDP 注入当前前端。长会话转录滚动、全 Tab 顺序、原生窗口外框和重新打包后的同场景仍缺实测。[可达性专项](phase3-ui-accessibility.md) |
| 3.11 | 最新前后端通过本轮独立目录总门禁。 |
| 3.12 | **部分人工确认，保留未勾选。** 用户亲自确认普通发送只聊天、显式起草后可在中央核对、取消保留同一草稿、确认保存才更新原文。历史恢复、冷启动冲突、复制删除、抽屉与窄窗键盘等其余证据来自自动化或磁盘演练，完整人工点验仍待终核。[证据归属](phase3-copy-delete.md) |

## 此前复跑与任务核对（历史记录）

2026-11-27 将取消判断等价改为 `is_none_or`。仅当会话存在且正在处理给定请求时才调用取消。使用已有独立目录 `D:\Next Story\src-tauri\target\phase2-final` 完整执行 `npm run check`，十步通过，退出码 0。Rust 库测试 584 项通过、2 项忽略，各集成组零失败，另有 3 项忽略。`openspec validate rework-prompt-engine-cards --strict` 通过。

| 任务 | 本轮核对 |
| --- | --- |
| 3.1、3.3、3.7 | 多会话分别落盘、显式起草与普通聊天区分、取消保留候选、共享影响预览及重启后的基线冲突均有验证。[存储](phase3-storage.md) · [说法卡桌面](phase3-desktop-record.md) · [做法卡与重启](phase3-resume-conflict.md) |
| 3.8、3.11 | 复制用例核对新编号、当前原文和空历史、空会话。本轮总门禁通过。 |
| 3.2 | 建卡前实际强杀，归属前及删暂存前通过重建磁盘现场验证。三次恢复均复用原编号。按任务所写的逐点强杀口径，后两处仍待实测。[中断演练](phase3-interrupt.md) |
| 3.4、3.5 | Rust 负责按固定类别解析标记块，前端消费终态的结构化 `candidate`。两类模板及字段顺序、做法卡缺栏拒绝、附言失败后同一会话可继续发送，均经专项回归。开场附言中首条需求的 UI 接线仍待补齐，见下。 |
| 3.6、3.9、3.10 | 已有卡详情、历史、会话列表及存储删除保护的部分证据。抽屉关闭焦点、删卡确认影响全文、未发送输入与浏览位置、阶段三窄窗键盘路径待核。 |
| 3.12 | 用户已确认普通发送只聊天、显式起草后可在中央核对、取消保留同一草稿、确认保存才更新原文。其余项目按各自证据验收。 |

### 2026-11-28 专项复核

用户本次确认的范围是上表 3.12 的四项操作。以下证据来自自动化检查。Rust `making_session::` 在独立 Cargo 产物目录 `src-tauri/target/phase2-final` 运行，25 项通过。`node --test tests/engine-conversation.test.ts` 的 2 项前端控制器测试通过。

Rust 测试逐字核对说法卡与做法卡模板。做法卡两项适用情形按顺序位于正文之前。说法卡在卡名后直接进入正文。前端控制器按本轮模式和所属类别接收 Rust 的候选。测试驱动对附言请求返回失败，后端得到错误且回复为空，随后同一驱动会话收到并完成普通聊天。既有行为证据另见[隔离桌面记录](phase3-desktop-record.md)和[做法卡冷启动记录](phase3-resume-conflict.md)。

`making_card_session_start` 新增可选 `requirement` 入参。调用方传入的用户需求会进入新会话附言；缺省时标明「待用户在会话中说明」。当前前端 `engineApi.start` 仅传 `owner` 和 `conversationId`，实际用户需求随随后发送的消息进入会话。要让首条输入也出现在开场附言中，仍需调用方透传该值。

## 修复前的检查记录

执行日期：2026-11-27。执行者：前端子助手；主助手验收。此次未修改源码、测试或 tasks，也未提交代码。

## 隔离方式与窗口

在 `D:\Next Story` 当前工作树运行 `npm run check`，子进程环境变量：

```text
CARGO_TARGET_DIR=C:\Users\Administrator\AppData\Local\Temp\opencode\phase3-cargo-target
```

Rust 产物使用独立目录，未覆盖原 `src-tauri/target`，未关闭、重启或操作已有桌面窗口。检查前后均通过 `Get-Process next-story` 确认原进程：PID **35156**，启动时间 **2026-11-27 22:27:15**，路径 `D:\Next Story\src-tauri\target\debug\next-story.exe`。这证明进程保持运行；此次没有做界面响应或模型调用验证。

## 结果

| 检查 | 结果 |
| --- | --- |
| typecheck | 通过 |
| lint | 通过 |
| test:frontend | 1504 通过，0 失败、0 跳过 |
| test:reliability | 121 通过，0 失败 |
| test:driver | 33 通过，0 失败 |
| test:validation | 78 通过，0 失败 |
| build | 通过 |
| fmt:rust | 通过 |
| clippy:rust | 失败：`clippy::nonminimal_bool` |
| test:rust | 未执行，顺序总检查在 clippy 失败后停止 |
| OpenSpec strict | 通过：`Change 'rework-prompt-engine-cards' is valid` |

总检查退出码 **101**，结束时间 `2026-11-27T15:52:55.005Z`。OpenSpec 命令为 `openspec validate rework-prompt-engine-cards --strict`，退出码 **0**，结束时间 `2026-11-27T15:50:35.606Z`。本轮没有前端失败，不需要前端修复或重跑。总门禁未通过，不可据此判阶段验收通过。

## Rust 问题回报

`src-tauri/src/making_session/single_card.rs:306`：

```rust
if !lock_recover(&LIVE)
    .get(&session_id)
    .is_some_and(|s| s.busy.as_ref() == Some(&request_id))
```

Clippy 报 `this boolean expression can be simplified`，由 `-D warnings` 升级为错误。其建议为：

```rust
if lock_recover(&LIVE)
    .get(&session_id)
    .is_none_or(|s| s.busy.as_ref() != Some(&request_id))
```

库及库测试编译均因同一条规则失败。按分工未修改 Rust；请后端修复后由主助手重跑总检查。

## 原始日志

- 总检查：`C:\Users\Administrator\AppData\Local\Temp\opencode\phase3-check.log`（Rust 诊断在 2156–2176 行）。
- 总检查结果：`C:\Users\Administrator\AppData\Local\Temp\opencode\phase3-check-result.json`。
- OpenSpec：`C:\Users\Administrator\AppData\Local\Temp\opencode\phase3-strict.log`。
- OpenSpec 结果：`C:\Users\Administrator\AppData\Local\Temp\opencode\phase3-strict-result.json`。

上述为本机临时证据路径；仓库内本记录保留命令、隔离路径、结果计数与完整阻塞诊断。
