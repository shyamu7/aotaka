# 12.3　落点生成、规则与对战执行

本轮覆盖 Jstris、TETR.IO S1 和 S2。重点是让选定的落点能按本局规则执行，并能沿输入追到实际结算。[八个项目的 27 项核对结果](coverage.md)列出每项的固定版本、代码入口和边界。[S2 样例说明](../../../crates/games/tetrio/tests/fixtures/sold/README.md)逐项说明哪些结论能由样例支持。

## 先看本局规则

```sh
cargo build --release --locked
for mode in jstris-pc s1-pc s2-pc; do
  target/release/aotaka config --match-config "config/matches/$mode.toml" | jq '{ruleset,digest}'
done
```

下表仅适用于本地配置入口。`ruleset` 随 [配置快照](../../../src/config/mod.rs) 一起参与摘要计算。旧版 `--expect-config` 值需要重新执行 `config` 获取，已有回放仍按原有格式读入。战术开关管 Bot 是否主动追求目标，裁判独立判分。例如关闭 PC 搜索后，实际全消仍会得到奖励。

| 本地模型 | 旋转与旋消 | 全消奖励 | 垃圾结算 |
|---|---|---|---|
| [Jstris](../../../crates/games/jstris/src/rules.rs) | 配置席位仅允许 90°，只计 T 旋 | 覆盖为 10 行，连击照常更新 | 延迟 500 毫秒，可提前抵消，无消行时涨到期包 |
| [S1](../../../crates/games/tetrio/src/s1.rs) | 60 Hz，允许 180°，只计 T 旋 | 叠加 10 行 | 无额外延迟，无消行时一次接收当前积压，不交叉抵消 |
| [S2](../../../crates/games/tetrio/src/lib.rs) | 60 Hz，允许 180°，All-Mini+ | 叠加 5 行 | 默认发送后第 20 帧起可涨，每次最多 8 行，同帧交叉抵消 |

S2 开局前 14 锁按条件增加抵消额度。Surge 阈值字段采用本地从零开始的 B2B 索引。配置输出描述本地判法，不保证与特定线上房间一致。S1 和 S2 不共享攻击表。两季与 Jstris 都不向搜索提供隐藏块序或未来洞位。

## Jstris 如何减少软降中断

[首步生成器](../../../crates/games/jstris/src/moves.rs)保留最短合法输入。[后续层](../../../crates/games/jstris/src/moves/frontier.rs)按列位图枚举，每个出发高度仅采用第一个合法踢墙。配置搜索选定一手后，才对含软降的非回退动作调用[定点寻路](../../../crates/games/jstris/src/moves/route.rs)。这保留了搜索候选和原有顺序。

从 KasugAI 借用软降途中停顿、软降段数、平移和旋转按键数的优先级，最后按 Cold Clear 2 的思路比较软降格数。按这个顺序逐项比较，较低优先级的收益不能抵消较高优先级的损失。借鉴 clys，只优化既定目标。把是否正在软降纳入状态，合并姿态前先判定末次旋转的踢墙证据。超时、没有严格改善或复验不一致时沿用原路径。

[O 块回归案例](../../../crates/games/jstris/src/moves/tests.rs)中，右移后软降 19 格再右移，需要在空中停住。改为软降 20 格到底再右移，多一格却消除了中途停顿。两条路径都占据第 6、7 列最下方四格。`action` 和 `turn.command` 记录最终输入，换路时额外保存 `shortest_action`。TBP 回传目标时仍能用原先的最短路径确认同一手。

```sh
target/release/aotaka play --match-config config/matches/jstris-four-wide.toml --seed 42 --pps 0.5,0.4 --out target/route-j.tmr
target/release/aotaka replay target/route-j.tmr
jq '.diagnostics[][] | select(.shortest_action) | {shortest_action,action,confirmation}' target/route-j.tmr.config.json
```

## S1 和 S2 如何从误操作继续

[恢复命令](../../../crates/games/tetrio/src/record/recover.rs)接受整局 `actions` 数组的零基序号。前缀首字符 `P` 表示直接放，`S` 表示先 Hold，后面才是逐帧按键。这里模拟已按错一个方向。重复运行请换未占用的输出路径。

```sh
target/release/aotaka play --match-config config/matches/s2-pc.toml --seed 42 --pps 3,4 --frames 128 --out target/route-s2.json
target/release/aotaka s2-recover target/route-s2.json 0 SR
input=$(target/release/aotaka s2-recover target/route-s2.json 0 SR | jq -er 'select(.status=="recovered") | .input')
target/release/aotaka s2-fork target/route-s2.json 0 "$input" target/route-s2-branch.json
target/release/aotaka s2-replay target/route-s2-branch.json
```

