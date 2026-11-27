# 当前工作树最终检查 · 2026-11-28

执行：前端子助手。主助手验收。本轮仓库内仅写本文件，未修改应用、tasks，未提交或归档。

## 隔离与命令

为避免 `npm run check` 中的 `vite build` 覆盖工作区 dist，先将当前工作树已跟踪文件及未忽略的新文件逐字复制到 `%TEMP%/opencode/final-check-worktree`，在该副本原样运行 `npm run check` 与 `openspec validate rework-prompt-engine-cards --strict`。未使用 HEAD 旧版本替代未提交内容。依赖目录通过 junction 复用；前端产物落副本 dist，Cargo 输出设为 `%TEMP%/opencode/phase3-cargo-target`，不使用任何运行中桌面的输出目录。

开始和结束均确认 PID 35156、39020、28596 及其启动时间保持不变。未关闭、点击、重载或重启现有桌面。

## 检查结果

`npm run check` **退出码 0**，结束时间 `2026-11-27T18:02:51.799Z`（本地 2026-11-28）。

| 项目 | 结果 |
| --- | --- |
| typecheck、lint | 通过 |
| 前端测试 | 1515 通过，0 失败 |
| 可靠性测试 | 119 通过，0 失败，2 跳过 |
| 驱动测试 | 34 通过，0 失败 |
| 验证工具测试 | 78 通过，0 失败 |
| 前端构建、Rust fmt、clippy | 通过 |
| Rust 库测试 | 592 通过，0 失败，2 忽略 |
| Rust 集成组 | 全部零失败，另有 3 忽略 |
| OpenSpec strict | 退出码 0，change valid |

可靠性两项跳过原因：副本未复制 Git 忽略的历史证据目录，因此「默认 evidence/fixtures/oracle 重评」及「lc-50k-04 原文重评冒烟」按既有测试逻辑跳过。不能把它们算为本轮通过。

检查结束比对原工作区与副本，应用源码无差异；另一车道新增或修改了 `final-model-live.mjs`、`final-spec-check.md`、`final-spec-rehearsal.mjs`、`final-storage-old.rs`、`final-storage-run.py` 五个 verification 文件。因此总检查结果对应开始时快照，未声称覆盖运行期间新增脚本；这些文件另补做了凭据格式扫描。

## 私密数据与测试凭据扫描

初始扫描本 change 的 verification 目录 99 个文件（Git 已跟踪／未忽略文件）。检查常见密钥格式、Bearer 字面量、私钥头、邮箱、凭据赋值及敏感文件名；结果仅输出路径、行号、数量与类别，不打印匹配内容。对新增 final-* 文件补扫常见密钥、Bearer、私钥与邮箱格式，未命中。

发现以下**合成测试凭据字面量**，未将其认定为真实服务密钥泄漏：

| 文件 | 位置／类别 |
| --- | --- |
| phase3-local-provider.mjs | 第 3 行，Bearer 字面量 |
| phase4-provider.mjs | 第 5 行，Bearer 字面量 |
| verify-resume-conflict.mjs | 第 16 行，Bearer 字面量 |
| verify-trial-capacity.mjs | 第 17 行，Bearer 字面量 |
| phase3-desktop-main.rs | 测试 set_password 字面量 |

上述值均通过合成测试前缀检查，具体值不记录。本轮未删除这些测试夹具常量；是否保留由主助手按验收脚本用途核对。

未命中常见真实密钥格式、私钥头或邮箱；未发现 llm-config、.env、credentials、私钥文件、cookies、Login Data 等敏感文件名。**这不构成“绝无私密数据”的保证**：任意格式令牌、作品正文和个人信息无法靠这些规则全面识别。另有 27 张 ui-demo 原型 PNG，未做 OCR／逐图私密内容复核，不能把二进制文本扫描算成图片隐私检查。扫描不含 Git 忽略文件、用户应用数据目录或系统凭据库。

## 本机原始证据

- `%TEMP%/opencode/final-check.log`、`final-check-result.json`
- `%TEMP%/opencode/final-strict.log`、`final-strict-result.json`
- `%TEMP%/opencode/final-check-scan-classified.json`（无匹配原文）

本记录不替代真实模型、桌面点验或最终归档审查。
