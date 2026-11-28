# file-management-ui Delta Specification

## ADDED Requirements

### Requirement: 文档管理顶栏操作按钮水平居中

文档管理页顶栏（`.file-manager-toolbar`）SHALL 采用三栏网格布局（左：项目名与页面标题｜中：操作按钮组｜右：状态提示位），使「新建文档」「新建文件夹」「导入」「导出」四个并列操作按钮相对顶栏真正水平居中：
- 左侧项目名与标题容器 SHALL 允许收缩截断（`min-width: 0`），长项目名 MUST NOT 将中间按钮组顶偏；
- 状态提示 `#fm-status` SHALL 位于右侧独立槽位，MUST NOT 通过 `margin-left: auto` 挤压中间按钮组；
- 窄窗口下顶栏 SHALL 优雅折行，按钮组与标题不发生重叠。

#### Scenario: 顶栏四按钮在常规与长项目名下保持水平居中
- **WHEN** 用户进入文档管理页（含较长项目名称时）
- **THEN** 「新建文档」「新建文件夹」「导入」「导出」四个按钮作为一个整体相对页面顶栏水平居中，不因右侧空状态位或左侧项目名而偏移
