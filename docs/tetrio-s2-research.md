# TETR.IO 联赛 S2 规则与定式调查

2026-12-27 · 供 Tetrisbot 0.9.0 离线 1v1 实验使用

**先让裁判能回答“这一步续链还是放掉蓄力”，再调搜索。** 当前 [M9](m9.md) 用连续四块实际送出至少八行统计爆发。联赛的 Surge 是能跨越许多不消行落块的 B2B 储备。两者要独立记账，才看得出一次高输出是靠连击、主动断链还是对手没能抵消。

## 规则范围与版本

截至本次查询，[官方日志原始记录](https://tetr.io/about/patchnotes/notes.json)最新为 Beta 1.7.10（2026-12-19），未见 S3 正式启用公告。[联赛资料页](https://tetrio.wiki.gg/wiki/TETRA_LEAGUE)仍列 S2。本文按 TETRA LEAGUE 1v1 整理。按双方较高段位，资料页将 D–A+、S−–SS、U–X+ 的对局分别列为先赢 3、5、7 小局，模拟单局时无需实现段位系统。

| 时点 | 与对战有关的变化 |
|---|---|
| [S1 → S2 季前赛](https://tetr.io/about/patchnotes/#chlog_BETA_1_1_0) | S1 的 B2B Chaining 按链长抬高当次攻击。季前赛引入 Charging、All-Mini 和前 14 块抵消，曾测试全消 +3、B2B 加两级，另有[短暂的 ×3 阈值](https://tetr.io/about/patchnotes/#chlog_BETA_1_1_1)。 |
| [1.2.0，2024-08-16 正式赛](https://tetr.io/about/patchnotes/#chlog_BETA_1_2_0) | 续 B2B 通常 +1。从 ×4 蓄 4 行，断链三包释放。全消额外 5 行且计一次合格消行。排位 TR 重新标定，增加 X+。 |
| [1.3.0，2024-09-22](https://tetr.io/about/patchnotes/#chlog_BETA_1_3_0) | 四消或 Spin 消到垃圾，固定额外 +1，按次算，倍率不放大。 |
| [1.5.0，2025-01-18](https://tetr.io/about/patchnotes/#chlog_BETA_1_5_0) | All-Mini+ 补上不满足三角判定的不可移动 T 旋。Clutch Clear 恢复，消行后若下一块因出生受阻会立即死亡，允许推高出生位置。 |

[Quick Play](https://tetrio.wiki.gg/wiki/QUICK_PLAY) 的 ×4 起蓄 1、全消 +3、B2B 加两级、随机取整等参数须分开。自定义房可改规则。以下将**官方公告、回放直接观测、第三方模型**分开标注。

## 回放抽查

从 [Triangle.js 固定版本的公开测试集](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/test/data/replays.tar.gz)压缩流前 2 MiB 顺序读取完整的 19 个不同 league 记录，日期 2025-04-28 至 2026-04-12，共 208 小局、416 个单方记录。检查的是回放配置、事件和统计，未重演按键。这是方便取用的测试样本，不能估计全服打法比例。

- 逐局比较双方 `replay.options.seed` 和第 0 帧 `full.data.game.bag`。**208/208 局种子和首袋顺序均相同**，每袋 7 种各一。建议同序独立游标，Hold 和落块节奏可让双方进度不同。未逐袋重建全局序列。
- 416 份 options 均有 `spinbonuses=all-mini+`、`allow180=true`、`b2bcharging=true`、`openerphase=14`、`allclear_garbage=5`、`allclear_b2b=1`、`allclear_b2b_dupes=false`、`garbagespecialbonus=true`。记录中的 `b2bcharge_base=3` 是内部参数，结合 [计算式](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L1470-L1487) 得到 ×4 蓄 4。
- 在 `replay.results.stats` 中，365/416 份的 `topbtb ≥ 4`，178 份达到 8，26 份有全消。最高计数不代表最后一定放出，也不能说明最优释放时机。
- 每个单方按 `ige → interaction → garbage` 的内部 frame 分组，按事件顺序读 amt，排除确认事件。恰有三包的 180 组里，`1+1+2` 出现 43 次，`2+2+1` 26 次，`3+3+2` 17 次。另有 175 组四包，其中 38 组是 `1+1+2+1`。支持三包蓄力外加普通攻击的模型。接收端事件受抵消影响，不能反推出每组的原始攻击。

## 旋消和两种连续计数

- **Spin**。保留最后成功旋转及踢墙信息，在锁定消行前判定。T 优先按三角、正面角及特殊踢墙判 Full 或 Mini。All-Mini+ 下，旋入后上下左右都不能平移一格的其他形状，以及未满足常规三角的 T，可判 Mini。能往上挪的普通贴地旋转不算。非 T 旋消主要价值是续链，没有 Full T 的额外基础火力。见 [Spin 示例](https://tetrio.wiki.gg/wiki/Spins)、[判定分支](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L1259-L1302)、[四向检测](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/utils/tetromino/index.ts)。
- **Combo / REN**。连续有消行的落块依次为 0、1、2……中间不消行就清零。**B2B** 看相邻两次消行是否都合格，四消、Spin 消行、全消均合格，同一手只计一次。无消行保留 B2B，空转不增加。普通非全消的单、双、三消才断链，同时仍能继续 REN。见 [计数逻辑](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L1410-L1445)。
- **Surge**。建议内部用 −1 表示空链。首次合格为 0，第五次到 ×4，存 4。此后 ×N 存 N，不逐次相加。断链时一次性放出并重置。按[第三方模型](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L1470-L1497)，总量 S 的前两包各取最近整数 round(S/3)，第三包取余数，接着才是断链消行本身的包。4 → 1/1/2，5 → 2/2/1，8 → 3/3/2。三包在同一次结算产生，不必再放三块。

## 攻击表和可手算的例子

下表按 [基础表和倍率函数](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/utils/damageCalc/index.ts) 与 [联赛预设](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/classes/room/presets.ts#L104-L157) 推算。普通时间倍率 1，未加垃圾奖励、全消包、Surge，尚未抵消。列头为本手 REN。起链和续链分开看。

| 消行 | 0 | 1 | 2 | 3 | 4 | 6 | 8 | 12 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 普通单消 / 首次 Mini 单消 | 0 | 0 | 1 | 1 | 1 | 2 | 2 | 2 |
| 双消 / 首次 Mini 双消 / 续链 Mini 单消 | 1 | 1 | 1 | 1 | 2 | 2 | 3 | 4 |
| 三消 / 首次 TSS / 首次 Mini 三消 / 续链 Mini 双消 | 2 | 2 | 3 | 3 | 4 | 5 | 6 | 8 |
| 续链 TSS / 续链 Mini 三消 | 3 | 3 | 4 | 5 | 6 | 7 | 9 | 12 |
| 首次四消 / 首次 TSD | 4 | 5 | 6 | 7 | 8 | 10 | 12 | 16 |
| 续链四消 / 续链 TSD | 5 | 6 | 7 | 8 | 10 | 12 | 15 | 20 |
| 首次 TST | 6 | 7 | 9 | 10 | 12 | 15 | 18 | 24 |
| 续链 TST | 7 | 8 | 10 | 12 | 14 | 17 | 21 | 28 |

令 b 为基础攻击加本手续链奖励，c 为本手 REN，m 为时间倍率。下列计算采用[参考实现的结算顺序](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L1438-L1501)。

1. 常规值为 `b × (1 + c/4)`。c ≥ 2 时与 `ln(1 + 1.25c)` 取较大者。乘 m 后向下取整。若这一手四消或旋消清掉至少一行垃圾，再加 1。
2. 全消另有 `floor(5m)`，能起链或续链。例：空链、REN 0 的普通双消全消为 1 + 5 = 6，续链则为 2 + 5 = 7。全消四消也只推进一级。断链释放量为 `floor(Nm)`，不乘 REN。
3. 每包分别参与抵消，最后才得净发送。举例：×8、这一手 REN 2，盘上可选普通双消或续链 TSD。双消是 8 + 1 = **9** 并清空储备。TSD 是 **7** 且储备变成 9。如果 TSD 还挖掉了垃圾，当手变成 8。两条路都不应把还没释放的 9 行算进本手抵消。

一个实用推论：同是 REN 4，普通单消只有 1，续链四消有 10。为了搭 T 空放一块会把后续续链 TSD 降到 5。搜索要比较这段路径的净送出、被抬升风险和残形，不能只按 T 的个数打分。

## 垃圾队列与时间

下表中未直接出现在回放里的常量来自 [Triangle 联赛预设](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/classes/room/presets.ts#L104-L157) 和 [回放缺省值](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/test/engine/replay.ts#L26-L115)。可用作第一版离线参数，不能当作官方服务器逐帧规格。

| 项目 | 离线基线和测试点 |
|---|---|
| 场地与操作 | 10×20 可见，另留 20 行。7-bag，当前块 + 5 Next，Hold，SRS+ 含 180°，锁定 30 帧，ARE 和消行 ARE 为 0。注意 I 踢墙顺序及 [180° 偏移表](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/utils/kicks/data.ts)。 |
| 抵消与抬升 | 队列按先后抵消，未激活的包也能抵消。20 帧约 333 ms 后可上升。Combo Blocking 下任何消行都挡本手上升，包括攻击为零的单消。没消行才吃已到期垃圾，每手上限 8。例：12 行到期，单消无输出仍留 12，接下来两手均不消且无新包，分别升 8 和 4。[队列实现](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/garbage/index.ts#L157-L290) 自注激活帧有近似，须测第 19/20/21 帧。 |
| 同时攻击 | [官方 Zero Passthrough](https://tetr.io/about/patchnotes/#chlog_ALPHA_6_3_4) 处理交错攻击。可先实现同帧双方决策互不可见，各抵消自身旧队列后，残余对冲。空队列双方同帧发 5 和 3，预期只剩 2。网络确认机制未复现。 |
| 洞位 | 单洞。第三方回放模型包内换洞率 0，包间重抽概率 1，允许重抽同列。在均匀独立假设下相邻两包实际换列率为 90%。保留同一包跨抬升的洞位，分开记录被完全抵消的包对随机数的消耗。不能把三段 Surge 合成同一深井，也不能提前将未来洞位暴露给搜索器。 |
| 时间增长 | 样本首帧重力 0.02，7200 帧（120 秒）后每秒增加 0.0035。垃圾倍率初始 1，10800 帧（180 秒）后每秒增加 0.008，按 [逐帧增长模型](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/utils/increase/index.ts) 算，240 秒时 m = 1.48。独立测试舍入前后及 Clutch Clear。 |

**开局抵消。** [正式公告](https://tetr.io/about/patchnotes/#chlog_BETA_1_2_0)按自己落下的前 14 块计，待收量大于自己已发送量时，抵消能力翻倍。例：第 10 块，已发 0、待收 7、打 4，可消掉 7，实发 0。待收只有 2 时实发 2。额外额度只用于防守，不外发。第 15 块同样打 4 对 7，只能抵 4。

**待实测的分歧。** [Triangle 队列](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/garbage/index.ts#L157-L198) 用 ≥，随包更新已发送量。先按公告建模，保留判别用例：第 14 块，已发 4、待收 4、输出 2，严格大于会剩 2，按 ≥ 会剩 0。还要测同手普通攻击与全消分包后是否重判。抽样的接收事件无法单独确认这些细节。

## 开局和中盘定式

建议先做 **TKI 和 Chargespin v3 的成对实验**。前者能很快打出 T 双消、留下低盘，后者用多种旋消连续积攒 Surge。对局中要看对手能抵消多少、自己能否保住链。前 14 块有条件双倍抵消，四消或旋消挖到垃圾行还会额外加 1，所以相同的面板攻击可能产生很不同的净压力。[官方 1.2.0](https://tetr.io/about/patchnotes/#chlog_BETA_1_2_0)、[1.3.0](https://tetr.io/about/patchnotes/#chlog_BETA_1_3_0)

下表给出候选和验证思路。早出某块是筛选条件，最终要按 Hold、预览和可达路径复核。TSS、TSD、TST 分别指 T 旋单、双、三消，PC 指全消。图谱中的搭建率以指定盘面为前提，不能直接当成对战成功率。

| 定式与图谱 | 何时考虑 | 主要分支和风险 |
|---|---|---|
| [TKI 开幕 TSD](https://www.four.lol/openers/tki/) | I 早到，通常第 5–6 块就能打首个 TSD | Flat Top 可转 LST 循环，Fonzie 可找全消。来垃圾后也容易转挖掘。可用图谱示例袋序 `ZIOLTSJ / JTIOLSZ / SILTJOZ` 验证 Flat Top → LST。 |
| [Chargespin v3 作者原稿](https://docs.google.com/document/d/1u_n0ByeyxyWHksQVUVZDl7leBNEV_KIqtX84EAzjE48/edit)、[逐袋图谱](https://harddrop.com/wiki/Chargespin_v3) | 首袋能搭 TSS 底座，Z 早、L 晚可先旋再补 L。作者给出含镜像首袋覆盖约 63.1% | TSS → 第二袋 L 旋单、TSS → 第三袋 S 旋单、TSD。可接 Mechanical Hearts。操作较多，受压时应允许第三袋改走低盘。 |
| [Mechanical Hearts](https://harddrop.com/wiki/Mechanical_Hearts) | 已有合适残形，或首袋能做 T Mini 单消、L/J 旋消 | 中盘循环。T2 底座中 T 先于 S 则取下层 TSD，反之取上层。要跟踪右侧两列高度，不能假设每袋都能照搬。 |
| [SDPC / Stickspin](https://four.lol/openers/sd-pc/)、[首袋限制](https://harddrop.com/wiki/SingleYou) | 标准 SingleYou 首袋若 O 在 S、Z、T 三者之后则跳过 | SDPC 走 TSS → TSD → 可选 TSS → PC。Stickspin 用同一首袋框架但首个 TSS 做法有别，后接 TSD → TST → TSD。两路需提前分支，软降与垃圾上升会影响兑现。 |
| [DT 炮](https://four.lol/methods/dt-cannon/)、[袋序例](https://www.four.lol/openers/practical-openers/) | L、S 或 J、L 早到 | 两袋准备 TSD → TST。适合作为延迟爆发对照组，首攻慢，不能把图谱中的通用攻击数字当净发送。 |
| [PCO](https://four.lol/perfect-clears/opener/) | S、T、Z 早到时可试，优先检查能否留 I | 图谱报告留 I 时全消率 84.64%，无法留 I 时 61.19%。无解或被来袭破坏可转四消。收益按当前赛季重算。 |

**一条可复核的 Surge 测试。** 从空链按 Chargespin v3 主线走，假定五次消行均被判为合格旋消，中间允许无消行落块。显示计数应为 0 → 1 → 2 → 3 → 4。此时已蓄好 4 行。分别测试再放一块不消行、接四消、接普通非全消单消，预期依次为保留、继续蓄力、释放。这里只计算 Surge，抵消和送达另记。[主线图谱](https://harddrop.com/wiki/Chargespin_v3)、[官方规则](https://tetr.io/about/patchnotes/#chlog_BETA_1_2_0)

**建议验收方法。** 首袋 7! = 5,040 种排列逐个检查，分别报告理想全知可达率和实际可见队列下的选路成功率。再用相同种子、相同来袭时刻比较无定式、TKI、Chargespin v3，记录第 14、21 块时的净发送、实际抵消、峰值高度、首次达到 B2B×4 的时刻与实际释放量。固定 PPS 的实验需单列按键、软降和等待成本，避免高操作量路线被高估。

## 和本地 0.9.0 对接的优先级

**先隔离分支缓存。** [M10](m10.md) 已经缓存落点收益和地形分。[现有缓存](../crates/games/jstris/src/search/cache.rs) 使用的 B2B 布尔值和待收总量无法区分 ×3 与 ×8、同形有无垃圾、待收即将到期或刚到达等状态。新规则初期可只复用几何落点，按实际状态重算收益。恢复收益缓存前，用同盘不同蓄力、垃圾来源、抵消条件和规则版本逐项对照开关缓存的结果。

| 顺序 | 现状 | 建议和验收 |
|---|---|---|
| 1 · 独立裁判 | [rules.rs](../crates/games/jstris/src/rules.rs) 的 B2B 是布尔值，固定 REN 表，全消固定 10。[tbp.rs](../crates/games/jstris/src/tbp.rs) 也只接收布尔值。 | 保留原规则与旧回放版本。联赛状态单列连续合格数、REN、已锁块数、累计实发、分包队列、时间和垃圾行标记。回放每手列出基础、倍率、挖掘、全消、蓄力前后、抵消、实发与上升。仅凭外部布尔快照无法还原 ×8。 |
| 2 · 落点与垃圾来源 | [moves.rs](../crates/games/jstris/src/moves.rs) 当前只判 T，只有 90° 旋转。[arena.rs](../crates/games/jstris/src/arena.rs) 有 G 来源记录，但裁判在更新格子之前已打分。[M9](m9.md) 的单洞形状估计会把整齐堆叠误当成垃圾。 | 补 SRS+ 与四向判定。同一占格的旋入和直落若判定不同，都保留。给搜索和裁判同步传递垃圾行来源，做同形盘有 G / 无 G 的对照，检查 +1。 |
| 3 · 对战时序 | [arena.rs](../crates/games/jstris/src/arena.rs) 双方种子不同、同帧互发、180 秒判和。[rules.rs](../crates/games/jstris/src/rules.rs) 延迟 500 ms，到期无 8 行上限。 | 同序发袋、独立游标和 Hold，保留 2 PPS 作对照。切到帧时钟，单测 14/15 块、同帧对冲和跨包吃行。延长实验时限以覆盖倍率增长。 |
| 4 · 搜索与基准 | [search.rs](../crates/games/jstris/src/search.rs) 以现有攻击、待收与地形评分，旧版胜率只描述原环境。 | 同盘分别保留续链、释放、保命挖掘候选。储备在高堆或难以兑现时折价。记录有蓄力却死亡比例、放出后被抵消比例、每块实发、胜率和耗时。先做消融，再决定是否加定式库。 |

可交叉参考 [61び 的 S2 改造说明](https://note.com/61bi_234469/n/nebf5349564da) 及[从候选重排改为搜索内评估的记录](https://note.com/61bi_234469/n/n1b248d5161d3)。作者也以 Triangle 为基础，两者对规则的一致性不能算两份独立验证。已有 Cold Clear 可作旧基线，需另测支持 S2 的对手才能评估新环境强度。

**使用范围。** [官方社区规则第 2 条](https://tetr.io/about/rules/)限制使用 Bot、求解辅助等取得优势，[支持页](https://tetr.io/about/support/)目前暂停接受新开发者 Bot 账号申请。建议在本地完成自博弈与公开回放核验。本文未接入游戏或测试站内对战。
