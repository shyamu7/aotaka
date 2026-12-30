# 12.8　离线训练与实验

覆盖 Jstris、TETR.IO S1 和 S2。[来源对照](coverage.md)列出 5 个项目的 11 项机制与 36 个固定源码位置。可以训练手工评分参数和统计对手模型，或只导出样本。默认对战不开训练记录，不加载离线模型。没有引入神经网络。

## 采集与复验

从仓库根目录使用 Release 引擎、Python 3.10+。统计拟合与 Nana 优化器需要 NumPy，本轮使用 2.2.6。首次运行用新目录。下面最后三条命令的 `RUN_ID` 替换为第一局输出中的 `id`。

```sh
cargo build --release --locked
python3 -B -m tools.lab.training record match.s2-selection 42
python3 -B -m tools.lab.training summary RUN_ID
python3 -B -m tools.lab.training dataset RUN_ID --out target/s2-data
python3 -B -m tools.lab.training compare RUN_ID left 1 0 15
```

可选模板还有 `match.jstris-response` 和 `match.s1-response`。采集使用研究台已有的双席归档与本机引擎校验。`record` 仅在本次进程设置 `AOTAKA_TRAINING_TRACE=1`，只对 `play` 生效。两席要求 `search.budget_us=0`，可用 `max_expansions` 限制计算量。固定工作量避免记录耗时改变选招。采集文件比普通回放大。

[导出入口](../../../tools/lab/training.py)沿用[实际落锁核对](../../../tools/lab/samples.py)。先检查归档、配置、图谱、旁车、录像摘要，再用本地裁判重放，逐手对齐观察、席位、实走确认和指令。忽略截止时仍在操作的块，拒绝强制战术和弃权。同一批次限定同一规则，拒绝重复的配置与种子。普通 `samples` 保持原格式。候选分数和访问量属于引擎注释，复验只能证明实走及结算，未重新运行搜索证明每个未选分支。

### 输出

| 文件 | 用途 | 解释 |
|---|---|---|
| `features.csv` | 逐手手工特征矩阵 | 由归档、席位和锁号关联到 JSONL。7 个标量和两组十列，共 27 项 |
| `locks.jsonl` | 带当前候选、目标、实走和裁判信息的样本 | 每局先左后右，按各席锁号递增。跨席对齐要用 `time_ms` 或 `frame` |
| `summary.json` | 每局指标与导出清单 | 汇总候选、合并、无同层分数和缺失手数。复核通过后才发布目录 |

[首手特征](../../../crates/engine/src/scoring.rs)取当前 `scoring` 计算口径。`columns` 是十列列高，`well` 是最低列的独热向量。另有埋深、最低面以上的洞、底高、操作风险、抵消、抢攻与等待四消。`jeopardy` 和 `rush_sent` 保留除法前的小数精度，还原评分时应在乘以参数后向零截断。特征依赖本次配置的埋深上限和等待高度，只解释首手附加项，不能直接还原整条路线总分。

[根索引](../../../crates/engine/src/training.rs)按可执行的完整输入排序，包含 Hold。来自本地搜索生成且可存活的首手，同一输入合并，保留不同操作路径。每手从 0 编号。Jstris 按本轮束宽各完成层生成的子项计数，两季按各层保留的路线计数。`policy.visits` 将全部访问量归一化。任何未归并的分支都阻止导出。首手在最后完成层已无后继时保留其访问数，分数为 null。选中首手使用实选续招分，其他首手用该输入在同层的最高分，均不含最终敌情再排序加分。

`compare` 的两个索引取自该行的 `training.candidates`，示例适用于上面的 S2 模板与种子。工具核对同一归档、席位、锁号、观察、规则、引擎、配置、图谱和深度。无同层分数时拒绝比较，返回差值为后一项减前一项。此限制避免两个看似相同的棋盘隐藏着不同的来袭时钟。

### 分布与价值目标

- `policy.mask` 指明有同层分数的候选。`target` 默认将 70% 赋给实选指令，加上全体有分数项的 30% 温度分布。先减最高分再做 softmax。`--temperature` 默认 3，`--soft` 默认 0.3，来自 KasugAI，尚未按本地分值尺度调优。
- `value.win` 为胜 1、负 0、双败 0.5、到时未决 null。`attack_minus_rise` 为从本手起本席最多 30 手原始攻击减实涨，再除以 10。`topout` 表示这段窗口内本席是否被判负或双败。到时截断且未满 30 手时，后两项也置 null。缺少候选的锁仍计入其他手的统计窗口。
- `summary` 先比胜负，同场再比原攻、全消，另报送出、抵消与实涨。`metric_leader` 仅是指标顺序。参考 clys，连续消行次数减一得到 REN，断连才计入 6–7、8–9、10–11、12 以上四档。`active_ren` 单列终局尚未断开的连击。

## 对手模型

