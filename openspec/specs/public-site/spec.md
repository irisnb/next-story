# public-site Specification

## Purpose

Next Story 官网单页（GitHub Pages、独立仓库 next-story-site）的部署方式、页面构成、视觉与文案口径、下载入口规则。
## Requirements
### Requirement: 官网部署与地址
官网 SHALL 为纯静态单页，发布于官网专用仓库 `irisnb/next-story-site`（整仓即站，main 分支根目录）；官网本地工作目录 MUST 为主仓库下的 `Wangye/`（独立 git 仓库，被主仓库 `.gitignore` 忽略，网页文件 MUST NOT 进入主仓库）；对外地址 MUST 为 `https://irisnb.github.io/next-story-site/`；页面内资源引用 MUST 使用相对路径以兼容子路径部署。

#### Scenario: 访问官网
- **WHEN** 访问 `https://irisnb.github.io/next-story-site/`
- **THEN** 返回官网单页，样式与图片均正常加载，无资源 404

#### Scenario: 内容更新上线
- **WHEN** 官网仓库 main 分支内容更新并推送
- **THEN** 官网在 GitHub Pages 下次部署后呈现更新内容

#### Scenario: 主仓库保持干净
- **WHEN** 检查主仓库的文件清单
- **THEN** 不含任何网页文件（`Wangye/` 被忽略）

### Requirement: 首屏构成与界面画廊
官网首屏 SHALL 突出三要素——中文口号、一句白话定位说明、Windows 下载按钮；MUST NOT 出现注册、账号、术语墙等抬高门槛的元素。首屏 SHALL 以大尺度排印呈现「大气」的第一印象：标题字号数倍于正文、各元素与间距成比例放大、以尺度填满视口而非留白（2026-10-24 用户拍板：第一页要大气，不要小）。真机界面截图 SHALL 以按需展开的界面画廊呈现：默认收起、用户主动打开才查看；画廊入口 SHALL 置于页面底部、深色下载区之上，MUST NOT 出现在首屏或其后的显要位置（2026-10-24 用户拍板：不前置、放最下面）。

#### Scenario: 首屏三要素
- **WHEN** 打开官网首屏
- **THEN** 可见远大于正文尺度的口号、一句白话说明与下载按钮，无注册或账号入口，无截图框

#### Scenario: 界面画廊在底部按需展开
- **WHEN** 滚动到页面底部深色下载区上方，点击查看软件界面的入口
- **THEN** 画廊展开显示真机截图，再次操作可收起

### Requirement: 下载入口指向
官网下载按钮 SHALL 指向主仓库 `irisnb/next-story` 的最新版固定链接（`https://github.com/irisnb/next-story/releases/latest/download/NextStory-setup.exe`）；在主仓库没有任何可用 Release 的过渡期，SHALL 指向主仓库 `/releases` 页面并注明「即将发布」；MUST NOT 放置会 404 的直链。

#### Scenario: 已有 Release
- **WHEN** 点击官网下载按钮且已存在 Release
- **THEN** 开始下载最新 Release 的稳定名 NSIS 安装包

#### Scenario: 无 Release 过渡期
- **WHEN** 首个 Release 尚未发布
- **THEN** 下载入口跳转 releases 列表页并标注即将发布，不出现 404

### Requirement: 视觉主元素与语言
官网 SHALL 以应用定案图标 04「开口」黑线稿（源 `src-tauri/icon-sources/04-aperture.svg`）为品牌主视觉；页面配色 MUST 以黑白为主、点缀色克制（现行为印章红，2026-10-24 用户过目拍板）；官网语言 MUST 为中文。

#### Scenario: 主视觉呈现
- **WHEN** 浏览官网
- **THEN** 04「开口」黑线稿图标作为品牌主视觉出现，页面以黑白为主、印章红点缀，文案为中文

### Requirement: 文案口径
官网文案 MUST 遵守项目宪法：只讲降低起步与求助门槛，MUST NOT 出现能力或结果承诺（如「保证写出好故事」「替代创作」）；AI 相关表述 MUST 保持「陪想／观察／问题／可能性」口径；定位语 MUST 与「辅助剧本创作的陪想软件」一致。

