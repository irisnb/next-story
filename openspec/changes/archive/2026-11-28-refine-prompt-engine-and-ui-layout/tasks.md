# Tasks: refine-prompt-engine-and-ui-layout

## 1. 写作页工具栏与文档管理布局修复
- [x] 1.1 修复 `src/ui-v5.css` / `src/styles.css` 中 `.ol-style-row`、`#btn-ordered-list` 与 `.ol-style-trigger` 样式，使主按钮恢复 36×36 同轴居中、右下角轻量角标触发子菜单，并兼容 `.toolbar-overflow-menu`
- [x] 1.2 重排 `index.html`、`src/ui-v5.css`、`src/styles.css` 中 `.file-manager-toolbar` 为三栏网格（左标题截断 / 中四按钮组水平居中 / 右 `#fm-status`），移除 `#fm-status` 的 `margin-left: auto` 推挤并补窄窗折行样式

## 2. 前后端彻底清理「旧记录」与补齐直接建卡/试问接线
- [x] 2.1 在 `src-tauri/src/chain_library/engine/` 新增直接建卡命令 `card_create`（固定类别 + 字数校验，直接落盘不建空会话）并在 `src-tauri/src/lib.rs` 注册
- [x] 2.2 清理后端 `engine_legacy_index`、`preset_deleted_list` 及仅服务旧记录只读回看的孤立命令与对应测试；保留现役卡片历史版本、卡片会话与试问记录存储不动
- [x] 2.3 清理前端 `src/making/engine-api.ts` 与 `src/making/engine-page.ts` 中 `legacyIndex`、`deletedPresets`、`legacy()`、`openOld()`，接入 `createCard` 命令
- [x] 2.4 在 `src/main.ts` 向 `setupMaking` 透传 `trialFocusTitle`（当前写作关注文档标题），并在前端支持卡片页直接点击「试问」自动复用或按需创建承载会话

## 3. 提示词引擎 UI 结构、零跳动顶栏与多卡规则重整
- [x] 3.1 重构 `src/making/engine-page.ts` 与 `src/ui-v5.css` 布局骨架：恒定全局在用状态条 + 左栏 232px（`预设 | 卡片` 两段切换，移除「重新读取」与假类别切换钮，仅报错时给「重试」）+ 右侧全宽固定顶栏（56px，位于主画布和右侧面板之上）
- [x] 3.2 实现卡片库左栏多卡规则：说法卡/做法卡上下双独立限高（50%）细滚动区、分组计数与折叠、超过 6 张自动显示搜索框与 `全部 / 说法 / 做法` 真筛选、在用预设引用卡置顶带小红点
- [x] 3.3 实现未保存新建卡片「草稿」直现左栏对应分组顶部（虚线 + `草稿` 标，未聊未写不留空壳，点开即续写、保存转正或放弃草稿，预设选卡不列出草稿）
- [x] 3.4 重构预设页：顶部固定五段横向提示词结构图（固定节点就地展开只读说明、自定义节点与下方双栏高亮联动、展示合计字数）+ 下方双栏各自独立细滚动 + 栏头「＋ 添加」（搜索、已选置顶、支持「新建并加入」）+ 顶栏精简为改名/启停/轻量删除
- [x] 3.5 重构卡片页与右侧面板/抽屉：固定 `[直接编辑]` `[试问]` `[AI 陪改]` `[⋯]` 四钮零跳动顶栏；统一命名「试问」；右侧按需展开「试问」或「AI 陪改」面板（头部仅标题+`✕`）；AI 起草直接落入左侧可编辑稿纸并附实时字数计数（`2000` / `400`），取消二层 `engine-card-preview` 弹窗；未保存直接编辑切走前弹应用内确认；「历史版本」「过往会话」「试问记录」改为右侧滑出对照抽屉

## 4. 自动化测试与真实桌面验收
- [x] 4.1 更新/补充前端与 Rust 单元测试（`npm run test:frontend`、`npm run test:rust`、`npm run build`、`npm run clippy:rust` 全绿），覆盖直接建卡、旧记录清理、多卡筛选、草稿转正与零跳动状态切换
- [x] 4.2 启动真实桌面窗口进行端到端真机冒烟与视觉检查：核验写作页「编号样式」居中与溢出菜单、文档管理四按钮水平居中、提示词引擎 5 段结构图、双独立滚动区、0px 按钮不跳动、直接编辑/试问/AI 陪改/右侧抽屉全流程，并将证据记入 `verification/`
