# 隔离桌面驱动退出与卡会话恢复

2026-11-28 用当前工作树重建前端 `main-CIp3TjqU.js` 和 Rust `tauri/custom-protocol` 库，链接 `phase3-desktop-main.rs` 的内存合成凭据入口。桌面标识 `com.nextstory.finaldriverrecovery`。全部模型应答由本机回环服务提供。完整请求消息、界面文本、磁盘候选和失败尝试均在 [顺序日志](final-driver-recovery-events.jsonl)。

|动作|服务端请求累计|结果|
|---|---:|---|
|发送 A 普通消息、起草、试问|3|分别收到 `A_REPLY`、正文为 `DRAFT_ONLY` 的候选、`TRIAL_REPLY`。试问请求含 `TRIAL_QUESTION` 和关注材料 `FOCUS_ONLY`。|
|结束驱动并等待 3.5 秒|3|只结束桌面 PID 36640 的唯一直接子进程中匹配 `node.exe` 与 `driver.mjs` 的 PID 44648。|
|在原会话点击发送 `AFTER_KILL`|4|未刷新窗口。一次请求共 6 条消息，含 `A_ORDINARY`、`A_REPLY`，窗口收到 `K_REPLY`。|
|关闭会话，从该卡会话列表重开，显示旧试问后再等 1.2 秒|4|试问问答仍可见，磁盘候选正文保留。|
|点击发送 `AFTER_REOPEN`|5|一次请求共 8 条消息，含 A 问答及 `AFTER_KILL`、`K_REPLY`，窗口收到 `R_REPLY`。磁盘候选正文仍为 `DRAFT_ONLY`。|

逐条检查第 4、5 次请求的全部消息，`TRIAL_QUESTION`、`TRIAL_REPLY`、`FOCUS_ONLY`、`OTHER_DOC` 均出现零次。主动发送各增加一条请求，结束驱动和重开会话后的观察窗口内均无自动重发。

## 失败边界

前三次脚本分别止于动态拼接语法、桌面求值、会话输入框尚未挂载。第二次求值错误只留有通用错误文本，第三次明确定位到输入框为空。第四次已得到 A、草稿、试问三次回复，驱动进程的路径匹配式未命中，进程数检查使脚本中止，未执行 kill。改成按桌面父 PID、可执行文件名、驱动脚本名及唯一匹配校验后完成全程。日志中最后一组编号 1 至 5 为完整复测。本次覆盖已完成轮次后的空闲驱动退出，在途生成中断不在本次样本内。
