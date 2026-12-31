# R13 终审
仅三个独立只读专项。先读 objective.md，按分配项独立审查，禁止再派人，勿写代码、启动其他流程、改目标或重跑整套对局。项目 tgm-independent/tgm，HEAD 4ac2aee 不含 tgm/，本轮提交列表为空。r12/engine.diff 两份原始文件按 r4/sources.sha256 核对，另含新增 example。项目标准在上级 AGENTS.md、tgm/README.md。范围为 R4 后交付。每人独立给出可追溯证据及阻塞，400 字左右，到邮箱并完成自己的任务，Subagent skip reason 单列。
1. worker-1 专职 code-reviewer。按 ~/.codex/prompts/code-reviewer.md 与 ~/.agents/skills/code-review/SKILL.md 的 Standards 和气味清单检查增量及质量，区分真实违规和判断项。给 APPROVE / COMMENT / REQUEST CHANGES。无需子代理。
2. worker-2 专职 architect。按 ~/.codex/prompts/architect.md 做 Spec 及架构不变量审查。核实预览边界、预排约束、过期安全性、离线独立、Windows 局限和总目标符合性。核对 r12/00.md、r11/00.md 与源码。给 CLEAR / WATCH / BLOCK。
3. worker-3 独立验证测量。核对 r11/plan.md、metrics.jsonl 和 r12/chain.csv 等，复算配对分组、验收口径与例外，给 PASS 或指出问题。
