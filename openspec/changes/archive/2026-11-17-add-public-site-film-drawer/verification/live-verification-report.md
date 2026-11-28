# 线上验证报告：官网宣传片抽屉（add-public-site-film-drawer）

- 结果：**PASS**
- 时间：2026-11-17T08:22:21.648Z → 2026-11-17T08:22:39.600Z
- 提交：4022f5d435ad2c1829f405288008e78cf39e0ec8
- 浏览器：Chrome/157.0.8103.79（headless=new，对真实线上地址）
- 地址：https://irisnb.github.io/next-story-site/

## HTTP（真实线上响应）
- 线上 HTML 与提交页面逐字一致（CRLF 规范化后）：PASS
- 两处「当前版本 v0.2.2」、两处稳定下载直链：PASS
- film 资源相对路径齐全：PASS
- film.css：1229 字节，SHA-256 与提交一致（21b8eb2a87fdeae9…）
- film.js：2695 字节，SHA-256 与提交一致（bd3401e19c90d3c8…）
- assets/film-poster.png：400121 字节，SHA-256 与提交一致（a297a52d12fcd4a2…）
- assets/Next-Story-47s-2K-final-v6.mp4：6539248 字节，SHA-256 与提交一致（060555819291f7fa…）

## 浏览器（1440 / 768 / 390，减少动效）
- 1440px：三抽屉默认收起、无横向溢出（页宽 1425）；视频未加载（无 src、networkState 0、preload=none、paused）；四章节/两处 v0.2.2/页脚 MIT 计算正确；展开封面 900×506（16:9，2000×1125）、播放入口在图外；三抽屉标题计算样式一致
- 768px：三抽屉默认收起、无横向溢出（页宽 753）；视频未加载（无 src、networkState 0、preload=none、paused）；四章节/两处 v0.2.2/页脚 MIT 计算正确；展开封面 705×397（16:9，2000×1125）、播放入口在图外；三抽屉标题计算样式一致
- 390px：三抽屉默认收起、无横向溢出（页宽 390）；视频未加载（无 src、networkState 0、preload=none、paused）；四章节/两处 v0.2.2/页脚 MIT 计算正确；展开封面 358×201（16:9，2000×1125）、播放入口在图外；三抽屉标题计算样式一致

## 交互（真实线上视频流）
- 键盘播放：Tab→Enter 后 time 0.17→1.00（推进）、2560x1440、未静音（有声属性）：PASS
- 空格暂停（「已暂停」）/继续：PASS
- 收起即暂停（停在 1.09s）、重开不自动恢复：PASS
- 结束重播（seek 至片尾触发）：PASS
- 失败恢复（线上 404 注入，code 4「未能播放」→ 键盘重试恢复线上正片源）：PASS

## Console
- 意外错误：0；意外警告：0；预期内注入诊断：1（线上 missing-test.mp4 的 404）

## 局限
- Headless system Chrome; viewport emulation is not physical-device testing.
- Sound audibility is asserted via element attributes (not muted, controls present), not human listening.
- The 47s film is not played to full completion; end-of-film behaviour is exercised by seeking near the end.