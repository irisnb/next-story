# frontend-ui-v5 Delta Specification

## MODIFIED Requirements

### Requirement: 响应布局和工具收纳保持可用

写作页左侧格式工具栏中的有序列表「编号样式」复合入口 SHALL 与上下其他 36×36 工具按钮保持严格同轴居中对齐，MUST NOT 因外层宽度或主按钮缩窄而向左偏移：
- 主按钮 `#btn-ordered-list` SHALL 保持标准 `36×36` 居中尺寸；
- 编号样式下拉触发器 `#btn-ordered-list-style` SHALL 作为紧贴主按钮右下角的轻量触发角标呈现，点击或键盘触发后弹出编号样式菜单，不挤偏主按钮中轴线；
- 在矮窗口工具栏收纳进溢出菜单（`.toolbar-overflow-menu`）时，该复合入口 SHALL 同样在 `36×36` 网格单元内居中对齐且编号样式子菜单保持可用。

#### Scenario: 编号样式图标在主工具栏与溢出菜单均同轴居中
- **WHEN** 用户在写作页查看左侧工具栏（及矮窗口下的工具溢出菜单）
- **THEN** 「编号样式」主图标中心线与上下其他工具图标完全对齐，右下角小三角可正常展开编号样式菜单
