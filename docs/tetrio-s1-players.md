# 从 TETR.IO 第一赛季的实战找可测试的决策

## 先分清榜单和战绩

**Diao 在 TETRA LEAGUE 第一赛季最终排名第一。** [同期赛事记录](https://tetrisinterest.com/2023-tetrio-world-championship-a-fast-paced-tournament/)把 ICLY 与 Diao 并列标注。[官方历史榜](https://ch.tetr.io/api/users/history/league/1?limit=50)和 [ICLY 的赛季记录](https://ch.tetr.io/api/users/icly/summaries/league)给出的 S1 最终名次都是 1，TR 为 24,999.695。Blaarg、CZ、VinceHD、Kazu 分别是第 2、3、10、14。[2023 世界赛冠军](https://twc23.osk.sh/)是 ICLY 的另一项成绩。

[官方 API](https://tetr.io/about/api/)定义历史榜里的 APM、PPS 为赛季末最后十场的均值。两项相除再除以 60 只能估计效率。ICLY 的 204.26 APM 和 3.522 PPS 对应约 0.967，无法从中推断整个赛季的逐块 APP。

另有一份 [2024-06-03 22:34 UTC 的前 50 名快照](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/recuperation_des_donnes/petite_league)，当时第一名是 CZ。把两份榜按账号 ID 关联 [TIPE-24 的 X 段回放](https://github.com/el-creeper/TIPE-24/tree/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x)，可得下表。两组有重叠，不能相加。录像分布在不同月份，受存档时间、对局长度、对手和打法选择影响。只有 CZ 在六月这 50 人的回放样本中超过 1 APP，且他的 10 场里有 9 场对手是 H4Y4。

| 用哪份榜选人 | 有回放的人数 | 独立场次 | 有落块的选手小局 | 落块 | 原始攻击 | APP | 送出/块 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 赛季最终 | 39/50 | 348 | 5,425 | 712,785 | 586,618 | 0.823 | 0.638 |
| 六月快照 | 50/50 | 434 | 6,952 | 912,983 | 740,525 | 0.811 | 0.629 |

读取 .ttrm 的首帧规则和末帧统计，核对每位玩家的总块数与各类消行的行数。逐场按回放 ID 去重，两位都在榜上时各统计自己一侧。按回放内用户名关联当局选手，再用账号 ID 关联两份榜，避免座位变化或改名混淆。最终榜剔除 4 个无落块侧，六月榜剔除 3 个。双方各自的 attack 和 sent 分别求和，再除以总锁块数。末帧的垃圾倍率可能已随加时改变，只检查开局倍率。两组分别有 41、63 个加时侧。未通过输入逐帧重演整个原版引擎。

## 从选手的具体局面提取测试

- **ICLY 先爆发再重建。** [TC15 对 CZ，6 比 10 时的比赛原帧](https://github.com/quickandsmart/tetrio-Spike-Detection/blob/main/TC15%20Spikes/1693283064.1219203_40_spike_left.png)显示 19.367 秒、88 块、89 攻、TSD、B2B ×7、2 Combo。逐列自左向右、最低位为底格，场地为 `[3,3,0,0,0,15,31,31,15,15]`。当前 O，Hold J，预览 LISOT，忽略 O 的落点影子。无新垃圾时，O、L、I、S、O、T 能在第六手接 TSD 并保 B2B，也有先用 J 续连的路线。见[本地试题](../crates/games/jstris/src/search/spin/tests.rs)和图鉴的 ICLY 条目。后续补块为模拟值，原帧无法证明比赛中的实际走法。
- **长爆发与净送出分开看。** [对 Firestorm 的另一帧](https://github.com/quickandsmart/tetrio-Spike-Detection/blob/main/TC15%20Spikes/1693276658.994522_42_spike_right.png)里 ICLY 197 块、184 攻，画面累积为 42。[转播 OCR 研究](https://github.com/quickandsmart/tetrio-Spike-Detection#findings)在追踪的 123 局中计到 81 次 20+、9 次 30+，仅覆盖部分赛事，可能漏检。相邻攻击间隔至多一秒即可累计，不要求中间每块都消行。[本地统计](../scripts/pressure.py)按模拟毫秒分别累计原攻和净送出，每段只计一次跨过阈值，还保留固定四手窗口。不同 PPS 不能直接比较这两种窗口。
- **CZ 能减少无效消行。** [对 H4Y4 的 6 月 3 日一场](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CZSMALL0402%20vs%20H4Y4%202024-06-03%2011-24%20league%20.ttrm)七局共 856 块、926 攻。第六局 134 块，5 次 TSS、12 次 TSD、8 次四消，无普通消行和 PC，163 攻、112 送出。值得测的是开井之后能否让下一次消行仍是高价值消行。只加大断链处罚可能拖慢挖掘。
- **Blaarg 与 VinceHD 的胜负不能从 APP 排序得出。** [对 CABOOZLED_PIE](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/BLAARG%20vs%20CABOOZLED_PIE%202024-06-04%2003-59%20league%20.ttrm)，Blaarg 有 21 次 TSS、98 次 TSD、2 次 TST、107 次四消、3 次 PC，1415 攻/1601 块，4 比 7。[VinceHD 对 Blaarg](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/VINCEHD%20vs%20BLAARG%202024-06-02%2005-52%20league%20.ttrm)，双方为 1466/1580 和 1582/1691，VinceHD 以 7 比 4 获胜。[另一场的第三局](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/VINCEHD%20vs%20BLAARG%202024-06-02%2006-15%20league%20.ttrm)，VinceHD 368 块挖了 94 行垃圾，23 次四消，18 次 TSD，最高 Combo 为 11。测试应另外覆盖换洞、连续挖掘和高连时兑现四消。
- **Kazu 的技术资料。** [FOUR 的 LST 实例](https://four.lol/stacking/lst/)介绍用 J/L 和 S/Z 交替做屋檐，必要时叠 Fractal。[图 9-23](https://howtotetris.com/vital-t-spin-principles/)示范了作者归于 Kazu 等高手的一项技巧，先 TSS 修局部奇偶再捐赠 TSD。该图没有标出对局或选手名。本地图鉴的单消修形题采用图中初盘和模拟供块。[对抗观察](https://galactoidtetris.wordpress.com/2024/03/16/how-to-win-a-tetris-match/)记录他有时主要以自身色块供火，主动抵消来袭。这项归纳与下面可直接核对的四手分开。
- **蓄垃圾取决于出口。** [sakurw 的 2024 年实战自述](https://note.com/sakurw/n/nb0c2510314d6)在 9 分 14 秒附近提前为 TSD 留 I 井，约 9 分 20 秒结合剩余 8 行与两根 I 决定接垃圾，再以四消开井。对手有快攻、入口被盖、I 太晚时应重算。可见的剩余垃圾可以判断洞位，尚未上涨的垃圾不能预知洞位。

### 同一供块下的迷走炮和 S 插入

[Syakegohan 对 Kazu 首局，视频约 8 到 12 秒](https://www.bilibili.com/video/BV1XZ421K7KA/?t=8)。按方块出现顺序复原，双方前两袋都是 `LJZTIOS OZTJLIS`。下面按落定块数记录，x 从左起、y 从下起，均从 0 编号。能确认的是棋盘的变化。选手是否计划了完整定式、按了哪些键、何时决定转型无法从截图得知。

- 左侧约 8.35 秒第七块后为 `[15,7,7,3,7,2,1,15,15,7]`，和[迷走炮](jstris-patterns.md)首袋占用吻合。约 10.39 秒第 16 块后为 `[255,255,255,63,15,10,97,255,255,511]`，当前 S、暂存 T、预览 ZOTZS。第 17 块 TST 后攻击 6，第 20 块 TSD 后累计 11。用本地规则可以直接踢入 TST，也可以先放 S、Z 单消再接 TST 和 TSD，在四手内打 12 行。
- 右侧约 8.96 秒第一颗 S 横置在高处。约 10.46 秒第 12 块后为 `[127,115,97,1,10,15,63,63,31,511]`。约 10.95 秒第 13 块的第二颗 S 填进下方的 (1,2)、(1,3)、(2,1)、(2,2)。[双向落点测试](../crates/games/jstris/src/search/spin/tests.rs)要求软降插入的实际按键与后续层枚举一致，也检查镜像 Z。去掉后续来袭，当前 L、暂存 T、预览 JISZO，比较接下来的六手。

### Kazu 在高位先消一行

[对 Syakegohan 首局，视频约 14 秒](https://www.bilibili.com/video/BV1XZ421K7KA/?t=14)。以下读的是右侧棋盘、暂存框、预览、落块数和攻击计数。时间为播放器进度，帧间的按键未知。未取得原始 .ttrm，不计入上表。

| 视频进度 | 已锁块数 | 画面 |
| --- | ---: | --- |
| 13.70 秒 | 18 | O 正在下落，暂存 Z，下一块 T |
| 14.12 秒 | 19 | O 在左，已交换成 Z，暂存 T，预览 ZSIOL。下方井和垃圾连通，攻击 2 |
| 15.03 秒 | 20 | Z 横放在第五列井口，换出 T |
| 15.55 秒 | 21 | T 单消，攻击 4 |
| 16.18 秒 | 22 | 第二个 Z 竖放补齐单消，1 Combo，井口重开 |
| 16.57 秒 | 24 | 四消、2 Combo 的提示还在，累计攻击 10，O 已在右上 |

据相邻帧回推第 19 块落定、尚未交换时的状态。底部从上到下分别为 6、3、5 行，空洞在第 5、7、9 列。上方六行用列掩码表示为 `[31,31,7,7,0,3,3,23,63,63]`，暂存 Z，当前 T，预览 ZSIOL。练习题补齐后续队列，不还原输入时间。实际 TETR.IO 攻击增加 8，本地 Jstris 同一路径增加 7。

[原盘和镜像](../crates/games/jstris/src/search/spin/tests.rs)用可达输入和逐格裁判分别验证。Spin 和 Power 两种策略、束宽 96 下，无干扰时都能将第二个 Z 提前，T 双接四消打 9 行。但若设定一个 6 行包将在第二手到期，等待会让垃圾升起。这时两者都先 T 单再普通单消，最后四消，合计抵消 6、送出 1。该垃圾时钟是对照条件。图鉴分别列为高位捐赠和延迟来袭。

## 有多少颗 T 用在旋消上

[统计脚本](../scripts/s1_league.py)按每局实际落块和结算时的公开信息估算分母。每个完整七袋恰好有一颗 T。把已落的块数加上是否有 Hold，除以七得到整袋数和已用余数。如果余数非零，当前袋尚未用到的部分最多六块，都在最新取出的块和五个可见预览内。如果其中没有 T，就给已用部分加一颗 T，最后扣掉尚在暂存的 T。第一次空 Hold 会取新块，再次交换会把最新取出的块放进 Hold，需要先还原交换。没有使用种子或预览以后的块。

只纳入从零块、空 Hold 开始的标准局。堵出生点的 `topout` 可能还显示上一个活动块，全部排除。缺少结算字段、同袋出现重复、消行次数与分母矛盾时也不估。缺数据的小局仍计入上面的 APP。这是七袋和结算快照推算值，未逐帧重放键盘事件。脚本测试包含首次 Hold、后续交换和跨袋边界。

| S1 最终榜样本 | 可估小局 / 总局 | 估算已落 T | TSD + TST | 占比 | 加上 TSS 后占比 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 有回放者合计 | 5154 / 5425 | 96490 | 43012 | 44.58% | 54.57% |
| Blaarg | 225 / 239 | 4558 | 2324 | 50.99% | 60.07% |
| CZ | 78 / 80 | 1569 | 947 | 60.36% | 70.04% |
| VinceHD | 108 / 114 | 1796 | 659 | 36.69% | 48.44% |
| Syakegohan | 221 / 235 | 3164 | 1593 | 50.35% | 58.28% |
| Firestorm | 107 / 108 | 1719 | 845 | 49.16% | 58.93% |

两列占比都不含 Mini。六月快照的 6,590 个可估小局合计约 123,511 颗 T，其中 53,798 颗用于 TSD 或 TST，约 43.56%。两个榜单取样重叠。同一人的对手和实际对局时长可能很集中，不据此推断所有情形下的最优值。本地可以从动作精确计数，另行统计 Mini、双 T 冲突和不消行后四手内完成的 PC。

## 从对方收到的包还原爆发

只读接收方的 `ige → interaction → garbage`，按消息的发送帧归到发送者，去掉 `interaction_confirm`。要求包编号唯一，且行数合计与发送方当局 sent 严格相等。赛季最终榜样本中 371 侧不满足，仍参与 APP 汇总，不参加爆发统计。可能遗漏的最后一包不补猜。使用每秒 60 帧，能用回放帧数与导出 PPS 复算。例如上文 CZ 第六局是 134 块、3100 帧、2.593548 PPS。

| 选手 | 核对通过的局 | 块数 | 20+ 段 | 30+ 段 | 20+ / 千块 | 累计段峰值 | 任意一秒峰值 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 最终榜有回放者合计 | 5054 | 662262 | 1482 | 102 | 2.24 | 48 | 34 |
| Blaarg | 219 | 29624 | 113 | 8 | 3.81 | 40 | 28 |
| CZ | 68 | 9658 | 40 | 4 | 4.14 | 36 | 28 |
| VinceHD | 113 | 13010 | 68 | 13 | 5.23 | 39 | 32 |
| Syakegohan | 214 | 21998 | 86 | 8 | 3.91 | 40 | 24 |
| Firestorm | 106 | 11971 | 28 | 0 | 2.34 | 26 | 24 |

“段”按每两包的时间差均不超过 60 帧划分，整段可超过一秒。任意一秒峰值只加首尾相差至多 60 帧的包。这两项使用 sent 口径。CZ 在第六局末尾的第 2912、2944、2960 帧分别送出 7、7、12，48 帧内共 26。VinceHD 的样本 APP 低于 CZ，却有更多每千块 20+。这也是本地同时保留火力、爆发、净送出与实战胜负四组指标的原因。两边的每秒落块、规则、回放覆盖和对手分布都有差异。

## 何时打出第一包

在净送出核对通过的样本里，仅保留打满 20 块、硬降按下次数恰好等于锁块数、硬降帧严格递增、每一包的发送帧都有对应硬降的选手小局。用帧号推算送出时的落块序号。有些攻击被抵消，第一包净送出可能晚于第一次攻击。自动锁定和空按恰好相抵时也可能误配，这组结果用于选择实验窗口。

| S1 最终榜样本 | 可对齐小局 | 第 7 块内送出 | 第 10 块内 | 第 14 块内 | 第 20 块内 | 前 20 块平均净送出 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 合计 | 4266 | 42.1% | 58.2% | 74.5% | 93.4% | 8.83 |
| Blaarg | 205 | 23.9% | 42.4% | 61.0% | 88.3% | 8.29 |
| CZ | 39 | 48.7% | 82.1% | 87.2% | 94.9% | 9.87 |
| Syakegohan | 200 | 16.0% | 30.5% | 58.0% | 92.0% | 9.76 |
| VinceHD | 96 | 36.5% | 63.5% | 79.2% | 93.8% | 10.51 |
| Firestorm | 88 | 50.0% | 71.6% | 85.2% | 95.5% | 8.88 |

4,266 局里有 162 局在第六块或之前送出，1,795 局在第七块或之前送出。Syakegohan 在第 7 块的累计比例比 Firestorm 低 34 个百分点，前 20 块的送出均值却高 0.88 行。仅凭第一包时机无法认定用了哪一种定式。可在本地把第 6、7 块的双消、第 10 块 PC、第 14 块 TST 和第 20 块 PC 分开对照，也要统计中途改路的代价。

## 用匿名逐块样本检查什么值得学

[2024 年 1 月的公开落块数据](https://www.kaggle.com/datasets/n3koasakura/tetr-io-top-players-replays)按选手一侧编码，作者给出的比赛数量与 CSV 的 game_id 数不同。7,716,524 行中有 76,692 个连续 ID 段。剔除开局不空的 1 段，以及落块前后面积差无法用消行和 0 至 8 行单洞垃圾解释的 35 段，合计剔除 5,444 块。作者未给出可把 ID 段可靠归到某人的映射。

| 样本 | 有效侧 | 落块 | T 数 | TSD 或 TST / T | 全尺寸旋消 / T | I 四消率 | 重复难消/百块 | TSD 接四消 | 四消接 TSD |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 全部 | 76,656 | 7,711,080 | 1,097,544 | 38.86% | 47.47% | 34.80% | 7.27 | 15.31% | 11.48% |
| Glicko ≥ 3500 | 8,077 | 909,399 | 129,449 | 44.04% | 53.65% | 36.95% | 9.01 | 17.63% | 13.70% |
| Glicko ≥ 4000 | 1,276 | 152,014 | 21,625 | 50.67% | 59.79% | 38.65% | 10.71 | 18.56% | 15.52% |

- 分母按实际落下的 T 或 I 统计。全尺寸含 TSS，不含 Mini。重复难消按本地 B2B 标记计算。两种衔接都要求下一次消行发生在之后四块内，中间可不消行，分母为全部起手事件，尾局截断计作未接上。
- Glicko ≥ 4000 组在到期垃圾至少四行、堆高最多八行时，有 2059/2900 次没有消行。堆高至少十四行时为 986/2822。仅凭是否消行无法区分主动接垃圾和被迫接垃圾。
- 全体第 10、15、20、35 手全消分别为 6799、933、5448、1592 次。用落块前占用数加四等于十倍消行数判定。第 35 手全消也可能来自其他路线，不能直接算成 DPC 成功。
- 195,991 次不消行仍有正 attack，16,604 次 PC 中 16,603 次记录的 attack 小于 10，garbage_cleared 总数为零。不用这三列推断选手火力和挖掘表现。脚本的 local_table_app 仅替换攻击表，沿用原消行与旋消标签，未模拟由此引发的后续变化。这张统计表无需引擎，也不读取扩展预览。

### 棋盘能验证哪些地形

[逐格还原](../scripts/s1_terrain.py)以 T 的中心和朝向重建四格占用、消行，再与下一手之前的棋盘逐格比对，保留颜色。408,531 次 full TSD 中有 1,792 次在记录末尾，其余 406,739 次均符合。223,898 次（55.05%）为尖端向下且尖端正下方还有空格。此处的悬空只描述该格，不保证整条井能用。

- 26,042 次 TSD 打开了连续四行同洞的入口。其中 4,173 次能回溯到前五手内已有这口井，之后被暂时遮盖，再由 TSD 打开。中途有消行或进垃圾的样本不计入这一子集。3,202 次井壁含垃圾格。
- 第一块盖井的是 S 或 Z 共 2,957 次，J 或 L 共 639 次，O 共 542 次，T 或 I 共 35 次。之后四手内的下一次消行是 I 四消的有 2,861 次，其中紧跟着四消 1,759 次。这组数据用来确定测试的优先级，不能由此推断应当逢井必盖。
- Glicko ≥ 4000 组的 10,635 次 TSD 中能核对 10,579 次，悬空 6,045 次，开井 861 次，近期盖井 198 次，后四手内下一消为 I 四消 134 次。

开局取能看到第八手、前七块未消行且第八手落下前没有垃圾格的 33,697 个局面。合并镜像，忽略颜色和暂存，只认首袋形状。计数分母包含提前结束的样本。下表只比较三种已识别的形状，不能据此区分同形异名的定式。第 20 块全消一栏也包含二次全消。

| 七块占用 | 样本 | 第 10 块 PC | 至第 14 块 TST | 至第 17 块 TST | 至第 20 块 TST | 第 20 块 PC | TST 后 TSD 再于第 20 块 PC |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 经典 PC 起手形之一 | 11,948 | 5,597 | 1 | 1 | 3 | 1,657 | 0 |
| [山岳积 2 号](https://shiwehi.com/tetris/template/mountainous2.php) | 3,409 | 0 | 1,624 | 2,895 | 3,125 | 778 | 629 |
| 迷走炮 | 298 | 0 | 154 | 249 | 268 | 56 | 42 |

### 六手练习的边界

从盖井那一手开始，筛出堆高不超过 14、已有暂存、接下来六手的块序和暂存能逐手核对、且无新垃圾插入的 3,190 题。用前一行的暂存和预览首块恢复交换前状态。每行只读 next 最前面五块，第一手后每次只增加新揭示的一块。上一手的后四个预览与下一手的前四个不符时丢弃。搜索只看当前块、暂存和五个预览，袋相位未知。由历史消行按本地表重建 B2B 和 REN。不提供选手动作、后续结果、身份或来袭，不把匿名样本写入正式引擎。

按原始遍历顺序取前 1,000 题用于改进，余下 2,190 题保留评估。由于取样条件包含选手成功捐赠，数据只能回答已有机会时能否找到路线。评估持续火力、抗压和胜率仍要用独立的随机供给和配对对战。

## 为什么规则差异会改变决策

本批对局开局配置为 v18、7-bag、五预览、SRS+、允许 180°、T-spins、B2B chaining、Multiplier、零穿透、连击阻挡、垃圾上限八。相同的四消在不同 B2B 层数和连击位置会有不同收益。[官方版本记录](https://tetr.io/about/patchnotes/notes.json)中的 ALPHA 2.3.2、2.4.0、6.3.1、6.3.4 分别涉及 B2B、连击或穿透调整，BETA 1.1.0 开始切换新机制。参照 [TetrisWiki](https://tetris.wiki/TETR.IO#Back-to-Back_Chaining) 和[社区计算器](https://github.com/skysomorphic/tetrio-attack-calculator/blob/main/script.js#L20-L45)理解旧版连击末端的攻击放大。社区计算器只作机制线索。

[本地 Jstris 结算](../crates/games/jstris/src/rules.rs)的重复难消固定加一，REN 查表，PC 总攻固定十。不能照搬 S1 的高层 B2B 定价、全消附加值或 180° 可达性。特别是 S1 单纯续 B2B、Jstris 持续 REN 与高压抵消可能给出三个不同选择。这里的对战实验全部由本地规则结算。S2 见[单独的调查](tetrio-s2-research.md)。

## 复查数据

下载上文历史榜 JSON、六月快照、指定提交下的 X 段 .ttrm 以及单独的 CSV 或含 data.csv 的 ZIP。脚本仅读本地文件。可在整个 x 目录运行，按回放 ID 过滤重复。此次按文件名的选手与比赛时间预选两榜相关记录，再在内容中验证 ID。原始回放与数据包不随仓库分发。

```sh
python3 -B scripts/s1_league.py official.json path/to/x
python3 -B scripts/s1_league.py petite_league path/to/x
python3 -B scripts/s1_profile.py replays.zip
python3 -B scripts/s1_terrain.py replays.zip --drills target/donations.jsonl
tail -n +1001 target/donations.jsonl > target/donations-eval.jsonl
DONATION_DRILLS="$PWD/target/donations-eval.jsonl" cargo test --release --offline --locked -p tetrisbot-jstris --lib donation_drills -- --ignored --nocapture
```

下表的选手名链接到该人的一份原始比赛。横线表示没有对应数据。六月列为六月快照的名次。估算指官方末十场的 APM ÷ (60 × PPS)，APP 与送出按录像逐侧汇总。TSD、TST、四消、普消均为每百块次数，普消限非旋转的一至三消。B2B 与 Combo 为各局 topbtb、topcombo 的中位数。录像中的成绩只针对该存档的样本。

## S1 最终前 50 名

| 名次 | 选手 | 六月 | APM | PPS | 估算 | 场 | 局 | 块 | APP | 送出/块 | TSD | TST | 四消 | 普消 | B2B | Combo |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | `icly` | — | 204.3 | 3.52 | 0.967 | — | — | — | — | — | — | — | — | — | — | — |
| 2 | [`blaarg`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/BLAARG%20vs%20CABOOZLED_PIE%202024-06-04%2003-59%20league%20.ttrm) | 2 | 212.4 | 4.01 | 0.883 | 22 | 239 | 33694 | 0.898 | 0.700 | 6.98 | 0.28 | 5.81 | 11.10 | 8 | 4 |
| 3 | [`czsmall0402`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CZSMALL0402%20vs%20H4Y4%202024-04-02%2010-12%20league%20.ttrm) | 1 | 194.3 | 3.32 | 0.976 | 10 | 80 | 11197 | 1.086 | 0.831 | 8.48 | 0.18 | 6.48 | 6.97 | 14.0 | 3.0 |
| 4 | `rideris` | — | 199.3 | 3.83 | 0.867 | — | — | — | — | — | — | — | — | — | — | — |
| 5 | [`caboozled_pie`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/BLAARG%20vs%20CABOOZLED_PIE%202024-06-04%2003-59%20league%20.ttrm) | 3 | 217.6 | 4.20 | 0.864 | 13 | 143 | 17870 | 0.858 | 0.664 | 7.26 | 0.20 | 5.00 | 11.92 | 7 | 4 |
| 6 | [`promooooooo`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CABOOZLED_PIE%20vs%20PROMOOOOOOO%202024-06-01%2000-32%20league%20.ttrm) | 6 | 209.1 | 4.39 | 0.794 | 12 | 127 | 17108 | 0.841 | 0.646 | 7.09 | 0.04 | 5.76 | 10.05 | 8 | 3 |
| 7 | `westl` | — | 208.9 | 4.67 | 0.745 | — | — | — | — | — | — | — | — | — | — | — |
| 8 | `ix1iv` | — | 201.9 | 3.46 | 0.973 | — | — | — | — | — | — | — | — | — | — | — |
| 9 | [`syakegohan`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CABOOZLED_PIE%20vs%20SYAKEGOHAN%202024-06-01%2000-55%20league%20.ttrm) | 8 | 196.3 | 4.05 | 0.807 | 24 | 235 | 24320 | 0.856 | 0.695 | 6.41 | 0.65 | 5.35 | 8.32 | 7 | 3 |
| 10 | [`vincehd`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CABOOZLED_PIE%20vs%20VINCEHD%202024-06-02%2007-12%20league%20.ttrm) | 4 | 189.8 | 3.75 | 0.844 | 11 | 114 | 13038 | 0.888 | 0.647 | 4.81 | 0.43 | 6.59 | 14.27 | 6.0 | 5.0 |
| 11 | [`firestorm`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/FIRESTORM%20vs%20FLYINGDIARRHEA%202024-05-28%2021-34%20league%20.ttrm) | 9 | 186.3 | 3.54 | 0.877 | 10 | 108 | 12143 | 0.886 | 0.684 | 6.66 | 0.35 | 5.72 | 11.80 | 7.0 | 4.0 |
| 12 | [`flyingdiarrhea`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ADRIPRO1000%20vs%20FLYINGDIARRHEA%202024-06-03%2022-43%20league%20.ttrm) | 5 | 195.0 | 3.79 | 0.859 | 19 | 210 | 30020 | 0.850 | 0.645 | 5.69 | 0.41 | 5.94 | 14.12 | 7.0 | 5.0 |
| 13 | [`kezdabez`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/5HAN%20vs%20KEZDABEZ%202024-06-04%2007-47%20league%20.ttrm) | — | 186.0 | 3.69 | 0.839 | 2 | 22 | 2807 | 0.831 | 0.602 | 5.56 | 0.39 | 5.56 | 15.82 | 7.0 | 4.0 |
| 14 | `kazu` | — | 192.6 | 3.57 | 0.899 | — | — | — | — | — | — | — | — | — | — | — |
| 15 | [`fortissim2`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/FORTISSIM2%20vs%20PROMOOOOOOO%202024-06-03%2001-14%20league%20.ttrm) | 10 | 183.9 | 3.61 | 0.850 | 10 | 104 | 12264 | 0.860 | 0.653 | 5.88 | 0.30 | 5.99 | 12.93 | 6.5 | 4.0 |
| 16 | [`togaiats`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/TOGAIATS%20vs%20CABOOZLED_PIE%202024-05-31%2023-31%20league%20.ttrm) | 7 | 185.5 | 3.83 | 0.807 | 11 | 108 | 14035 | 0.766 | 0.593 | 6.58 | 0.03 | 5.17 | 13.12 | 6.0 | 4.0 |
| 17 | [`5han`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/5HAN%20vs%20ALSOKNOWNAS%202024-06-04%2008-02%20league%20.ttrm) | 17 | 169.2 | 3.48 | 0.811 | 14 | 152 | 17039 | 0.786 | 0.648 | 5.68 | 0.49 | 5.33 | 11.20 | 6.0 | 4.0 |
| 18 | [`tatoes`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/VINCEHD%20vs%20TATOES%202024-06-02%2006-22%20league%20.ttrm) | 19 | 176.4 | 3.71 | 0.794 | 20 | 219 | 35509 | 0.795 | 0.606 | 5.76 | 0.13 | 5.71 | 15.21 | 7 | 5 |
| 19 | [`osw`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/OSW%20vs%20FLYINGDIARRHEA%202024-05-21%2022-30%20league%20.ttrm) | 13 | 178.3 | 3.84 | 0.773 | 11 | 128 | 16372 | 0.777 | 0.614 | 5.95 | 0.43 | 5.41 | 10.41 | 7.0 | 4.0 |
| 20 | `ql4707` | — | 192.5 | 3.69 | 0.869 | — | — | — | — | — | — | — | — | — | — | — |
| 21 | `coffilter` | — | 200.3 | 4.04 | 0.826 | — | — | — | — | — | — | — | — | — | — | — |
| 22 | [`qmk`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/BLAARG%20vs%20QMK%202024-06-04%2003-38%20league%20.ttrm) | 15 | 149.9 | 3.12 | 0.801 | 26 | 274 | 35617 | 0.856 | 0.626 | 6.35 | 0.18 | 5.88 | 15.05 | 6.0 | 5.0 |
| 23 | [`circu1ation`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CIRCU1ATION%20vs%20VINCEHD%202024-05-24%2005-13%20league%20.ttrm) | 22 | 173.2 | 3.64 | 0.794 | 11 | 119 | 18792 | 0.849 | 0.663 | 6.48 | 0.23 | 5.66 | 11.60 | 9 | 4 |
| 24 | [`run_`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/DOREMY%20vs%20RUN_%202024-06-04%2002-30%20league%20.ttrm) | 18 | 163.0 | 3.44 | 0.789 | 15 | 152 | 19556 | 0.774 | 0.600 | 5.16 | 0.23 | 5.28 | 15.96 | 6.0 | 5.0 |
| 25 | `bhj123` | — | 171.8 | 4.08 | 0.703 | — | — | — | — | — | — | — | — | — | — | — |
| 26 | [`orangejuice`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/H4Y4%20vs%20ORANGEJUICE%202024-05-26%2001-41%20league%20.ttrm) | 12 | 163.9 | 3.37 | 0.810 | 10 | 109 | 15215 | 0.826 | 0.631 | 6.57 | 0.07 | 5.18 | 14.39 | 6 | 4 |
| 27 | [`ducklife4player`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/DUCKLIFE4PLAYER%20vs%20ANBERDOODLE%202024-05-27%2020-14%20league%20.ttrm) | 11 | 161.6 | 3.78 | 0.713 | 13 | 150 | 22926 | 0.720 | 0.558 | 5.00 | 0.41 | 5.72 | 16.75 | 5.0 | 5.0 |
| 28 | [`oldtall`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/5HAN%20vs%20OLDTALL%202024-06-04%2011-00%20league%20.ttrm) | — | 175.3 | 3.52 | 0.829 | 7 | 74 | 10091 | 0.824 | 0.649 | 6.10 | 0.07 | 5.88 | 12.30 | 7.0 | 5.0 |
| 29 | [`turtle`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/TURTLE%20vs%20FLYINGDIARRHEA%202024-06-02%2000-26%20league%20.ttrm) | 45 | 173.5 | 3.64 | 0.794 | 13 | 139 | 15973 | 0.828 | 0.659 | 6.25 | 0.13 | 5.50 | 13.65 | 7 | 4 |
| 30 | [`h4y4`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CZSMALL0402%20vs%20H4Y4%202024-04-02%2010-12%20league%20.ttrm) | 14 | 154.8 | 3.08 | 0.837 | 14 | 121 | 16996 | 0.831 | 0.645 | 6.21 | 0.06 | 5.98 | 13.41 | 7 | 4 |
| 31 | `7643` | — | 161.3 | 4.06 | 0.662 | — | — | — | — | — | — | — | — | — | — | — |
| 32 | [`doremy`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/APPLEMX%20vs%20DOREMY%202024-06-03%2017-50%20league%20.ttrm) | 24 | 162.4 | 3.32 | 0.816 | 16 | 184 | 22234 | 0.845 | 0.629 | 5.52 | 0.69 | 5.99 | 11.99 | 6.0 | 4.0 |
| 33 | [`coldless`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/COLDLESS%20vs%20BLINK%202024-06-03%2022-56%20league%20.ttrm) | 36 | 155.1 | 3.45 | 0.750 | 10 | 111 | 14080 | 0.764 | 0.594 | 5.48 | 0.40 | 5.29 | 14.07 | 6 | 4 |
| 34 | [`adripro1000`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ADRIPRO1000%20vs%20FLYINGDIARRHEA%202024-06-03%2022-43%20league%20.ttrm) | 16 | 153.9 | 3.77 | 0.681 | 21 | 222 | 28165 | 0.762 | 0.612 | 6.25 | 0.35 | 4.85 | 12.80 | 7.0 | 3.0 |
| 35 | [`master101`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ALKALINEXTR%20vs%20MASTER101%202024-06-02%2020-24%20league%20.ttrm) | 35 | 163.7 | 3.69 | 0.739 | 5 | 49 | 5050 | 0.751 | 0.559 | 6.28 | 0.02 | 4.85 | 14.55 | 6 | 4 |
| 36 | [`rtxile`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/PONPOKO%20vs%20RTXILE%202024-06-01%2002-56%20league%20.ttrm) | — | 221.0 | 4.25 | 0.867 | 1 | 9 | 1460 | 0.679 | 0.558 | 4.73 | 0.07 | 4.79 | 18.49 | 6 | 4 |
| 37 | [`quantumhornet4`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/FLYINGDIARRHEA%20vs%20QUANTUMHORNET4%202024-06-04%2003-37%20league%20.ttrm) | 21 | 163.0 | 3.39 | 0.802 | 15 | 156 | 23197 | 0.845 | 0.631 | 6.16 | 0.13 | 5.33 | 15.20 | 7.5 | 4.0 |
| 38 | [`nairry`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CZSMALL0402%20vs%20NAIRRY%202024-05-06%2015-25%20league%20.ttrm) | 25 | 161.1 | 3.17 | 0.848 | 16 | 169 | 22932 | 0.910 | 0.716 | 6.70 | 0.16 | 6.24 | 8.76 | 9 | 3 |
| 39 | [`iiilll`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ASTRAIA_%20vs%20ANBERDOODLE%202024-05-26%2018-12%20league%20.ttrm) | 40 | 160.3 | 3.69 | 0.724 | 8 | 87 | 11268 | 0.816 | 0.677 | 6.19 | 0.08 | 4.79 | 13.59 | 7 | 4 |
| 40 | `summer` | — | 163.6 | 3.35 | 0.814 | — | — | — | — | — | — | — | — | — | — | — |
| 41 | [`ergonomics`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ERGONOMICS%20vs%20BLAARG%202024-06-04%2001-39%20league%20.ttrm) | 20 | 149.1 | 3.04 | 0.818 | 17 | 184 | 25740 | 0.829 | 0.617 | 5.27 | 0.17 | 6.37 | 14.27 | 7.0 | 5.0 |
| 42 | [`gyan99`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/GYAN99%20vs%20APPLEMX%202024-05-31%2010-29%20league%20.ttrm) | 32 | 149.4 | 3.04 | 0.819 | 11 | 106 | 16642 | 0.852 | 0.659 | 5.40 | 0.29 | 5.25 | 18.59 | 6.0 | 7.0 |
| 43 | [`rky1618`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ORANGEJUICE%20vs%20RKY1618%202024-05-02%2023-48%20league%20.ttrm) | 26 | 164.2 | 3.51 | 0.781 | 13 | 139 | 19785 | 0.769 | 0.607 | 5.60 | 0.17 | 5.38 | 15.21 | 6 | 5 |
| 44 | `eyevy` | — | 165.6 | 3.47 | 0.796 | — | — | — | — | — | — | — | — | — | — | — |
| 45 | [`anberdoodle`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/AKARIN%20vs%20ANBERDOODLE%202024-05-11%2002-57%20league%20.ttrm) | — | 149.5 | 3.32 | 0.752 | 23 | 258 | 34578 | 0.771 | 0.611 | 5.12 | 0.43 | 5.49 | 15.50 | 6.0 | 4.0 |
| 46 | [`neversaygg`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/FIRESTORM%20vs%20NEVERSAYGG%202024-05-28%2022-57%20league%20.ttrm) | 28 | 163.0 | 3.22 | 0.843 | 10 | 114 | 14105 | 0.768 | 0.601 | 5.76 | 0.38 | 5.20 | 14.97 | 6.0 | 4.5 |
| 47 | [`neko_murasame`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/5HAN%20vs%20NEKO_MURASAME%202024-06-02%2009-39%20league%20.ttrm) | 23 | 169.0 | 3.61 | 0.781 | 11 | 110 | 14100 | 0.803 | 0.669 | 5.77 | 0.96 | 4.40 | 12.84 | 5.0 | 4.0 |
| 48 | [`tiki2tgt`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/NAIRRY%20vs%20TIKI2TGT%202024-06-03%2007-29%20league%20.ttrm) | 34 | 150.0 | 3.15 | 0.794 | 12 | 107 | 12345 | 0.844 | 0.686 | 6.47 | 0.23 | 5.15 | 13.63 | 7 | 4 |
| 49 | [`unnamed`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/COLDLESS%20vs%20UNNAMED%202024-06-04%2000-27%20league%20.ttrm) | 37 | 142.9 | 3.39 | 0.702 | 14 | 149 | 18890 | 0.746 | 0.570 | 5.23 | 0.49 | 5.77 | 15.21 | 6 | 4 |
| 50 | [`cmdingo`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/CMDINGO%20vs%20COMBOSTORM%202024-06-04%2001-42%20league%20.ttrm) | 31 | 144.9 | 3.51 | 0.689 | 14 | 144 | 15632 | 0.766 | 0.615 | 6.38 | 0.25 | 4.72 | 13.31 | 7.0 | 3.0 |

## 六月前 50 名中的其他选手

| 六月 | 选手 | 场 | 局 | 块 | APP | 送出/块 | TSD | TST | 四消 | 普消 | B2B | Combo |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 27 | [`___nek0`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/5HAN%20vs%20___NEK0%202024-06-02%2009-59%20league%20.ttrm) | 10 | 102 | 11630 | 0.800 | 0.631 | 6.32 | 0.50 | 5.20 | 12.75 | 6.0 | 4.0 |
| 29 | [`cubi`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ADRIPRO1000%20vs%20CUBI%202024-06-03%2022-49%20league%20.ttrm) | 17 | 178 | 19930 | 0.749 | 0.574 | 5.85 | 0.10 | 5.16 | 16.51 | 5.0 | 4.0 |
| 30 | [`poisondrought`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ADRIPRO1000%20vs%20POISONDROUGHT%202024-06-03%2023-17%20league%20.ttrm) | 21 | 235 | 27509 | 0.791 | 0.595 | 5.41 | 0.23 | 5.37 | 16.70 | 5 | 4 |
| 33 | [`macrowabe`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/MACROWABE%20vs%20ANBERDOODLE%202024-05-30%2023-49%20league%20.ttrm) | 10 | 102 | 14525 | 0.781 | 0.622 | 5.86 | 0.07 | 6.09 | 12.85 | 7.0 | 4.0 |
| 38 | [`akarin`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/AKARIN%20vs%20ANBERDOODLE%202024-05-11%2002-57%20league%20.ttrm) | 10 | 107 | 17001 | 0.808 | 0.633 | 5.82 | 0.12 | 5.54 | 14.45 | 8 | 5 |
| 39 | [`kisakifootrest`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/5HAN%20vs%20KISAKIFOOTREST%202024-06-02%2010-09%20league%20.ttrm) | 9 | 86 | 11519 | 0.704 | 0.554 | 4.23 | 0.17 | 5.62 | 15.44 | 6.0 | 4.0 |
| 41 | [`supernooba`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/COLDLESS%20vs%20SUPERNOOBA%202024-06-04%2000-16%20league%20.ttrm) | 14 | 144 | 19539 | 0.827 | 0.619 | 5.68 | 0.31 | 6.86 | 14.15 | 6.0 | 4.0 |
| 42 | [`_3-kimminseong`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/_3-KIMMINSEONG%20vs%205HAN%202024-05-11%2006-24%20league%20.ttrm) | 10 | 115 | 12442 | 0.747 | 0.577 | 6.03 | 0.06 | 5.28 | 15.30 | 5 | 4 |
| 43 | [`simpshrimp`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/SIMPSHRIMP%20vs%20CABOOZLED_PIE%202024-05-28%2004-19%20league%20.ttrm) | 9 | 92 | 12555 | 0.803 | 0.633 | 5.97 | 0.02 | 6.06 | 12.70 | 8.0 | 4.0 |
| 44 | [`gendragfan`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/GENDRAGFAN%20vs%20ALKALINEXTR%202024-06-02%2000-02%20league%20.ttrm) | 11 | 116 | 16143 | 0.734 | 0.575 | 5.41 | 0.55 | 5.07 | 15.34 | 5.0 | 4.0 |
| 46 | [`mewk`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ALKALINEXTR%20vs%20MEWK%202024-06-02%2023-23%20league%20.ttrm) | 11 | 117 | 18089 | 0.727 | 0.552 | 5.17 | 0.30 | 5.10 | 17.12 | 6 | 5 |
| 47 | [`alkalinextr`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/ALKALINEXTR%20vs%20ANBERDOODLE%202024-06-02%2020-16%20league%20.ttrm) | 20 | 223 | 30690 | 0.760 | 0.582 | 4.60 | 0.11 | 5.62 | 19.07 | 4 | 4 |
| 48 | [`yida`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/YIDA%20vs%20ADRIPRO1000%202024-05-02%2018-11%20league%20.ttrm) | 10 | 104 | 14019 | 0.750 | 0.583 | 4.63 | 0.22 | 5.64 | 17.33 | 6.0 | 5.0 |
| 49 | [`red231`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/RED231%20vs%20HSTERTS%202024-06-03%2003-48%20league%20.ttrm) | 6 | 67 | 8454 | 0.776 | 0.615 | 6.41 | 0.17 | 4.54 | 13.60 | 7 | 4 |
| 50 | [`tolecow`](https://github.com/el-creeper/TIPE-24/blob/2e6f031c47bd7cb56f84431763afaa07f8ac035b/stockage_des_donnees/x/GYAN99%20vs%20TOLECOW%202024-05-29%2012-05%20league%20.ttrm) | 10 | 102 | 15089 | 0.802 | 0.659 | 5.92 | 0.20 | 5.31 | 12.66 | 7.0 | 4.0 |
