# 归档验收汇总

| 任务 | 已核对的结果 | 证据 |
| --- | --- | --- |
| 5.1 | 最终隔离库迁移、中断重跑、恢复冲突、旧档全文及回滚清单已核对 | [存储](final-storage.md)、[桌面](final-storage-desktop.md) |
| 5.2 | detached worktree 在实现提交 `bba2c98` 上实际执行 `git revert --no-edit bba2c98`，生成 `eff0e58ef3617ac2d1be0153f5912b4c58432758`。其树与基线 `f84965d` 均为 `3d1fa9b71e5f33cd47a8b35c961c430dc5d87959`，差异为空。基线旧桌面另验 v3 拒读、写作保存重开和恢复备份后旧预设可读 | [桌面与数据回滚](final-storage-desktop.md) |
| 5.3、5.4 | 主用模型换皮、追问、诱饵、做法卡、同文档检索及旧卡恢复后真实发送完成。初轮中断及补验均留存 | [判分](final-model-results.md)、[全组合成问答及缺口](final-model-samples.md) |
| 5.5 | 生产驱动接收端验证隔离、压缩输入及工具数。桌面验证材料选择、拒绝、重开和崩溃重放。宿主 stderr 未采集 | [隐私边界](final-privacy.md)、[驱动恢复](final-driver-recovery-report.md) |
| 5.6 | 两窗口同刻保存、候选冲突保留、轮次冻结、重复编号报错修复已实测。历史先行窗口用构造的磁盘现场演练 | [并发桌面](final-storage-desktop.md)、[存储现场](final-storage.md) |
| 5.7 | 七份 Purpose 与演练同步。真实归档新增 5、修改 36、删除 1、改名 14。七份主规格严格校验通过 | [排版、条目与 D17 核对](final-spec-check.md) |
| 5.8 | `npm run check` 补全运行时后通过。可靠性 2 项跳过。Rust 默认忽略的 5 项另行显式执行，其中 legacy headless 需临时端点及输出长度配置 | [总检查](final-recovery-check.md)、[手动测试](final-recovery-ignored.md) |

全仓严格校验为 83 过、2 失败。`release-download` 与 `repo-readme` 的 Purpose 过短在同树旧基线上分别复现。归档命令的 proposal 措辞、场景和条数提示均为非阻断提示。

仓库保留合成问答和分项报告。报告内引用的原始日志、构建副本、历史脚本和截图保存在本机归档目录中。历史报告内的命令路径对应归档前的执行现场。
