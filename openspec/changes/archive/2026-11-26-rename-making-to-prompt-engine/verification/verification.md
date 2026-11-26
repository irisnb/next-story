# 验证记录：rename-making-to-prompt-engine

> 记录日期：2026-11-26。本记录只写实际做过的验证与实际得到的数字；尚未完成的项目在末尾单列。完成第 7 节之前不归档。

## 0. 执行口径

用户 2026-11-26 回复"开始执行"，未对待定项另行表态，按提案默认执行：

- 「作品→项目」补漏：纳入本次（design D8 清单）。
- 官网：不纳入，随含本次改名的版本发布时单独同步。
- 复审发现的两处既有缺口（日常讨论的转介不由提示词承载；调整对话没有零卡草稿保存入口）：不在本次范围。
- 顶栏标签：用全名「提示词引擎」，是否改短标签待真机核对。

## 1. 开工前基线

- 受影响的 7 个前端测试文件合跑：158 通过／0 失败。
- 提案阶段的二次检查（独立复审、43 条规格修订与现行规格逐行比对、临时副本归档演练：新增 1／修订 43／改名 14／删除 0，问题 0）见 design D9。

## 2. 实施

五路并行，各路文件互不重叠；每路先把测试预期改成新名看红，再改源码变绿。

| 路 | 范围 | 红阶段 | 绿阶段 |
|---|---|---|---|
| 静态页（第一次派发） | — | 未做任何修改即结束（返回空结果），拆成下面两路重发 | — |
| 静态页 | `index.html` 26 处＋`tests/dom-contract.test.ts` | 12 测 3 败 | 12／12 |
| 视图文件 | `making-view-model.ts` 24 处、`making-module.ts` 8 处（含 `:244` 正则）＋`tests/making-module.test.ts` | 63 测 23 败 | 63／63 |
| 试问与帮助 | `making-trial-controller.ts`、`making-trial-records.ts`、`ai-panel-view-model.ts`、`main.ts`、`help-faq-items.ts`＋两个测试文件 | 23 测 4 败 | 23／23 |
| 会话与对话 | `making-session-controller.ts`、`making-conversation.ts`＋`tests/making-conversation.test.ts` | 38 测 6 败 | 38／38 |
| 后端 | `making_session.rs`、`chain_library.rs`、`trial_session.rs`、`ai_orchestration.rs` | 522 过／18 败 | 540 过／0 败／1 忽略 |
| 文档 | `方向/第一版方向共识-2026-07-01.md` §8、`AGENTS.md`、`README.md`、`docs/ARCHITECTURE.md` | 无测试 | — |

各路红阶段的失败原因均核对为"界面或文案还是旧名"。

## 3. 总门禁 `npm run check`

共跑三次，均全绿（退出码 0）：①五路实施完成后；②复审修正（写严兼容断言、第一批注释同步）后；③最终状态。最终一次的各项数字：

- `typecheck`、`lint`：通过。
- 前端测试 1484 通过／0 失败；sidecar 可靠性 121／0；驱动 33／0；校验 78／0。
- 构建：通过。`cargo fmt --check`：通过。`cargo clippy --all-targets -- -D warnings`：通过。
- `cargo test`：库内 540 通过／0 失败／1 忽略（`dsh_headless_generates_real_response`，需 DSH sidecar、钥匙串与网络）；集成测试 export 21、fdx_import 10、import_fidelity 4、llm_config 33、markdown_export 18、markdown_import 6、on_demand_reading_negative 2、project 33、word_import 5 全过；real_link 3 条忽略（需 `ZHIPU_API_KEY`，手动运行）。

## 4. 机械审计（协调者脚本，只读）

- 改动范围：22 个受版本管理的文件（341 增／337 删），另有被 `.gitignore` 忽略的 `方向/第一版方向共识-2026-07-01.md`。
- 19 个代码与测试文件共 321 行成对改动：抹掉字符串里的文字后新旧完全一致 227 行；注释行差异 48 行（见第 6 节）；其余 46 行逐条看过——测试里写在斜杠之间的匹配表达式 38 行（改的只是里面的预期文字）、Rust 跨行字符串的中间行 6 行、`making-module.ts:244` 计划内的正则 1 行、被 rustfmt 合并成一行的断言 1 行；单边 5 行＝该断言合并产生的 4 行删除＋1 行新增注释。
- 源码非注释行里仍含「制作／链路」的 5 行：`making_session.rs:66` 旧会话兼容括注（计划内）；`ai_orchestration.rs:582,586,868,871` 四行 `eprintln!` 开发日志（非用户可见，按 tasks 7.4 保留）。

## 5. 独立复审

- **规格符合性**（只读复审人，逐项读代码核对七项需求）：✅ 无漏做、多做、误解。该复审人没有 shell，审的是文件终态而非逐行差异。
- **代码质量**（只读复审人，读完整份差异并做结构比对）：结论"可以合并"，无 Critical、Important；两条 Minor——新增的旧会话兼容断言只保护旧标记在场；有注释引用精确输出文字、改名后与代码矛盾。
- **修正与复核**：兼容断言改为断言连续片段「以「【链路现状】」开头，指的是同一类清单，同样据此重述」（与守则第 66 行逐字一致）；注释按 design D3 的界线分三批同步。复核三轮，最终 ✅ 批准。

## 6. 与计划的一处偏离（已写回 design D3）

计划写"注释不改"。实施中按复审建议开了一个小例外：注释里用「」引号引用了本次改名的界面文字、因此与紧邻代码矛盾的，同步为新文字（约 48 行，只改注释行内部）。有意保留的四类见 design D3。

## 7. 真机验收（用户执行，2026-11-26）

- 启动方式：协调者以独立后台进程运行 `npm run tauri:dev`（开发版窗口标题「Next Story」，开发服务器端口 1420），用户在真机上操作。
- tasks 7.2 真实对话验收（七个场景，见 design「验证口径」）与 tasks 7.3 真机核对（最小外窗下顶栏四标签与宽度、提示词引擎页各处文案、写作页「本轮预设：」行、设置→帮助第 1、10 条）：用户回报**全部通过**。用户未逐项提供细节，协调者未亲眼核对界面；顶栏五字标签未被挤，按 design D6 维持全名「提示词引擎」，不启用短标签。
- 用户在使用中另行发现新问题，不属于本 change，归档后另行处理。

## 8. 归档

- tasks 8.1：归档命令运行前，直接改写 `making-module-page`、`making-conversation`、`chain-library`、`chain-assembly` 四份现行规格的 `## Purpose` 行用词。
- tasks 8.2：`openspec archive rename-making-to-prompt-engine -y`。命令输出的核对结果补记在本节末。
- 归档命令输出：`Task status: ✓ Complete`；新增 1、修订 43、改名 14、删除 0（与开工前演练一致）；归档为 `openspec/changes/archive/2026-11-26-rename-making-to-prompt-engine/`。工具给了一条不阻塞的提示："超过 10 份增量的变更建议拆分"——本次是同一次改名的 11 个能力，未拆分。
- 归档后独立核对（协调者脚本）：11 个能力里 43 条修订与增量逐字一致、14 条改名生效、1 条新增在场、37 条未涉及的条款与归档前逐字相同、无重复标题，问题 0；四份规格的 `## Purpose` 新用词均保留。git 中规格的改动只落在这 11 个能力（另有本就存在的 `public-site` 改动，与本次无关）。
- `openspec validate --specs`：85 份规格全部通过。`openspec list`：无进行中的变更。
- 已知排版行为（见 design D9）：改名条款被挪到各文件末尾，段落间空行被收紧；内容不受影响。