把示例中的 `s2` 全部换成 `s1` 即可复核 S1。两季首手原输入均为 `SLLL...............H`。已执行 `SR` 后，恢复为 `SRLLLL.............H`，仍在第 20 帧落到 `[[0,0],[1,0],[1,1],[2,1]]`。其他局面允许锁定帧变化，分支重放才能判断后续影响。

- 原记录按动作复验，恢复只使用该手可见状态、原目标和已执行前缀。Hold 必须一致。非法按键、已经锁定、超时长或跨季输入报错。
- 前缀与录制相符时直接返回已验证的后缀，展开节点为零。发生偏离时，[逐帧模型](../../../crates/games/tetrio/src/physics.rs)保留重力相位、横移蓄力、接地计时和踢墙证据，扣除已用按键与时间，再搜索剩余输入。整条路径重放后，占格和本季旋消都相同才返回 `recovered`。
- `--max-nodes` 和 `--max-bytes` 默认及上限分别为 50,000 和 256 MiB。后者只计算保存的搜索节点快照，不含容器开销或进程其他内存。`unsupported_budget` 标明耗尽的资源，`not_found` 仅表示本次有限枚举没找到。恢复命令不改写原回放，也不自动控制线上对局。

## S2 外部建议与规则样例

[外部对手适配](../../../crates/games/tetrio/src/rival.rs)仅用于 `s2-duel` 已明确指定的可信本地 TBP 对手。按原顺序验证最多 64 条建议，超过上限拒绝整批。按是否 Hold 分别缓存可达路径，再逐条核对方块、占格、旋消和实际逐帧输入。有消行必须匹配旋消。无消行优先精确匹配，只有结算等价时才接受其他旋消标签并记录 `zero_spin_equivalent`。

空列表表示无方案，非空列表全部失败则报错。接受首个可执行项后，`selected_rank` 记录零基序号，`rejected` 按原顺序列出此前的失败原因。改选后清空第一项专属的击杀、爆发和目标信息。[子进程测试](../../../tests/s2_replay.rs)覆盖首项悬空、次项合法、回放不再启动对手的情形。

直接复用 s2-bot-lab 的 MIT 样例，本次增加 13 份，合计 21 / 23 份与固定版本逐字节相同。五个六行棋盘共核对 93 个硬降目标，其中预填满行的封井盘只比静态几何。另核对两条可达目标、踢墙、旋消、同帧排队、拆包、涨行、攻击阶段和取整。静态姿态能得分，仍须另验出生路径。上游样例使用的全消奖励、涨行上限和取整与本地不同时，分别断言双方结果。

两份未引入的样例是 `garbage-confirm-arrival` 和 `fallback-policy`。前者需要网络包标识及到达确认，后者约束特定搜索器。Zetris 在外部改板后平移旧目标的做法也未接入，当前记录缺少可据以确认这种变化的现场状态。

## 验证范围

与 12.2 的本地构建对照，种子 42，使用仓库同名配置。Jstris 为 0.5 / 0.4 PPS，两季为 3 / 4 PPS、480 帧。每局重新读取回放，并将决策诊断与裁判结果逐手对应。

| 配置 | 双方落锁合计 | 输入变化 | 核对结果 |
|---|---:|---:|---|
| jstris-pc | 162 | 2 | 占格、旋消、时刻与结算一致 |
| jstris-book | 162 | 2 | 同上 |
| jstris-four-wide | 162 | 5 | 同上 |
| jstris-cc | 162 | 4 | 同上 |
| s1-pc | 56 | 0 | 动作、事件、摘要一致 |
| s2-pc | 56 | 0 | 同上 |
| s2-response | 56 | 0 | 同上 |

13 次换路均从两段软降减少到一段，原输入都能在 `shortest_action` 找回。以上是固定输入下的执行回归，不能用来推断胜率或实际按键耗时。

工作区 Release 测试通过 485 项，默认忽略 16 项。另跑 5 项相关忽略测试，包括一万局面差分、带 Hold 的可达局面、100 局回放、交换供给和 TBP 子进程。`attack` 构建通过 222 项，Python 三套测试共通过 162 项。另通过格式、Clippy、Release 构建，以及默认、禁用 PC、启用定式三组 Worker 与原生对照。各构建含重复用例，不能相加计为独立覆盖。
