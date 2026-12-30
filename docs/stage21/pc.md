# 21.2 十手四行全消与连续后继

## 适用入口

在可用的开局或中盘阶段开启以下字段。普通配置不增加求解开销。仅对无墙钟及无硬展开上限、无来袭干扰的请求启用额外规划。可沿用 PC 工作线程。单线程使用同一求解方法。三个规则集共享策略，落点与操作由各自游戏层检查。

```toml
[tactics]
pc = "auto"

[pc]
allow_opening = true
allow_continuation = true
allow_midgame = true

[strategy]
pc_chain = true
pc_four_line = true
pc_samples = 12
pc_overlap = true
```

`pc_samples` 为单次求解的供给补全上限，可填 0 至 5040。0 采用 12。5040 足以覆盖当前模型的全部余袋排列，适合离线复核。只有可见队列和袋状态相容时才补全，不把未知袋当成新袋。开启 `pc_expectimax` 仍对精确的已知路线排序。

## 决策路径

1. [PC 工作线程](../../crates/engine/src/resources/worker.rs)优先返回可见信息内已找到的全消方案。没有此类见证时，才考虑[四行规划](../../crates/engine/src/resources/four.rs)。空板最多十手，途中若已清一行，按剩余三行的面积继续。在 6 至 10 手范围内推算，短残局交回已有 PCF。已用过 Hold 的局面将保留块置于供给前方，空 Hold 允许第一次交换额外消耗一枚。
2. 补全到余下锁定数加一枚保留块，按不放回抽取的排列序号分层取中点，跨袋重新从七块开始。每个样本概率相同。调用已有 [PCF 铺砌](https://github.com/MinusKelvin/pcf/blob/64cd95557f3cf56e11e4c91a963fce9700d85325/src/combination.rs#L4) 和[顺序求解](https://github.com/MinusKelvin/pcf/blob/64cd95557f3cf56e11e4c91a963fce9700d85325/src/solve.rs#L96)，使用简单 SRS 旋转判定。每个补全检查最多 1024 组铺砌，至多收录 24 条见证，每组取第一个可行顺序。消行后逐格还原坐标，排除中途提早清空的路线。完整枚举余袋也不代表穷尽所有铺砌、踢墙或动作顺序。
3. 借鉴 [ZXCL 的可见前缀归并与边界估值](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs#L1)。每层先按已揭示前缀分组，同一观测只能选同一个动作。各组独立选最优动作后加总，重复铺砌不重复计分，未解补全仍在分母。已采样的未来方块只在计算中存在。
4. 命中数相同时，按可用的 Jstris 180° ZXCL 表、下一轮两行硬降概率、两步 CC DPC 接续覆盖排序。仅开放 CC DPC 时使用相应图谱。此处的后继值以真实可推断袋状态和剩余 Hold 计算。没有表时边界分值为零。
5. [Jstris](../../crates/games/jstris/src/search/configured.rs)匹配本地合法首手，[S1 和 S2](../../crates/games/tetrio/src/planner/control.rs)校验 Hold、操作计时、落点及下一次出生。只有匹配的根动作获得一次有限加分，主体为命中比例乘 240，接续奖励最多 40。该加分尚未调优。未完成的路线不设置已全消证据、不写入已确认 PC 缓存，下一手按实际补块重新计算。过期请求和取消结果不能交给下一手。

## 诊断与验证

Jstris 读取 `resources.four_line`，两季读取 `policy.four_line`。无可用建议时省略此字段。各项含义如下。

| 字段 | 含义 |
| --- | --- |
| locks、conditional | 目标剩余手数，是否使用未知补全 |
| hits、samples、outcomes | 同观测同动作的命中数、已检查补全数、全部补全数。用 hits / samples 表示有界估计 |
| nodes | 铺砌回调和策略回传节点的合计，独立于主搜索展开数 |
| reserve_mask | 命中时保留下来的块种位集，按 Piece 枚举编码 |
| dpc_hits、dpc_permille | 存在 DPC 接续的命中数、命中后的条件覆盖千分比 |
| next_pc_permille、boundary_milli | 命中后下一轮两行硬降覆盖千分比、可选表的平均边界编码乘千 |
| selected | 选中匹配的首手，不能据此推断整轮全消成功 |

```sh
cargo test --release --offline --locked -p aotaka-engine -p aotaka-jstris -p aotaka-tetrio --lib -- resources::four ten_lock
```

固定夹具从空场开始，当前和预览为 I、L、O、S、Z、T，余袋只有 J。首手有 840 种补全，分层取 12 种，8 种支持横放 I 于第 7 至 10 列。三套规则的单局面选招均采用该建议，未报告为已证实全消。另检查同观测不能提前分叉、相同见证不重复累计、全部余袋补全、空 Hold 和已有 Hold、过期任务及预算退化。

同一测试组还用 ILOSZTJ、ITJLOSZ、IOTJLSZ 三袋顺序生成逐手观察。每手只供给六个可见块、当前 Hold 和可推断余袋。先从条件建议、再从可见 PCF 见证取首手，通过 Jstris 的真实移动路径或两季的计时按键回放。三套规则均在第十手首次清空，共消四行，交换三次，保留 I。该测试直接执行规划器建议，完整决策器仍可依据安全和其他候选拒绝建议。