```sh
python3 -B -m tools.lab.training fit RUN_ID --out target/s2-model.json --iterations 3
python3 -B -m tools.lab.training draw target/s2-model.json 0,0 3,4 5,8 \
  --observed 0,0,0 --observed 2,2,3 --seed 42
```

`fit` 可接多个同规则、已复验的双席归档，普通归档也可使用。[本地适配器](../../../tools/lab/opponent.py)按锁定时间归组，同刻双方先抵消和涨行，再互加实际净送出的新包。两季不能用生成建议时的待收量替代锁定时的待收量。每席单独形成序列，保留末手原攻，判负附加一次死亡事件，到时未决不附加。输入只取裁判结果，不使用未公开供给进行预测。

[复用的 Nana 拟合器](../../../third_party/nana/README.md)包含 8 个隐状态、6 档新来袭、3 档压力、10 档静默间隔和 9 种发射。无法从样本中划出三档压力时采用 4、8 行分界，记录 `fitted_limits=false`。`draw` 的每个输入为新增来袭、当前待收。可用重复的 `--observed` 按时间传入此前新增来袭、当时待收、原攻，先前向更新后验再采样。模拟死亡后下一步从初始分布重启。该命令使用外部给定的场景，未把离线真值接入 12.7 实战估计。

## 调参与独立评估

按[调参说明](optimize.md)运行 SPSA、PSO、CMA-ES 或种群互赛。用已完成的 `target/tune-s2/state.json` 运行下例。TSD 检查仅适用于 Jstris。外部联赛文件走[独立的 TTRM 工具](replay.md)，不接受为本地已复验训练归档。

```sh
python3 -B -m tools.lab.promote --match-config config/matches/s2-selection.toml \
  --state target/tune-s2/state.json --start 2000 --pairs 8 \
  --holdout 3000 --holdout-pairs 4 --mode score --out target/gate.json
```

[晋升评估](../../../tools/lab/promote.py)读取已有候选，核对检查点、引擎与配置，保持原 PPS 和帧上限。克隆原左席作为基准，在候选一侧应用推荐权重。每个种子两局交换席位，按候选视角取均值，计为一次观测。调参、全部预留晋升种子和独立留出区间不得重叠。判定提前结束时仍按预先划分的区间跑留出集，留出结果不反过来改变判定。跨报告复用种子仍须自行追踪。

- `score` 检验 0.5 对 `(1 + effect) / 2`。双败半分，含任一未决局的配对不计入比分证据，留出比分同样处理。`net` 采用配对净送出差，检验 0 对 `effect`，到达相同时限也可比较已送出量。至少 8 对且有非零方差才使用高斯公式。
- 默认 `effect=0.1`、`alpha=beta=0.05`。逐对检查上下界，达到最大对数仍未越界时为 `inconclusive`。分数似然与样本方差是近似处理，不保证实际误判率。该命令只写报告，任何结果都不改默认配置。

## 本轮验证

目标为复验已落锁指令、保持原出招、确认调参恢复一致和种子隔离。用固定局数检查数据链，未按这些对局调整默认参数。种子 42，各用上面同名模板，默认双方 2 PPS，两季各 1200 帧。拟合示例取 3 轮，检查模型输出与按种子采样，不评估预测精度。

| 模板 | 已锁定 | 含候选样本 | 根输入数 | 末层无分数 | 拟合序列步数 |
|---|---:|---:|---:|---:|---:|
| jstris-response | 210 | 209 | 8504 | 7362 | 211 |
| s1-response | 80 | 80 | 3322 | 3067 | 80 |
| s2-selection | 80 | 80 | 3344 | 3081 | 80 |

- Jstris 有一席第 105 手为 `no_surviving_move`。保留裁判结算，跳过该手的候选导出。拟合多一步对应一次死亡。三局共 15170 个根输入，未归并数为零。369 条候选样本的实选指令均与落锁一致，访问分布与混合目标各自归一。S2 左席首手第 0 和 15 项得分为 −162 和 −158，差值为 4。
- 默认关闭时，7 个已有模板与 12.7 二进制对照，配置摘要、结果和 816 次锁定动作一致。[采集开关测试](../../../tests/configuration.rs)另对三规则开关采集、固定节点、扩宽截断和墙钟预算拒绝作回归。
- [四种优化器的断点复验](optimize.md)通过。另在三模板用 SPSA 和种子 51、52 调参，101、102 做比分晋升，201 留出。双方 2 PPS，两季 120 帧。每对至少一局到时，均无完整比分配对。S2 另用 301 至 308 做净送出检查、401 留出，未达到判定条件。以上均为 `inconclusive`。
- 格式、严格 Clippy、Release 构建通过。工作区测试 556 项通过、16 项默认忽略，另执行其中 3 项本地对战与子进程回归并通过。`attack` 另有 227 项通过、5 项忽略。Python 的 scripts、browser 和 tools/lab 分别通过 131、5、44 项。默认 Worker 与六组配置 Worker 验证通过。[TTRM 工具](replay.md)通过 20 项测试，限合成数据，未用真实联赛文件验收。
