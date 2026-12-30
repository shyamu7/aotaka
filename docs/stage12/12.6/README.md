# 12.6　全消、定式与战术

针对 Jstris、TETR.IO S1 和 S2 的配置搜索。[24 项对照](coverage.md)列出八个项目的 73 个固定源码位置。5 项沿用现成能力或直接复用，5 项按规则适配，11 项部分实现，2 项受原算法供给条件限制，1 项未接入。三套规则的基础裁判和默认战术开关保持不变。

## 使用方式

在 [默认文件](../../../config/default.toml) 中取消 `[strategy]` 和需要的字段注释，或在单个 Bot 配置中覆盖。也可在研究台双席实验的「全消、定式与连击策略」分别设置。新权重默认均为零，范围 −100 至 100，负数扣分。`tactics` 决定对应专项是否可用，`strategy` 决定怎样使用它。下面的数值只用于检查配置与执行。

```sh
cargo build --release --locked
target/release/aotaka play --match-config config/matches/s2-pc.toml \
  --seed 42 --pps 3,4 --frames 480 \
  --set left.strategy.pc_order=attack --set left.strategy.pc_reuse=true \
  --set left.strategy.book_depth=3 --set left.strategy.slot_limit=2 \
  --set left.strategy.slot_lines=14 --set 'left.strategy.ren=[3,6,9,12,18]' \
  --out target/tactics-s2.json
target/release/aotaka s2-replay target/tactics-s2.json
jq '.decisions[] | select(.evaluation.strategy) | .evaluation.strategy' target/tactics-s2.json
```

再次运行请换空闲输出路径。示例仅改变左席。本地一次运行有 24 条左席评价记录，回放与原局摘要一致。Jstris 的逐手数据在旁车配置文件的 `diagnostics.left[]` 或 `diagnostics.right[]`，读取 `strategy`。两季读取 `decisions[].evaluation.strategy`。`last` 只说明选中路线末步，`fills` 是虚拟填槽次数，其余是分项分数。`pc` 给出多解候选数、可行数、优选路线的成本和原攻。`pc_reused` 说明本手是否取用了旧目标。最终是否采纳另看 `pc_hint.selected` 和实走确认。

## 从候选到落锁

[PCF 适配器](../../../crates/engine/src/resources.rs)沿用固定提交 `64cd955`。非空、最高六行、至多四手，须满足可见供给、阶段与来袭限制。有限墙钟预算时跳过 PCF 求解、下一块估计、续招查询和定式后继排序，保留原有常规搜索及各自的限时回退。

| 设置 | 行为 |
|---|---|
| `pc_order = "first"` | 保留第一条可重建硬降解。多解模式先保留这条路线，再允许 PCF 的简单旋入，额外枚举最多处理 64 个回调，优先不同首手。两种多解模式均向规则层交付至多八条路线 |
| `pc_order = "fastest"` | [Jstris](../../../crates/games/jstris/src/search/configured/strategy.rs)逐手生成合法路径，比较优化前输入总数，含 Hold。[两季](../../../crates/games/tetrio/src/planner/strategy.rs)按逐帧模型比较完成帧差。同成本再比原攻 |
| `pc_order = "attack"` | 按各自裁判累加原始攻击，同攻再比成本。每条路线逐锁核对占格、Hold、队列消耗及清行后的盘面。保留优选提案供主搜索竞争，普通安全路线仍能获选 |
| `pc_reuse = true` | 仅在同席下一手的锁数、棋盘、Hold、已知队列前缀和深度匹配时复用剩余目标。Jstris 须确认上手，重启、改招或涨行会中断。两季在本地模拟的下一次观测核对。新手重新生成合法动作，丢弃旧按键、分数和耗时 |
| `pc_odds` | [估计器](../../../crates/engine/src/odds.rs)在短后缀低盘枚举公开余袋可能揭示的下一枚。按首手的方块、Hold 和占格去重，每种补全最多计一次。命中数除以全部补全数再乘权重，整数截断。仅作用于当前层地形分，不能提供 PC 成功证据 |
| `pc_exclusive = true` | PC 时跳过额外的顺序、反击和捐献等动作奖励。Jstris 也跳过原有连击、旋消及 B2B 专项奖励。实际原攻、抵消、涨行、自然全消和两季的局面储备照常结算 |

