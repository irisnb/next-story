# 五项手动 Rust 验证 · 2026-11-28

三项按需补读和一项迁移演练按原测试通过。旧版一次性 headless 生成在隔离副本适配智谱参数后通过。待主助手核验。

从当前工作区复制源码到 `%TEMP%/opencode/live-8b83h9pa` 编译。模型测试用正式配置 `glm-5.3`、`https://open.bigmodel.cn/api/coding/paas/v4` 和临时合成内容。headless 通过测试已有的 `KeyringStore` 读取凭据。补读测试由副本内的 `src-tauri/examples/run_reading_check.rs` 检查端点和非空凭据，仅向测试子进程注入 `ZHIPU_API_KEY`。命令行和核验记录均不含密钥。

| 测试 | 结果 | 实际执行的断言或观察 |
| --- | --- | --- |
| `real_link_tool_loop_reads_document_and_confirms_sent` | 通过 | 收到发送回执，模型至少调用一次工具，回答含合成文档关键词「第七封信」，读取出处已落档。 |
| `real_link_authorization_request_suspends_then_grant_continues` | 通过 | 收到正确讨论的授权事件和非空原因，允许后原轮完成，有发送回执和非空回答，允许决定已落档。 |
| `real_link_fuse_stops_excess_reads_and_model_concludes` | 通过 | 有发送回执，至少两次工具调用到达，成功读取的落档数小于到达数且至多一篇，模型给出非空回答。 |
| `dsh_headless_generates_real_response` | 隔离配置通过 | 真实智谱请求返回 HTTP 200，DSH 生成成功且回复去除空白后仍非空。耗时 6.80 秒。 |
| `migration_drill_on_isolated_copy_reports_counts_and_fingerprints_only` | 通过 | 源含 9 个文件，指纹 `c9529bd6c81b78c7`。临时迁移返回 `Executed`，得到 2 个预设、1 张卡、1 条历史，保留 8 个旧会话。备份、迁移标记和源指纹断言通过。 |

## 执行计数

三项补读使用 Cargo 为 `real_link_on_demand_reading_test` 生成的测试程序，传入 `--ignored --test-threads=1`。结果 `3 passed; 0 failed; 0 ignored; 0 filtered out`，耗时 20.47 秒。三个入口均调用 `real_params()`，缺钥会报错。每项都执行到表中所列断言。

两个库测试分别按 `dsh_headless_generates_real_response` 和 `migration_drill` 筛选，均传入 `--ignored --test-threads=1`。最终各为 `1 passed; 0 failed; 0 ignored; 593 filtered out`。迁移源是已有副本 `%TEMP%/opencode/phase2-rehearsal-20261127T112533Z/making-module`。测试再次复制后执行迁移。

## headless 首次失败与恢复条件

仓库里的测试写死 DeepSeek 地址与模型。为使正式智谱凭据只发往授权端点，在副本的测试函数内将这两个参数改为从环境读取。任务文本、钥匙串入口、生成实现和原有断言均保持原样。

仅替换端点与模型后，测试命中生成成功断言并失败，退出码 101。请求到达智谱，服务端返回 HTTP 400、业务码 `1210`，错误指向 `max_tokens`。项目的常驻驱动已显式设置输出上限，旧版一次性入口沿用 DSH 默认值。尝试追加第二份临时 DSH 配置仍失败，该次未捕获 HTTP 状态。最终只在子进程启动时向**原临时 DSH 配置**加入 `llm-deepseek.config.maxTokens: 4096`，真实请求和原断言均通过。

主助手可在隔离目录核对 `headless-limit.cjs`、`headless-meta.cjs` 和 `meta.jsonl`，后者仅含请求路径、状态码和筛选后的错误类别。仓库内旧版 headless 测试仍硬编码 DeepSeek，直接使用默认参数无法复现本次智谱通过结果。
