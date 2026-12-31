# 独立审查与清理
R17 未跟踪目录为固定点，以目录差异审阅 11 份 Rust 文件和 README。规格 objective.md，标准为目标树 AGENTS.md。下列为独立只读审查结果摘要。

- code-reviewer /root/review，APPROVE。缺数据或全超时仍可能空跑的 probe_edges 已改为显式要求样本，逐处先断言原拒发和同格恢复。sprint_pair 超时统计改用 ≥16667。Game::apply 统一守住出生前到期，测试先证明路径可重放，再确认错误时局面与供给不变。复核无遗留问题。
- architect /root/arch，CLEAR。核查 src/replay.rs 的供给隔离、src/runtime/session.rs 和 session/replan.rs 的观察、真实 held、原截止和剩余节点，src/search.rs 与会话默认。独立复核五处首次分叉及 R20 的 45 个成功 JSON。指出计时早于最终共享守卫，已分列批次。对原始数据和局部重跑不做跨批替换。

清理计划（原记录 ../../r18/00/cleanup.md） 已落实。删除重复选招分类，保留原始过期诊断，过期动作无按键无消耗。合并出生前过期检查，提取场景字段和候选解析。显式候选及超时停发为受测安全路径。无 UI 或新增依赖。行为锁定见 strict-new 和 recovered、测试 fresh_requires、expiry_is、pre_spawn_expiry、probe_edges，复验见 final.log、post。code-guard 原件和最终均 15 提醒，按文件、规则、符号无新增。tests 由 clippy 和运行测试覆盖。