例子中棋盘按十列从左到右书写，最低位为底格。`[3,3,3,3,0,0,0,0,0,0]` 配合 O、I、I 可分别走出清行序列 0/1/1 与 0/0/2。三套规则的回归都要求至少两条路线通过本地验证。另一个短后缀 `[0,0,3,3,3,3,1,1,1,1]`，可见 O、T，余袋 I、S、Z，首步左侧 O 的几何命中为 1/3。后者只验证估计，未把假设块放入可执行队列。

## 定式选择

`opening.allowed` 继续控制家族及顺序。`book_depth` 为 0 时保留原有查表顺序，1 至 6 表示在当前落点后继续看几手。每步按清行后的棋盘、Hold 和袋约束重新查询。对同一批首手使用相同的公开余袋补全，最多额外枚举一枚。优先满足显式家族顺序，再比较跟满或完成的次数与总进度。[图谱排序](../../../crates/engine/src/resources/ranking.rs)共享 8192 次递归展开额度，超限整批退回原顺序。后继只证明几何与供给相容，首手另经游戏侧验证。

[可选 KasugAI 图谱](../../../third_party/README.md)保留候选与章节的多对多关系。`exclude = ["ka-kuromitsu:1巡目"]` 表示家族精确匹配、章节按片段匹配。名称必须存在于当前构建。空数组清除继承的排除项。单次推演不能把两个不同变式的边拼接起来。默认构建仍含 Cold Clear 的 3650 条记录。验证用的可选构建共 36764 条记录。

## 手工战术评分

[共同评分实现](../../../crates/engine/src/strategy.rs)在各自规则完成模拟后读取结果。Jstris 仍沿用深度折扣，两季沿用原攻防和帧数结算。未证实的机会只影响局面，跨手动作奖励要求同一分支实际发生。

| 字段 | 触发条件 |
|---|---|
| `slot_limit`、`bag_slots` | [虚拟填槽](../../../crates/engine/src/slots.rs)最多 0 至 3 次。默认统计 Hold 和剩余可见 T。启用余袋估计后，余袋有 T、袋长不超过 3、Hold T 各贡献一次。袋状态不可靠时回退可见计数 |
| `slot_lines`、`projected_surface` | 每虚拟消一行计一次权重。双消才压缩并继续，零消或单消停止。默认只评价槽位，可选加入填槽前后洞数、粗糙度和峰高的成本差。保留真实棋盘、危险判断和基础评价 |
| `ren`、`break_first`、`short_b2b` | 非 PC 连续消行满 3、5、7、9、11 手取对应最高档。另计首消后断连，以及有上一手证据时从普通动作转难消的短连击顺序 |
| `bridge` | 同一路线中 Mini 消行或 Full 单消后紧接 TSD，且 B2B 与连击仍在 |
| `counter` | 模拟中实际接入垃圾，中央四列高度低于 16，紧接四消或 TSD。看不到来袭时不填补数据 |
| `wide_donation`、`early_fire` | 井内 TSD 后原井仍连通且残格非四的倍数。另一项在无来袭、尚未续连、井深至少两层时评价过早的非 TSD 开火。需开启四宽、连击及对应井位 |

## 验收与限制

- 相同种子 42 与 12.5 二进制对照。Jstris 使用 pc、book、four-wide、cc 四个模板和 0.5/0.4 PPS。S1 使用 pc，S2 使用 pc、response，均为 3/4 PPS、480 帧。七组默认摘要一致，816 手的输入和结算一致，旧记录能用新引擎复验。
- 研究台实际运行 jstris-book、s1-pc、s2-pc。左右席分别选择 fastest 和 attack，保留原战术权限。开启续招和虚拟地形，下一块权重 24、定式深度 3、填槽上限 2、虚拟消行 14、连击 [3,6,9,12,18]、断连 −4、顺序 −6、衔接 20、反击 15、捐献 25、提前开火 −16。三局分别 132、80、80 手，回放都通过。291 手满足总分等式，Jstris 最后一手无存活落点，记录保底硬降且没有策略评分。该组参数用于检查传递与显示，未作推荐。
- 以上三局实际出现分段连击、断连、短连击转 B2B 和虚拟填槽。多解、续招与定式排序另见 [Jstris 代表局面](../../../crates/games/jstris/src/configured/tests.rs) 和 [S1/S2 代表局面](../../../crates/games/tetrio/src/configured.rs)。四宽捐献、反击及旋消衔接用分项条件测试，三局未观察到这些末步奖励。没有据此评估胜率、触发频率或时限收益。
- 当前不提供整轮全消的后台预解、长预览 PcLoop、完整 PCO 成功率、ZXCL 循环投影表、受击后跨手跟图或完整 PC 终点展开。逐项边界见[对照表](coverage.md)。
