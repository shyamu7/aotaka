# 12.9　对战调试与验证

Jstris、TETR.IO S1 和 S2 的配置版对战现在可以逐手对照决策与实走。[来源对照](coverage.md)列出本阶段涉及的 7 个项目、11 项机制和 28 个固定源码位置。[原生与 WASM 对照](parity.md)单独列出测试入口与资源许可。本阶段保留现有选招策略和默认配置，未引入神经网络。

## 从一局开始

从工作树根目录运行，使用 Rust 1.88+、Python 3.10+。以下命令只采集一局，日志文件与导出目录必须使用新路径。把第二条 Python 命令里的 `RUN_ID` 替换为上一条输出的 `id`。可把模板改成 `match.jstris-response` 或 `match.s1-response`。

```sh
cargo build --release --locked
AOTAKA_DEBUG_LOG=target/s2-session.jsonl python3 -B -m tools.lab.training record match.s2-selection 42
python3 -B -m tools.lab.debug RUN_ID --journal target/s2-session.jsonl --out target/s2-debug-run
```

研究台打开这局并拖到目标手，先看“预判”和“实走区间”，再展开本手记录。显示的预判属于发出这条指令时的局面。下一手可因对手攻击、来块或预算变化而重选。日志与候选采集均可关闭，普通配置版对局仍有已完成路线和工作量。

| 文件 | 用途 | 核对方法 |
|---|---|---|
| `actual.jsonl` | 复验过的实走、落锁前观察与裁判结算 | 以 `seat, lock` 为键，按裁判事件顺序读取 |
| `left.jsonl`、`right.jsonl` | 两席的命令、路线、意图与工作量 | 以 `seat, ply` 对应实走，`pending` 尚未落锁，缺少预判时保留空值 |
| `candidates.csv` | 采集模式下的根动作、访问数与评分 | `selected` 标记实选，`--current-only` 按块种过滤，Hold 换到同种仍保留 |
| `manifest.json` | 计数、原始记录与引擎摘要 | `--journal` 另核对生命周期次序、配置和回放摘要，保存对应日志的摘要 |

[导出入口](../../../tools/lab/debug.py)沿用[逐手复验](../../../tools/lab/samples.py)。先检查双席快照和原记录，再用引擎从回放重建实走，核对命令及预判首手的块种、Hold 与四格。未落锁的两季指令不计入实走和候选表。仅接收已有落锁的正常归档，沿用禁用 force 和弃权局的限制。排查外部引擎弃权时看原生日志。老归档不会补造路线、收益或访问量。

## 读数

- [计划分类](../../../crates/engine/src/debug.rs)将来源标为 ordinary、book 或 pc。`aim` 按路线内全消、定式、前三手下挖、起始连消、前三手送出或清行、搭建的顺序解释。`target` 从首手起数连续消行手数，`available` 是已检查分支中见过的最长前缀。两者都不含入场前的连击数。分支受可见预览、束宽、保留方式和预算限制，未另算理论极限。
- [Jstris](../../../crates/games/jstris/src/search/configured/plan.rs)用父索引重建同一分支，未知垃圾洞位不写进列，`virtual_rise` 单列偏移。[两季](../../../crates/games/tetrio/src/record/routes.rs)保留逐手按键、落锁帧和涨行前盘面。实际同时攻击与抵消仍以裁判为准。没有已完成路线的直落不补预测。
- `interval` 统计同一席自上次实走确认后的搜索次数、命中、工作量、并发数与可测耗时。`beam_parents` 是计入预算的父节点，`nps` 按主动搜索累计微秒换算，不含两手之间的等待。无可用时钟或分母为零时留空。Jstris 重复建议沿用原答，命中计入下一次新答或确认，重启清空。两季每次出块只发起一次建议，统计覆盖不同宽度轮次。不要拿该数值直接与外部引擎的访问量比较。
- [根候选](../../../crates/engine/src/training.rs)沿用本地整数单位，`scale=1`。`immediate` 是第一手收益，已包含在整线累计收益 `gain` 内。`score = gain + position`。不在最后完整层的根保留访问数与可得的首手收益，后三项留空。实选保留被选路线的值，其余根取该层最佳延续。候选采集要求两席固定工作预算，普通局导出仅有表头。
- `AOTAKA_DEBUG_LOG` 启用[原生日志](../../../crates/engine/src/debug/journal.rs)，独占新文件，按序逐行写入。双席单局可用 `--journal` 关联。直接运行 TBP 或 duel 时可另查启动、握手、非法建议、子进程退出与主进程结果。日志不占协议标准输出，不把路径传给子进程。强制终止时可能没有尾事件。外部错误只摘录至多 8 个候选的有限字段，根访问量缺失时保持未知。
- [S2 外部建议](../../../crates/games/tetrio/src/rival.rs)在同一批回复里按 Hold 和格子索引真实路径，核验键包含 Hold、块种、格子和旋消。局面、时钟与规则在该批内固定，命中不沿用排名或首项专属解释。下一批重新核验。

## ZXCL 离线投影检查

```sh
python3 -B -m tools.lab.projection --zxcl /path/to/zxcl --raw target/zxcl-probe.txt
```

[包装器](../../../tools/lab/projection.py)在临时目录构建固定版本的原始 probe。只用可信本地克隆，所需表从该提交解压。可用 `--source /path/to/field_source.u40.bin` 追加 PCFLDSR1 成员扫描。未提供成员集时只核对 Hold L、可见 OJLIST、袋余 Z 的固定边界。隐藏补全只供离线测试，后续故意丢块的 H1 场景单独保留在原始文本中。

## 本轮验收

| 检查 | 实际结果 |
|---|---|
| 12.8 同配置对照 | 种子 42，Jstris 的 pc、book、four-wide、cc 各 162 手，双方 0.5、0.4 PPS。S1 pc、S2 pc 和 response 各 56 手，双方 3、4 PPS，480 帧。合计 816 手的指令、落点与结算一致 |
| 三套规则固定工作量归档 | 种子 42，按上面三个模板各跑一局。Jstris 210 手中 209 条计划，最后左席 no_surviving_move。S1 和 S2 各 80 手都有计划。369 条计划首手全部对上。全候选依次 8504、3322、3344 条，按当前块种筛选后 4653、1904、1897 条 |
| 中途截断 | S1 和 S2 各跑至 51 帧，双方 3、4 PPS。每局 5 条实走、2 条 pending，未落锁动作不产生评分行 |
| 对照工具 | Aotaka S2 两端各 8 例、20 条排序路径一致。上游 8 例固定答案，原生 3 项、JS 2 项通过且无跳过。四盘七块两种模式共 56 组，几何和逐帧各回放 900 个落点 |
| ZXCL | 基础与扩展各 210 条补全都完成四行全消，缺键和死路均为零。未提供完整成员集，不能推出全表无漏解 |
| 工程回归 | 格式、工作区严格 Clippy、Release 常规测试 564 项通过、16 项默认忽略。另跑 3 项本地对战、2 项 Jstris 落点差分和 1 项 S2 示例。attack 构建 228 项通过。Python 185 项、Web 21 项及生产构建通过。默认 Worker 和 6 组配置版通过。浏览器逐一切换三套规则并拖动回放，均看到预判与实走区间 |

这些检查验证记录一致性与可复查性。未评估墙钟预算下的胜率或耗时改善。
