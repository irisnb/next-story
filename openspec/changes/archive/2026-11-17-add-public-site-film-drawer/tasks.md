# 任务：官网宣传片抽屉与版本文本更新

行为蓝本＝已批准的 v2 预演（`C:\Users\Administrator\AppData\Local\Temp\opencode\next-story-video-preview\v2\`，用户 2026-11-17 拍板「OK就这样改网页吧，记得最后删除过程中的文件」）。仅动官网仓库 `Wangye/` 与主仓库 openspec 文档。验证负责人：主会话。

## 1. 素材入库（Wangye/assets/）

- [x] 1.1 复制封面 `film-poster.png`（用户指定原图，2000×1125）到 `Wangye/assets/`，与来源逐字节一致（大小/SHA-256）
- [x] 1.2 复制宣传片 `Next-Story-47s-2K-final-v6.mp4`（2560×1440、47 秒、约 6.24 MB）到 `Wangye/assets/`，与来源逐字节一致（大小/SHA-256）

## 2. 页面实现（Wangye/index.html，照搬 v2 蓝本）

- [x] 2.1 在判断权行（`.principle`）之后、界面画廊之前插入「观看宣传短片」抽屉：原生 `details/summary`、复用 `.interface-gallery`/`.gallery-toggle`/`.gallery-content` 抽屉样式、默认收起、内容宽度与画廊一致（max-width 900px）
- [x] 2.2 展开内容：完整 16:9 封面 `<img>`（原图不裁切、`loading="lazy"`、描述性 `alt`）＋图外「播放短片」主按钮（沿用 `.button` 样式）＋「47 秒 · 点击播放有声」旁注＋`role="status"` 状态行＋隐藏的 `<video controls playsinline preload="none">`（初始无 `src`）＋隐藏的「重新播放」与错误块＋「片中界面为演示示意。」图注＋`noscript` 回退（启用 JavaScript 或单独打开视频）
- [x] 2.3 移植交互脚本（v2 `film-preview.js` 逻辑并入页面脚本）：点击播放入口才赋 `src` 并播放（有声、不循环、不自动播放）；收起抽屉即暂停并把焦点收回标题；`play` 事件兜底（抽屉未开一律暂停）；`attempt` 计数作废旧异步结果
- [x] 2.4 移植状态与失败恢复：状态文案（正在加载…／正在播放／已暂停／正在缓冲…／播放结束／未能播放）；`ended` 显示「重新播放」；`error` 显示中文提示＋「重试播放」（重新赋既有相对路径 `src` 并 `load()`，源损坏后可恢复）＋「单独打开视频 ↗」直链；播放器持焦失败时焦点移至重试按钮
- [x] 2.5 移植局部样式（v2 `film-preview.css` 规则并入官网样式体系）：封面宽 100% 高自适应、视频 `aspect-ratio:16/9`＋`object-fit:contain`＋`--ink` 底色、图外按钮区（桌面/小屏间距）、文本按钮最小高度 44px、`focus-visible` 焦点环、700px 断点收紧；不新增主题或装饰组件，尊重 `prefers-reduced-motion`
- [x] 2.6 两处「当前版本」标注由 v0.1.2 更新为 v0.2.2（首屏与深色下载区）；两处下载按钮稳定名固定链接保持不变
- [x] 2.7 生产净化核对：页面无「预演」等临时字样；`<title>`/`meta` 保持原站；未引入验证脚本、截图、`verification.json`、`brand-spec.md`、浏览器配置目录等任何过程文件；除本变更范围（新增抽屉＋两处版本标注）外与原站逐字一致

## 3. 验证（负责人：主会话）

- [x] 3.1 三视口模拟（桌面 1440／平板 768／手机 390）：抽屉默认收起；展开后封面与播放区完整 16:9、无横向溢出、无文字截断；抽屉标题与既有抽屉样式一致
- [x] 3.2 交互全链路：展开抽屉不发起视频请求；点击图外按钮才加载并有声播放（原生控制栏）；空格暂停/继续；收起即暂停、重开保持暂停、可再次点击播放；播放结束出现重播并可从头重播
- [x] 3.3 失败恢复：人为指向不存在来源后出现中文错误提示；「重试播放」恢复真实来源；「单独打开视频」链接指向已验证存在的本地视频（未另行点击打开新窗口）
- [x] 3.4 键盘可达：Enter 展开/收起、Tab 至播放入口、Enter 播放、原生空格、结束重播、失败重试均纯键盘可完成；焦点环可见；收起后焦点回到抽屉标题
- [x] 3.5 回归断言（验浏览器计算结果而非样式表文本）：首屏三要素、四章节、判断权行、界面画廊（两张真机截图）、开发者抽屉、深色下载区内容与顺序不变；页面顺序为 判断权行 → 宣传短片抽屉 → 界面画廊；两处版本标注 v0.2.2；下载直链仍为稳定名固定链接；console 无错误无警告（预期内网络探测除外）；普通与减少动效两模式均正常
- [x] 3.6 本地文件打开及视频来源不存在的异常路径通过，不抛未捕获异常；未单独执行浏览器网络离线模拟

主会话于 2026-11-17 07:52:06–07:52:26 UTC 独立运行 `verification/verify-production.cjs`，结果 PASS；observer 随后逐张检查正式网页桌面收起、桌面展开、390px 手机展开截图，无阻断视觉缺陷。检查为 Chrome 无界面视口模拟，非实体手机验收，未人工听音。报告保留于 `verification/verification-report.md`。

## 4. 上线与清理

- [x] 4.1 `Wangye/` 提交推送到 `irisnb/next-story-site` main（Pages 自动上线），线上复查 3.1–3.5 要点
- [ ] 4.2 主仓库提交推送 `openspec/changes/add-public-site-film-drawer/` 变更文档（`Wangye/` 已被主仓库 `.gitignore` 忽略，网页文件不进主仓库）
- [x] 4.3 清理过程文件（删除前列清单核对）：已删除本任务预演目录 `C:\Users\Administrator\AppData\Local\Temp\opencode\next-story-video-preview\`、抽帧缓存 `ns-film-frames\`、正式网页验证缓存 `next-story-film-production-verify\` 及临时基线 `head-index.html`；四项均以 `Test-Path` 确认不存在。保留原片、用户图片、正式资源、可复用验证脚本与简短验收报告，未删除无关文件
- [x] 4.4 验证全部通过后归档本变更（`openspec archive`，更新 `public-site` 主规格）

归档记录（2026-11-17）：归档前已把 proposal/design/delta 中「v0.1.1」修正为实施基线 v0.1.2（提案初读 v0.1.1 为历史事实，已在文中注明）；`openspec validate --strict` 通过后执行 `openspec archive add-public-site-film-drawer -y`（未跳过 specs、未跳过验证），CLI 如实告警 2 项未完成任务（4.2/4.4）后继续——属 Git 发布操作而非功能阻断；主规格 public-site 同步 +2 新增（宣传短片抽屉／官网版本标注同步）、~1 修改（开发者区页面顺序插入抽屉），无删除无重命名。4.2（主仓库文档提交推送）保留未勾：用户未授权主仓库 commit/push，文档未提交不等于未归档，待授权后由主会话按 git-master 规范补做。
