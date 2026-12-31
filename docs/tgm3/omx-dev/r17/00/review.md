两路独立首次审查均认为无 ARE 时未验证首帧按键边沿，代码审查 REQUEST CHANGES，架构 BLOCK。复现见 before.csv、red.log。已用 ultragoal record-review-blockers 登记。按控制器既有规则判定，未把旧回放验证更名为严格交付。
清理复审：首帧检查归入 Pending::can_start，上一批次的预测和已接收凭据一致性归入 Previous::matches，复用 Physics::accepts，拒绝无法以单个 signed turn 表达的混合按键。旧 API 显式保留，无静默降级或重发。检查从 before-guard.json 的两条新错误回到零，r15/00/r15-guard.json 与原件比较 10→9 处既有提示。重跑命令见 r15/00/verify.zsh、r17/final/check.zsh。

G004 独立复审。standards（code-reviewer）APPROVE，独立重演 ARS 91762032 在 10756 拒发，核查 Previous::matches 条件未丢失，未发现其他问题。invariants（architect）CLEAR，独立核对 24 条轨迹，确认 5 条冲突与两次复验一致，正 ARE、旧回放、默认策略、可见信息和配对保持。两位均指出 5 条停发不计连续成功。