#### Scenario: 宪法口径审查
- **WHEN** 审阅官网全部文案
- **THEN** 无能力或结果承诺表述，定位语与「辅助剧本创作的陪想软件」口径一致

### Requirement: 截图真实性
官网展示的界面图 MUST 为真机运行截图或真实录屏抽帧，MUST NOT 用设计稿原型图冒充，MUST NOT 经篡改 DOM 后拍摄。

#### Scenario: 截图来源核对
- **WHEN** 核对官网界面图
- **THEN** 每张界面对应真机运行画面（经裁剪构图规避隐私信息属允许的摄影裁切）

### Requirement: 开发者区与仓库链接
官网 SHALL 提供指向主仓库 `github.com/irisnb/next-story` 的链接（页眉导航与页脚常驻）；官网首屏 SHALL 含开发者邮箱入口（`2042569143@qq.com`，mailto 链接）；官网 SHALL 含面向开发者的抽屉板块——默认收起、点开显示（与界面画廊同款交互），位置倒数第二（画廊之后、深色下载区之前）。板块语体 SHALL 为开发者直陈式（可正常使用技术术语，MUST NOT 幼儿园式口语腔），内容覆盖：一句话定位（「Tauri 架构下的 AI 辅助写作软件，主打及时获取 AI 帮助：你写你的，随时问 AI；它陪你想想，不替你写」——单段流排）；与直接使用 ChatGPT／Codex 的工作流对比（省去每轮手动搬运上下文，MUST 为事实性差异表述，不贬低不吹嘘）；怎么搭的（三进程分工：Tauri 桌面端〔React＋TypeScript、Tiptap〕／Rust 后端〔项目数据唯一写入方〕／DSH Node sidecar〔AI 驱动〕；AI 侧对文稿只读）；DSH 核心（常驻会话：增量追问、每轮组装现场材料〔关注文档正文或校验快照、目录投影、字面检索片段、选区〕、材料不足经授权以 story-list／story-read／story-search 只读取材、进程隔离自动重启恢复在途讨论、无写文件能力）；能干什么（写作空间／常驻 AI 面板／制作模块／导入导出）；用了什么（Tauri 2·React＋TypeScript·Tiptap·Rust·Node sidecar·OpenAI 兼容接口 API 自配）；规格驱动收尾（79 份归档规格与 openspec/specs/ 导读）。页中下载带 MUST NOT 存在（下载入口仅首屏按钮与深色终区）；界面画廊 SHALL 为两张真机截图两列布局（欢迎页截图经用户拍板移除）。

#### Scenario: 仓库链接与邮箱常驻
- **WHEN** 浏览官网页眉、首屏与页脚
- **THEN** 页眉或页脚存在指向 github.com/irisnb/next-story 的链接；首屏存在开发者邮箱 mailto 入口

#### Scenario: 开发者抽屉默认收起、按需展开
- **WHEN** 滚动到界面画廊之后的「给开发者」入口并点击
- **THEN** 抽屉展开显示一句话定位、对比节、三进程架构、DSH 核心、能干什么、用了什么与规格驱动收尾；再次操作可收起；默认状态为收起

#### Scenario: 页面顺序与画廊
- **WHEN** 浏览全页结构
- **THEN** 顺序为：首屏 → 四章 → 判断权行 → 宣传短片抽屉 → 界面画廊（两张截图两列）→ 开发者抽屉（倒数第二）→ 深色下载区（倒数第一），且无页中下载带

#### Scenario: 技术口径与语体
- **WHEN** 逐条核对板块的技术表述与语气
- **THEN** 每条均能在已归档规格（含 AGENTS.md 架构责任边界）中找到依据，无发明事实、无能力承诺；语体为开发者直陈式，无幼儿园式口语腔

