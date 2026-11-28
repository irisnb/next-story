# 发布验收：官网宣传片抽屉（add-public-site-film-drawer）

日期：2026-11-17 · 结果：**发布成功，线上验收通过**

## 提交与推送（官网仓库 irisnb/next-story-site）

- 提交：`4022f5d435ad2c1829f405288008e78cf39e0ec8`
- 信息：`feat: 宣传片抽屉与版本标注 v0.2.2`（正文说明抽屉行为、素材与版本同步，下载直链不变）
- 范围：恰好 5 文件（index.html +24/−2、film.css、film.js、assets/film-poster.png、assets/Next-Story-47s-2K-final-v6.mp4），无其他改动
- 推送：`f700df0..4022f5d main -> main`（普通推送，无 force）；推送前 `git fetch --dry-run` 确认远端无新提交

## Pages 部署（确认上线，非仅推送成功）

- workflow run：`44045660424`（pages build and deployment）→ completed / **success**，headSha 精确对应 `4022f5d4…`
- deployment：`7847861171`（environment github-pages）→ state **success**（2026-11-17T08:19:37Z）

## 本地复核（发布前后各一次，基线钉 f700df0）

- 发布前（提交前）与发布后（提交后）各跑一次 `verify-production.cjs`（基线已由 HEAD 改钉 `f700df0`，检查无删减）：均 **PASS**——移除变更范围后与旧基线逐字一致、素材哈希＝原图/原片、三视口与交互全链路、console 干净
- 主会话已于 07:52 UTC 独立复跑同一脚本 PASS 并完成目检（复用其结论）

## 线上验收（https://irisnb.github.io/next-story-site/ ，脚本 verify-live.cjs，报告见 live-verification-report.md）

- HTTP：线上 HTML 与提交页面逐字一致（CRLF 规范化）；film.css / film.js / 封面 / 正片四资源 SHA-256 与提交逐一一致；两处 v0.2.2、两处稳定下载直链、film 相对路径齐全
- 浏览器（真实线上地址）：1440/768/390 三抽屉默认收起、视频未加载（无 src、networkState 0、preload=none）；展开封面完整 16:9（2000×1125）、播放入口在图外、三抽屉标题计算样式一致；键盘播放线上正片 time 推进、2560×1440、未静音；空格暂停/继续；收起即暂停（1.09s 处）、重开不自播；片尾重播；线上 404 注入失败恢复（键盘重试恢复正片源）
- Console：0 意外错误、0 警告（仅 1 条预期内注入诊断）

## 清理

- 专用临时目录 `C:\Users\Administrator\AppData\Local\Temp\opencode\next-story-film-live-verify\`（本次全部浏览器 profile、截图、完整 JSON、复跑报告）已核对无 reparse point 后整目录删除
- 原片（`D:\next-story宣传项目\main-film-v6\renders\`）与用户原图（`.opencode\images\ses_e17fed41effen4icO1UgzScBdY\`）未触碰

## 未完成（不在本次授权内）

- 4.2 主仓库变更文档提交推送（未授权，`openspec/changes/add-public-site-film-drawer/` 仍在工作区未提交）
- 4.3 预演目录清理（主会话负责）
- 4.4 归档（待验证责任人确认后）
