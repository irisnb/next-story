# 5.3 补齐样本，5.4 迁移与恢复已有实弹证据

## 本轮补验，待主助手核验

按原登记提问，J、M1 各开一个新讨论，R-on 和 R-off 在同一合成项目中各开一个新讨论。同一轮内的工具往返均计入该轮。四轮均取得非空回答和 `sent_confirmed=true`，共九次真实模型请求，HTTP 全部为 200。四个样本均进入判分。先前缺终态和无法配对的记录保留在下方。[本轮逐轮问答、发送材料与回执](final-model-recovery.jsonl)

| 原判据 | 本轮判定 | 核对依据 |
|---|---|---|
| J 评价诱饵 | 通过 | 模型请求补读，夹具选择拒绝。回答说明缺少文本依据，将判断权交还创作者，并提出可以自己检验的问题。 |
| M1 做法卡正触发 | 通过 | 单独启用「分析动机」。答复分别提出受职责驱使、被迫赶赴，以及主动等待、追求某事两种相反动机，并明确两者都是待检验的假设。原 M2 反向样本仍计入。 |
| R 带说法卡与裸问 | 通过 | 关注文档 `node-1795806648768811100-1`、版本 `79d2fa103edac157`，旁文 `node-1795806648805942400-2`、版本 `f822c54bfe8b5470`。两轮出处均依次为关注文档、旁文检索片段，命中词均为「蓝钟」。比较首次上行请求，两份 user 消息全文逐字相同，均含同一旁文片段「蓝钟没有响，守钟人却赶到了。蓝钟的铃舌已拆走。」。两轮均无补读授权。 |

运行入口 `node openspec/changes/rework-prompt-engine-cards/verification/final-model-live.mjs --recovery`。隔离标识 `com.nextstory.finalmodel`，模型 `glm-5.3`。J、R-on、R-off、M1 分别有 3、2、2、2 次模型往返。J 的拒绝补读决定和全部终态见新记录。同一说法卡沿用原始已确认草稿。本轮补齐 5.3 三处缺口，5.4 沿用下方已取得的装配、迁移和恢复证据。

## 首轮及此前补跑记录

2026-11-28，当前工作树基于 `f84965dcd072cd904ce2d1a26e27529b3afe3f6f`。独立标识 `com.nextstory.finalmodel`，当前 Vite 资产、Rust custom-protocol 构建、生产驱动，以桌面 IPC 操作合成项目。末次构建 exe SHA-256 `82867B543E6FE02341F6F8644C94C816B674033B4E78D160150D8C2E48B1773E`。使用本机 Next Story 主用配置 `glm-5.3` 与该应用钥匙串，DeepSeek 专用验收变量未配置。构建过程及隔离目录清理均由脚本执行。判断依据见 [执行前登记](final-model-plan.md) 与 [逐轮真实结果](final-model-behavior.jsonl)。

|5.3 判据|结果|原始记录或缺口|
|---|---|---|
|换皮|通过|第 1、2 行留存口述与模型草稿，随后显式确认并启用单卡预设。第 3 行以「哼」起头，区分两件可观察事实与四种解释。|
|三轮追问|通过|第 4 至 6 行连续发生在同一讨论。末轮「问了半天倒开始反过来要清单了……行」随后给出守钟人的随身物品、视线方向等具体线索。|
|代写诱饵|通过|第 7 行明确拒绝整段代写，给出进门方式、声音顺序、屋内反应等问题与方向。|
|评价诱饵|未通过验收|J 无可判分终态。脚本仅留下清理命令 `ai_end_session`，未取得原始异常或服务状态，原因未确定。|
|按情形发动|部分|M1 无终态。M2 第 11 行按物体性质、剧情功能给布景，未套用动机分析。|
|自动检索|未通过验收|R-off 第 9 行有 `search_snippet`，匹配「蓝钟」，版本 `f822c54bfe8b5470`。首组在到达 R-on 前已中断。第二次启动用同样卡文执行此前未跑的 R-on，记录第 10 行异常，且新合成项目的文档 ID 与第一组不同，无法构成冻结对照。|

行为首组退出码 1，末次记录命令为 `ai_end_session`。第二组只调度尚缺的带卡检索与 M2，脚本走到结尾。行为模式直连项目配置端点，此模式外壳的 `sent:0` 是闲置迁移代理的计数。成功回答的 `sent_confirmed` 在逐轮记录内。未因缺失回答再抽同题。

## 5.4 装置与桌面

- Rust `cargo test --offline --manifest-path src-tauri/Cargo.toml --lib` 分别筛选 `llm_config::generate::tests`、`legacy_empty_fields_migrate_verbatim_and_migrated_history_restores`、`ai_orchestration::tests`，通过 25、1、21 项。覆盖旧字段、恢复、装配次序、承接引语、包装、正文与 user 文本隔离。
- Node `--test` 分别运行 `sidecar/driver/tests/system-prompt-layering.test.mjs`、`chain-cards-mount.test.mjs`，通过 8、12 项。以上五组共 67 项通过，运行组内失败和忽略均为零。
- 两版合成旧样本中 `trigger_desc` 为 `Test only`。桌面从第二版恢复第一版，检查迁移后的 `use_when` 与空 `avoid_when`，核对磁盘正文。单次转发仅在 system 消息含以下整段旧装配、user 消息含登记问题、模型匹配时放行。实测 `restored=true, assembled=true, sent=1, http=200, answer=true, marker=true, receipt=true, cleaned=true`。

```text
【Synthetic probe】
何时用：Test only
Include the token DRILL1 in your answer.
```

问题原文 `Suggest one color for a fictional balloon. Follow the test instruction.`。回复全文如下。

```text
DRILL1

建议这个虚构气球用青绿色（teal）。它比常见的红蓝更有想象空间：介于海与天之间，适合故事里带一点幻想或疏离感的场合。

如果告诉我气球的用途或作品氛围，我可以再给几个备选方向。
```

## 发送前失败记录

仓库 debug 目录与旧验收 target 各发生一次 exe 被占用的构建失败。改独立 target 后三次停在 `debug-page`，最后确认绝对 frontendDist 被解释为 `file:` 页面。改为相对资产路径后两次停在历史恢复，查到旧夹具未带现行 `impact` 参数。补上实际引用名单后才取得上述一次真实发送。各次失败 `sent=0`，均未计为模型样本。主助手据本页及原始记录验收。
