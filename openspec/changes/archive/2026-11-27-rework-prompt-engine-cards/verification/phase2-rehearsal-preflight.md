# 阶段二迁移预演·旧库隔离副本预检记录（2026-11-27）

> 用途：tasks 2.14–2.16 隔离迁移演练的旧库材料准备（design D5）。本记录仅含匿名汇总——**不含任何卡／预设／会话内容，不含私有名称，不含档案文件名清单**；哈希为摘要、不泄露内容。

## 前置条件

- 主助手已确认 Next Story／Tauri／Vite 相关端口无监听（应用未运行，复制窗口安全）。
- 源全程只读；本轮未启动开发版（`npm run tauri:dev` 未运行）、未运行任何测试、未执行迁移。

## 源与范围

- 源＝真实默认 `app_local_data_dir`（`%LOCALAPPDATA%\com.nextstory.desktop`）下的 `making-module`，为**旧布局**（存在 `chains.json`，未迁移）。
- **仅复制 `making-module` 整树**；同级的 `dsh/`、`EBWebView/`、`llm-config.json`（API 连接配置）、`recent-works.json*` 等一律未复制；密钥不在该目录（未涉及）；作品目录不在该目录（未涉及、未触碰）。

## 副本（唯一新建）

- 演练根：`C:\Users\Administrator\AppData\Local\Temp\opencode\phase2-rehearsal-20261127T112533Z`
- **演练 making-module 根（供主助手调用）**：`C:\Users\Administrator\AppData\Local\Temp\opencode\phase2-rehearsal-20261127T112533Z\making-module`
- `Temp\opencode` 下新建前核对：无既有 `phase2-rehearsal-*` 目录（「唯一新建」成立）；副本为逐文件普通独立复制，目录按源重建（含源中的空目录）。
- 重解析点防护：复制前对源树全部文件与目录做属性检查，未发现任何重解析点；指令口径＝发现即拒绝（本次未触发）。

## 匿名清点（源＝副本）

- 子目录 2 个（`conversations/`、`trials/`）；文件共 9 个，合计 47,514 字节。
- `chains.json`：存在，13,462 字节，SHA256＝`F40E32B71D781CB3D687922BF61DFFD95DBB6BD86289104CA2A837D58A8B0D4C`。
- `conversations/`：旧预设级会话档案 8 个（具体文件名与内容未读取、未记录）。
- `trials/`：**0 个试问证据文件（目录为空，照原样保留）**——演练场景「旧试问证据可看」在本副本上无可查看样本，演练时如实按空态核对，不伪造样本。

## 一致性校验（原件 vs 副本）

- 相对路径集合一致：源 9 个文件 ↔ 副本 9 个文件，无缺失、无多余。
- 逐文件 SHA256 一致：9/9 全部相等。
- 结论：**校验通过**；源未发生任何写入。

## 诚实边界

- 本轮未读取、未输出任何 `making-module` 文件内容（含 `chains.json` 正文），未解析卡名／预设名／会话内容；未启动开发版；未运行测试或迁移；未声称上述之外的任何验证。
- 副本供主助手驱动阶段二隔离演练（2.14 场景覆盖／2.15 中断重试／2.16 数据回滚）使用；演练判定以实际磁盘为准（design 验证口径 #8）。
