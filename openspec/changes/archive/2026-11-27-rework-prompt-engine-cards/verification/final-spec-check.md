# 5.7 隔离归档演练记录

前轮发现的发送按钮场景旧称已在 `frontend-ui-v5` delta 修正。新副本中的七份合并规格逐份通过严格校验，供主助手验收。归档命令仅在临时副本执行。

## 实际运行

OpenSpec 1.3.1，Node v24.15.0。从工作树复制完整 `openspec/specs/` 和修正后的当前 change 到 `%TEMP%/opencode/final-spec-DG6Lnu`。仅在副本中替换七份规格的 Purpose 正文，保留各自标题及原有空行。七段演练用文案见[复跑脚本](final-spec-rehearsal.mjs)。从仓库根目录执行 `node openspec/changes/rework-prompt-engine-cards/verification/final-spec-rehearsal.mjs` 会创建另一份独立副本。

1. `openspec validate rework-prompt-engine-cards --strict` 通过。
2. `openspec archive rework-prompt-engine-cards --yes` 成功。副本内活动目录移入 `openspec/changes/archive/2026-11-27-rework-prompt-engine-cards`。CLI 提示 proposal 的 SHALL/MUST、场景及 delta 数量警告，并提示任务进度 46/54。`--yes` 仅用于本次演练。
3. 对下表每个产物运行 `openspec validate <能力名> --type spec --strict`，七次均退出 0。首次演练曾因 `chain-assembly` 的 Purpose 少于 50 字退出 1。补充职责描述后，在上述新副本从头重跑通过。

| 能力 | 新增 | 修改 | 删除 | 改名 | 产物条数 |
|---|---:|---:|---:|---:|---:|
| chain-assembly | 0 | 7 | 0 | 4 | 7 |
| chain-library | 3 | 7 | 0 | 3 | 10 |
| conversation-persistence | 0 | 0 | 1 | 0 | 14 |
| frontend-ui-v5 | 0 | 3 | 0 | 0 | 7 |
| making-conversation | 1 | 10 | 0 | 5 | 11 |
| making-module-page | 1 | 8 | 0 | 2 | 10 |
| settings-help-section | 0 | 1 | 0 | 0 | 5 |

按原规格构造预期条目集合，依次应用改名、增改删，与产物的 64 个标题及其完整正文（含场景）比较，全部一致。唯一删除项为「轮次预设版本记录」。改名前标题均退出，未改条目保留，无不可合并的 Requirement。比较统一换行并忽略条目首尾空白。CLI 按基础规格的位置及改名、新增操作重排条目，不保留 delta 的章节顺序、操作标题或 `making-conversation` 的增量前言。七份 Purpose 到 Requirements 标题前的文本与直改后的副本一致。

## D17 与残留旧规则

1. `chain-library`「卡结构约束」保留 12000 字仅启用时校验。在用预设超限可保存、下一轮照常携带，停用后再启用受阻。旧的超限拒绝保存场景已退出。
2. 同条规定做法卡两项适用情形**合计** ≤400 字，并标明提案默认口径。
3. `making-conversation`「试问机制」规定优先试当前会话草稿，无草稿用当前原文，也标明提案默认口径。
4. `making-module-page` 两组改名均落入产物，新标题为「页面布局与两库并列」「预设操作区集中且标注查看与使用」。「命名与可改性外观」按原标题更新。
5. `making-conversation` 三个目标标题「卡的会话流程」「卡的会话完整保存与重开」「新会话本卡材料附言」均存在。前轮发现 `frontend-ui-v5` 发送按钮场景沿用旧称，本轮在 delta 中完整列入「发送彩蛋和应用图标各用定案真源」，仅更新「图案实际可见」场景的会话称呼。核对新副本的 `frontend-ui-v5/spec.md`，第 78 行已为「追问/直接提问/卡的会话」。全文检索「调整对话」仅命中第 112 行限定迁移前只读记录的命名条款。

迁移映射、旧档案只读回看、禁止呈现「本轮预设」等条款保留的旧词均有明确历史或退役语境。范围外另见 `first-run-guide/spec.md:46` 的验收抽查仍称「调整对话」，`system-prompt-layering/spec.md:28` 的场景前提仍称「启用链路的当前版本」。当前七项 delta 不会更新这两份规格。
