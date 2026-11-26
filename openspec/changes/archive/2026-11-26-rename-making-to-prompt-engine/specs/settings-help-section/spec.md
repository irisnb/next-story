## MODIFIED Requirements

### Requirement: 常见问题的内容与展开交互

常见问题 SHALL 以可展开问答列表呈现：初始收起，点击问题展开对应答案，再次点击收起，各条目状态互不影响。问答内容 SHALL 与定稿一致（十一条，含「API 是什么？怎么获取？」）：第 1 条「界面四个标签各管什么？」与第 10 条「提示词引擎怎么用？」以 change `rename-making-to-prompt-engine` 的 design.md 附录 A 为准，其余九条沿用已归档 change `2026-10-22-first-run-guide-and-help` 的 design.md 附录 B；问答并 SHALL 与已归档规格的真实行为一致，MUST NOT 承诺未实现能力。

#### Scenario: 展开与收起

- **WHEN** 用户点击某条问题
- **THEN** 该条答案展开；再次点击收起；其余条目展开状态不变

#### Scenario: 内容与行为一致

- **WHEN** 验收时核对十一条问答中的行为承诺
- **THEN** 每条承诺均与已归档规格一致，无未实现能力表述
