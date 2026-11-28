# 生产验证报告：官网宣传片抽屉（add-public-site-film-drawer）

- 结果：**PASS**
- 时间：2026-11-17T07:52:06.527Z → 2026-11-17T07:52:26.521Z
- 浏览器：Chrome/157.0.8103.79（headless=new）
- 页面：D:/Next Story/Wangye/index.html（file:// 直开生产文件；基线 git show HEAD:index.html，未复制旧网页进站）

## 静态检查
- 移除变更范围后与 HEAD 逐字一致：PASS
- 行尾一致（纯 CRLF 工作副本）：PASS
- 抽屉位置（判断权行后、画廊前）：PASS
- 版本标注 v0.2.2 ×2、稳定下载直链 ×2：PASS
- 脚本语法（页内 + film.js）：PASS
- 生产净化（无预演痕迹、站内无过程文件、git status 仅预期条目）：PASS
- 既有素材（图标/两张截图）与 HEAD 逐字节一致：PASS
- 本地资源全部存在：10 项 PASS
- 新素材哈希（SHA-256，与原图/原片逐字节一致）：
  - film-poster.png：400121 字节，a297a52d12fcd4a2…
  - Next-Story-47s-2K-final-v6.mp4：6539248 字节，060555819291f7fa…

## 三视口（1440 / 768 / 390，减少动效模式）
- 1440px：抽屉全收起、无横向溢出（页宽 1425）；封面 900×506（16:9，2000×1125 原图）；播放入口在图外（按钮高 56px）；三抽屉标题计算样式一致；播放区 900×506 contain 无溢出
- 768px：抽屉全收起、无横向溢出（页宽 753）；封面 705×397（16:9，2000×1125 原图）；播放入口在图外（按钮高 54px）；三抽屉标题计算样式一致；播放区 705×397 contain 无溢出
- 390px：抽屉全收起、无横向溢出（页宽 390）；封面 358×201（16:9，2000×1125 原图）；播放入口在图外（按钮高 54px）；三抽屉标题计算样式一致；播放区 358×201 contain 无溢出

## 交互（键盘 + 鼠标）
- 键盘全链路：Enter 展开 → Tab 至「播放短片」→ Enter 有声播放真实 2560×1440 视频 → 空格暂停/继续（状态行「已暂停」）：PASS
- 收起即暂停（停在 0.4s）、重开不自动恢复：PASS
- 播放结束出现「重新播放」、纯键盘从头重播、音量选择保留：PASS
- 故障注入（指向不存在文件）：中文错误提示 + 状态「未能播放」（code 4），键盘「重试播放」恢复真实来源：PASS
- 普通动效模式鼠标路径（展开→播放→收起暂停→重开不自播）：PASS

## Console
- 意外错误：0；意外警告：0；预期内故障注入诊断：1（恰好 1 条 ERR_FILE_NOT_FOUND）

## 工作缓存（供主会话清理）
- 截图 16 张 + Chrome 配置目录 + 完整 JSON 报告：`C:/Users/Administrator/AppData/Local/Temp/opencode/next-story-film-production-verify`

## 局限
- Installed Windows Chrome in headless mode; viewport emulation is not physical-device testing.
- The live GitHub Pages deployment is not touched here; main-session verification and launch remain separate.
- External navigation/download destinations are preserved, not downloaded or release-verified.