### Requirement: 宣传短片抽屉
官网 SHALL 在判断权行之后、界面画廊之前设「观看宣传短片」抽屉，默认收起、点开显示、再次操作可收起，交互与视觉 SHALL 与界面画廊／开发者抽屉同款（原生 `details/summary`、复用既有抽屉标题样式与内容宽度）。展开后 SHALL 完整展示宣传短片封面原图（2000×1125、16:9、不裁切、不叠字、无覆盖层），播放入口 SHALL 位于封面之外（图下方主按钮＋时长与有声旁注）。视频 SHALL 仅在用户点击播放入口后加载并播放：有声（不静音）、浏览器原生控制栏、`playsinline`，MUST NOT 自动播放、MUST NOT 循环，打开页面与展开抽屉 MUST NOT 发起视频请求（`preload="none"`、初始不带 `src`）。收起抽屉 SHALL 立即暂停播放，重新展开 MUST NOT 自动恢复播放；播放结束 SHALL 提供重新播放入口；加载失败 SHALL 显示中文错误提示并提供恢复路径（重试 SHALL 恢复既有视频来源，「单独打开视频」直链可用）；上述全部操作 SHALL 键盘可达。抽屉内容 SHALL 附「片中界面为演示示意」说明（宣传片含示意性界面演绎，不属「截图真实性」要求的真机截图范畴，MUST NOT 冒充真机录屏；界面画廊截图的既有要求不受影响）；宣传片封面与视频素材 SHALL 以相对路径存放于官网仓库资产目录。

#### Scenario: 位置与默认收起
- **WHEN** 浏览官网判断权行之后、界面画廊之前
- **THEN** 存在「观看宣传短片」抽屉入口，默认收起；点击展开，再次点击可收起

#### Scenario: 完整封面与图外播放入口
- **WHEN** 展开宣传短片抽屉
- **THEN** 封面原图按 16:9 完整呈现（不裁切、不叠字、无覆盖层），播放入口位于封面之外

#### Scenario: 点击才加载并有声播放
- **WHEN** 打开官网与展开抽屉
- **THEN** 不发起视频网络请求
- **WHEN** 点击「播放短片」
- **THEN** 视频开始加载并有声播放，使用原生控制栏，不自动循环

#### Scenario: 收起暂停与重开不恢复
- **WHEN** 视频播放中收起抽屉
- **THEN** 播放立即暂停
- **WHEN** 重新展开抽屉
- **THEN** 保持暂停，不自动恢复播放，可重新点击播放入口

#### Scenario: 播放结束可重播
- **WHEN** 视频播放至结尾
- **THEN** 出现重新播放入口，点击后从头播放

#### Scenario: 加载失败提示与恢复
- **WHEN** 视频加载失败
- **THEN** 显示中文错误提示与「重试播放」「单独打开视频」入口
- **WHEN** 点击重试
- **THEN** 恢复既有视频来源并重新尝试播放

#### Scenario: 键盘全程可达
- **WHEN** 仅用键盘操作（Enter 展开收起、Tab 聚焦、Enter 播放、原生空格暂停继续、结束重播、失败重试）
- **THEN** 全部操作可完成且焦点指示可见，收起抽屉后焦点回到抽屉标题

#### Scenario: 演示示意标注
- **WHEN** 查看宣传短片抽屉内容
- **THEN** 存在「片中界面为演示示意」说明；界面画廊截图仍按「截图真实性」要求展示真机画面

### Requirement: 官网版本标注同步
官网 SHALL 在首屏与深色下载区各设一处「当前版本」标注，两处版本号 SHALL 一致且与最新正式 Release 版本相同（本次变更由 v0.1.2 同步为 v0.2.2）；下载入口 MUST NOT 因版本标注更新而改变（继续受「下载入口指向」的稳定名固定链接规则约束）。

#### Scenario: 两处标注与最新 Release 一致
- **WHEN** 查看官网首屏与深色下载区
- **THEN** 两处「当前版本」标注均为 v0.2.2，与最新正式 Release 版本一致

#### Scenario: 版本更新不改下载入口
- **WHEN** 版本标注随新 Release 更新
- **THEN** 下载按钮仍指向稳定名固定链接，不改为含版本号直链

