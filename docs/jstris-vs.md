# Jstris 双人搜索、单消效率与同盘复查

在仓库根目录构建。全部对局使用[本地裁判](../crates/games/jstris/src/rules.rs)，访客脚本默认仍为 `tactics`。以 `spin` 为旋消与爆发对照，对手 `tdpc` 换了定式、共享主要搜索，`tactics` 用另一套选招逻辑。下文的成绩只对应本地模型和指定对手。

```sh
cargo build --release --locked --bin tetrisbot --example jstris --example watch
python3 -B browser/watch.py --lab spin tactics --pps 3.25 --p2-pps 3.025
```

打开 [本机观战页](http://127.0.0.1:18765/)，可修改两席策略和速度，点「新对局」生成比赛。播放倍速、单步和拖动不影响裁判时间。仅看录制，可用 `--replay` 搭配 `--export` 离线打开，不需要运行服务或安装网页脚本。

速度分组、净送拆分和配对区间见[实测结果](jstris-results.md)。高 PPS 需要计算更多落块，`--timeout 300` 可把每局等待时间从 60 秒延至 300 秒，初始局和后续新对局一起生效。

先看[实力复盘与压力窗口](jstris-strength.md)，了解哪些单消能续上四消、哪些预警值得响应、如何从连续上涨的败局里找到仍可换招的时刻。

## 看一手为什么需要旋转

运行 `python3 -B browser/watch.py --lab spin-180 spin --pps 5`，在「必须 180°」或「旋转续 REN」下选择席位，点「分解 P1」看从换块到硬降的沿途占格。左右旋、180° 三个必要性筛选会分别检查去掉一种操作后，是否还能靠当前块或 Hold 里的块完成任意一次挖掘或续连。按键顺序、规则假设、示例局与消融数据见[旋转与挖掘](jstris-rotations.md)。

[旋转实测](jstris-rotation-results.md)按决策时的可达落点和随后双方的实际行动，核对放弃与采用各自的正反例。

## 单消要怎么判

以有消行的落块作为单消率分母。一手消两行只算一次消行手，统计攻击/行时才算两行。原始攻击包含用于抵消的行数。净送是裁判实际发出去的行数，接收者仍可抵消。查看攻击强度要同时看净送/块和对方实际涨行。

| 标签 | 裁判怎样认定 | 容易误判的地方 |
|---|---|---|
| 单消 | 一次锁定消一行 | 包含 T 旋和全消 |
| 零攻普通单消 | 非旋、非全消，原始攻击为零 | 发出零行但抵消了来袭的手不在内 |
| 挖掘 | 清掉带有真实垃圾格的行 | 九格满的自建井也像垃圾，须跟踪格子来源 |
| 挡涨 | 消行后仍有已到期、尚未抵消的行 | 将来到期的包不能算当前挡涨 |
| 后续兑现 | 下一段连续消行中实际有攻击，包括全消或被抵消的攻击 | 不同单消可能共享同一段后续，不能把收益重复相加 |
| 孤立单消 | 零攻普通单消没挖、没挡，且随后在断连前没有攻击 | 对局先结束的未决后续排除。也可能在修形、保命或为断连后的攻击铺路 |

[回放分类](../crates/games/jstris/src/arena/review/singles.rs)先记录事实，再给互斥原因。当前局面参与搜索，后续结算仅供复查。观战页在「零攻单消」与「孤立单消」间切换，按钮显示该局总次数。按 `1`、`2` 前往相应席位下一次，已到末次则从头循环。遇到等待帧只数该席位真实落块。具体动作与盘面由 [watch](../crates/games/jstris/src/arena/watch.rs) 重建。

按 `D` 暂停并查看「消行明细」，`Esc` 关闭。窗口只计算到当前帧。全消优先，其余按普通单消、普通双或三消、四消、T 旋单消和 T 旋多行分组，T 旋含 Mini。当手攻击扣除本方抵消后形成净送，以后可能被对方抵消、实际涨起、或在查看时仍未处理。结束前未涨的部分不会提前记入。旧观战 JSON 若缺少涨行记录，去向显示为 `—`，可从原始 `.tmr` 重建。

### 同一手换招的正反例

```sh
target/release/tetrisbot --threads 1 --pps 2 lab spin spin 614213 target/base-614213.tmr
target/release/tetrisbot --threads 1 --pps 2 lab spin-check spin 614213 target/check-614213.tmr
python3 -B browser/watch.py --replay target/base-614213.tmr --compare target/check-614213.tmr --export target/compare-614213.html
```

每次录制或导出用新文件名。两局都从同一种子、时钟和供给开始。第一次分歧在第 244 手，P2 同手动作相同。点「窗口末」比较包含分歧手在内的十次落块，任一方对局提早结束时取两组都能看到的共同手数。点「终局」分别跳到两局结尾。

| 位置 | 发生了什么 | 判断 |
|---|---|---|
| A 第 237 手 | I 单消打断 B2B，下一手 I 全消发出 10 行 | 只看当手会错罚。地址加 `#p1=237` 定位 |
| A 第 244 手 | S 单消，不挖也不挡。原搜索预计第 5 手全消，实际中途先涨 4 行 | 随后十手净送 3，整局 171 秒胜 |
| B 第 244 手 | 换用 `PRCH`，这手不消，接出 T 双消 | 随后十手净送 8，整局 180 秒平 |

A/B 比较的是两条完整策略。分歧之后双方都按新盘面继续决策。只研究替换一个首手的后果，应使用下面的 `fork`，不把整局胜负归因给单手。

反方向的例子是 623202-0 第 307 手。A 以 `SRRRCH` 挖掉一行垃圾，当下零攻击。B 的 `PLLLAH` 不消行。原供给随后十手净送 7 对 4，另两次匹配供给分别是 5 对 4、7 对 4。两条完整策略这局都打满 180 秒。

```sh
target/release/tetrisbot --threads 1 --pps 2 lab spin tactics 623202 target/base-623202.tmr
target/release/tetrisbot --threads 1 --pps 2 lab spin-tie tactics 623202 target/tie-623202.tmr
python3 -B browser/watch.py --replay target/base-623202.tmr --compare target/tie-623202.tmr --export target/compare-623202.html
target/release/examples/jstris fork spin tactics spin-tie 10 2 307 target/base-623202.tmr
```

### 64 局开发集

`E/skim` 对应 `E/fifo-dev/2-spin`，P1 和 P2 都是 `spin`，2 PPS、32 对交换供给。P1 共 17,908 手，其中 7,667 手发生消行，单消 3,635 次，占 47.41%。普通非全消单消 3,139 次，其中零攻击 1,596 次。按顺序排除挖垃圾 367、挡到期包 469、随后有连击加成 497、记录结束无法判断 4，剩下 259 次。其后仍有攻击的 67 次中有 12 次接出全消。最后 192 次满足孤立口径，占全部落块 1.07%，其中 94 次断 B2B。

把这 192 个局面改为避开普通零攻单消的搜索，双方后续重算十手。原供给加两次匹配的新供给先在每手内取均值，71 次净送增加，114 次减少，7 次持平，平均少送 0.828 行。剔除同局重叠窗口后 162 处，平均少送 0.737 行。选择点按原局事后标签筛出，实战不能把这一标签作为选招依据。`skip` 同时会改变剪枝时留下的分支，结论仅限此次替换方法。详见[进度及原始目录](jstris-progress.md)。

## 每席独立时钟

- `--pps` 可用于 `lab`、`battle`、`selfplay`、`duel`、`timed` 和 `tbp`。`lab`、`battle`、`selfplay` 另接收 `--p2-pps`。每局内各方固定速度，未填 P2 时随 P1。
- 访客面板可分别设置两方 PPS。对手留空则同速。选择 3.25 对 2.75 时，两方目标间隔为 307.692 与 363.636 ms。[公开客户端](https://s.jezevec10.com/js/bot.js?v=1.40.1)的 `setBots` 逐席创建 Bot，PPS 模式按各自配置换算 `moveDelayMs`。开局前复核两席类型及目标间隔。配置没有提供对手下一锁的准确相位，不能从这里推断相对时钟或实际吞吐。
- [时钟](../crates/games/jstris/src/cadence.rs)把目标间隔保留到纳秒，按落块序号从起点累计，再舍入到毫秒。12 PPS 的第六手在 500 ms。可表示间隔 1–180,000 ms，即每秒 1/180 到 1,000 块。超出会校验失败。极低速度一局可能只有一两手，极高速度仍需相应计算时间。
- 同刻先各自锁定并抵消旧包，再交换新包。按每个包送出时刻加 500 ms 计算到期，非消行才上涨。对手的三手预告按其真实落块时刻和相对相位进入搜索，不能把我方第几手直接当作对手第几手。裁判的块序和垃圾洞位使用独立的随机流。
- `lab` 省略 `--lab-ms` 时各策略用自身固定的搜索量。`spin` 常用宽度 96，`tactics` 可用 24 或 56，跨风格的固定设置比较包含算力差。加 `--lab-ms 25` 给双方同样的单手时限，最多等于较短周期的整毫秒部分。先准备贪心动作，超时丢弃迟到结果。连准备也超时则硬降。时限决定接受哪个动作，操作系统调度仍可能让返回晚于时限。`clock1/2` 报实际耗时与回退，丢弃节点和束宽单列。
- [回放头](../crates/games/jstris/src/arena/clock.rs)保留 v1 的 500 ms 与相位、v2 的同速整数周期。v3 格式为 `tm-local-v3 seed P1毫秒 P2毫秒 [P2初始相位毫秒]`，用于异速、小数或自定义相位。开放 180° 的比赛用 `tm-local-v4 seed P1毫秒 P2毫秒 P2初始相位毫秒 掩码`，掩码 1、2、3 依次允许 P1、P2、双方使用 `F`。旧格式和未授权的席位都拒绝该输入。`-` 表示该席位等待。极端异速等待帧出现 `packets=carry` 时，从上一个队列加本次新发送恢复。回放由裁判从种子和动作逐步核对。
- `tm_period_ms` 为兼容用整数。TBP 精确时钟另传 `tm_interval_ns` 和从 1 开始的 `tm_lock_index`。对手还需 `tm_next_ms` 和有效垃圾表。初始相位可选。对手仅有可见底部 20 行、当前块及五个预览、Hold、连击、B2B 和公开包信息，最多取最早的 128 包。后续洞位、隐藏块和上方棋盘不暴露给决策。访客缺可靠相位时不启用依赖准确时间的响应。
- 对手的三手全消精算只在本地席位允许半转，或同一 TBP 观察明确给出 `tm_enemy.tm_180 = true` 时使用半转。省略、`false`、数值或字符串都按双向 90°。该字段不改变己方策略与合法按键。对手的输入能力来自公开规则，不能从录像后续动作猜测。
- `spin-180-cover` 要求同一快照含有效的己方 `tm_due` 和 `tm_delayed`，有 `tm_packets` 时还要与到期总数一致。普通 suggest 可沿用已存的成对观察。仅刷新对手信息的 suggest 或 tm_update 保留本手已知的己方挂包，但不据此认定新快照的来袭为零。己方垃圾表不完整或无效时，采用 `spin-180`，标注 `move_info.fallback = "unknown_meter"`。新局、落块和补充新块均不跨手沿用旧挂包。

## 全消预警和应对

三手可行性检查与主搜索的接线见 [threat](../crates/games/jstris/src/search/threat.rs)、[Planner](../crates/games/jstris/src/search/live.rs) 和 [路径评分](../crates/games/jstris/src/search/tactics.rs)。每次新观察重新判断，只看真实可见块序。预警给出一条可行路线，不估计对手采用它的概率。

1. 可见顶部被占标记未知。无涨分支对手数 `k=1,2,3` 求整数 `r`，要求 `A+4k=10r`，`h≤r≤4k`。`A` 是已占格数，`h` 是堆高。若相邻两列在目标高度内没有同一行都为空，四格块无法跨过该边界，左侧待填空格必须是 4 的倍数。
2. [合法路线](../crates/games/jstris/src/search/threat.rs)考虑当前块、Hold、可达落点、攻击表和 FIFO 抵消。若某一步不消行且仍有到期垃圾，无涨路线作废。中断求解不产生可响应路线。使用每手净送序列，代替原来三手预测，避免同一全消算两次。
3. [离线单包分支](../crates/games/jstris/src/search/threat/rising.rs)假设已公开的一包涨了 `g` 行，满足 `A+4k+9g=10r`。插入占一次不消行，故 `r≤4(k−1)`。先枚举涨前动作、部分抵消及插入时刻，再逐列假设洞位。`holes` 合并不同涨前动作，`same_prefix_holes` 只记同一组涨前动作最多能接住的列。这两个集合不能直接转成胜率。实际洞位在涨起后从棋盘标注。多包、未来新增垃圾都不在精算范围。
4. 回放 `alert` 从被观察者每次锁定后取样，舍弃剩余不足三次落块的起点。`lead_ms` 对应无涨目标，`conditional.lead_ms` 对应条件路线，`actual_lead_ms` 是实际全消。`combined_hit` 计算覆盖的窗口，一个窗口可能有两种目标手次。`predictions` 和 `prediction_hits` 按预测条数记。`misses` 仍保留无涨分支漏掉的原例。
   `alert-90` 仅让观察者忽略半转，原对局照常校验。`half_turns` 是回放权限，`observed_half_turns` 是观察者采用的权限。报告 `by_rules` 按席位、实际和观察者权限分组。`pc_targets` 按同一局同一席位的全消手次去重，只数出现在完整窗口里的目标。`first_lead_ms` 为各目标最早预警提前量之和，完全漏报按零计。`exact_final_send` 只比较命中窗口最后一手的净送。未附观察权限的旧报告仍计入总体。
5. 回放 `responses` 改在 P1 决策前观察，以 P2 真实落块序号对齐。具备已知时钟、合法路线、全消当手净送至少 4 且不晚于我方第五个间隔才进入备选。`warnings` 数 P1 决策次数，`targets` 按 P2 目标手次去重，`heavy` 是实际全消净送至少 4 行。收包后只数接收者后续实际锁定，若先结束且未死亡则截尾。同刻已死亡不能归因于刚发送的包。首手分叉的五手、十手存活另从分歧手起算。

   `responses-p2` 把视角换到 P2，分析 P1 给出的压力。分别加 `-90` 可仅关闭观察时的半转，保持两席动作验证、时钟、供给和挂包不变。返回的 `observer` 为 1 或 2，`enemy_180` 标记观察时是否允许对方半转，`quarter_only` 指强制对照。周期仍按 P1、P2 排列。旧标签默认 P1 视角，未知权限保留为空。可以把两种视角和受限对照交给同一次 `scripts/jstris_review.py responses`，会分开列出。与 `fork alerts` 联接时只接受原始规则的 P1 视角。

历史 140 局重验共 151,572 个窗口、646 个全消事件、1,935 个正窗口。无涨几何含顶部未知共 3,745 个候选，简单地放行所有可能上涨会增至 46,629。无涨合法路线为 1,969 个，命中 1,934 个正确手次。条件分支额外发出 8 个预测，只有 1 个实际兑现。359502-1 的 P2 第 18 手后，T 接 4 行，再放 L、I 可覆盖所有洞列。实战的 I、L 顺序只适用于第一列，实际提前量为 600 ms。该组覆盖全部正窗口，包含用于发现并修正遗漏的回放。

| 无涨目标 | 几何通过 | 合法路线 | 命中手次 | 实际发生 |
|---|---:|---:|---:|---:|
| 1 | 684 | 643 | 643 | 643 |
| 2 | 977 | 655 | 646 | 646 |
| 3 | 1,911 | 671 | 645 | 646 |

另有 173 个可见顶部未知。对手可以更改选招，还可能收到新攻击。以上覆盖率不代表换招一定获益。

### 选项区别

所有单消与预警候选均从 `spin` 单独出发，互不叠加。`attack` 构建不提供相同的旋消搜索，TBP 对相应请求明确标记回退。只有标准构建的匹配对局才进入下表的比较。

| 选项 | 相对 `spin` 的变化 |
|---|---|
| `pc-watch` / `pc-scout` | 记录几何 / 有可靠对手时钟时再核实无涨合法路线，不改变评分。耗时仍占预算 |
| `pc-forecast` | 达到响应条件时替换三手预测，保持原选招评分 |
| `pc-rush` / `pc-guard` | 分别奖励立即净送、保留全消到达之后的抵消。未触发时按原版预测 |
| `spin-fifo` | 预测中的发送抵消额度只保留到对手首个已到期且预测不消行的落块 |
| `pc-risk` | 仅对己方全消前预计已涨起的行数扣分，最多扣 1,800。仍保留模拟全消的攻击收益，预测错误会影响取舍 |
| `spin-clean` | 低压、没有来袭、没有预计立即涨行时，额外惩罚未挖井的首个普通零攻单消，断 B2B 再扣分。搜索只能从可见形状估挖掘 |
| `spin-ren` | 延后低压第二次连消的 60 分，下一次可见消行兑现。受深度折扣影响，若已到终层则没有这次返还 |
| `spin-flow` | 在可见路径中记录未兑现的低压单消，有攻击或全消时清账，断连才扣分 |
| `spin-check` | 原选是普通零攻单消、无挂包、初始最高 12、前两手无全消时，对最多三个未做余袋估值的其他首手补算，需要综合分高出至少 250 |
| `spin-tie` | 与前一项相同的入口，合并原有终局和补算候选。允许评分落后至多 100，要求可见段扣除已知挂包后的可用攻击不减、危险值不高于原值与 10 的较大者。仅用于实验 |

后两种都只复查同深、同余袋分布的合法候选。没有余袋估值、分区搜索或复查超时均保持原比较。`spin-check` 改用终层复查后，614213-0 第 244 手搜索节点从原版 25,211 增至 25,649，完整重跑第二束需 49,916。该例不代表平均开销。

### 双 T 和反击时机

`fork spin spin doubles 10 2 auto` 查找当前可合法 T 双消、且另一个 T 已可见的局面。分别保留立即、推迟、推迟且可连做两个 T 双消的候选。候选评分使用可见范围，后续重算允许改变计划。`doubles` 报告同时具备两种选择的局面，附不相交窗口。只有实际发生的 T 双消计入兑现。

| P1 对 P2 的 PPS | 同时可选 | 原选 | 强制立即 | 强制等第二 T | 条件切换 |
|---|---:|---:|---:|---:|---:|
| 2 对 2 | 11 | 75 | 62 | 66 | 65 |
| 5 对 5 | 38 | 112 | 95 | 95 | 98 |
| 2.75 对 3.025 | 6 | 15 | 13 | 12 | 13 |

右侧为原供给各十手窗口内**新发包**造成的实际涨行差合计（对手减己方）。条件切换在无旧包、首次攻击延后不超过 500 ms、两次双消不超过一秒、扣除已知挂包后的可用攻击不减且危险不升、两手峰值更高时等待。其余立即。原样本均无窗口内死亡，未发现值得强制等待的普遍收益。610204-0 第 71 手推迟能在相邻两手打出 5+5。612282-0 第 265 手急需抵消，立刻可消掉 5 行，等待会先吃 5 行。两个局面都已写入[回归测试](../crates/games/jstris/src/arena/review/tests.rs)。

## 复现与定位损失

工作树以 `2b0b562` 为起点，原生旋消候选从同级 `jstris-tspin` 当时未提交的工作区抽取，32 个基础文件的摘要在 [清单](jstris-vs-baseline.sha256)。未将该树的其他实验合并进来。文中 `E` 为本工作树的 `target/experiments`，不由 Git 追踪。[实验进度](jstris-progress.md)记录版本、种子、预注册条件和失败案例。示例用新目录，复跑时换新的输出名。

```sh
mkdir -p target/runs
target/release/examples/jstris singles target/base-614213.tmr > target/runs/base.singles.jsonl
target/release/examples/jstris alert target/base-614213.tmr > target/runs/base.alerts.jsonl
target/release/examples/jstris responses target/base-614213.tmr > target/runs/base.responses.jsonl
target/release/examples/jstris fork spin spin alerts 10 2 auto target/base-614213.tmr > target/runs/alerts.jsonl
target/release/examples/jstris fork spin spin spin-check 10 2 244 target/base-614213.tmr > target/runs/check.jsonl
python3 -B scripts/jstris_review.py singles target/runs/base.singles.jsonl
python3 -B scripts/jstris_review.py alerts target/runs/base.alerts.jsonl
python3 -B scripts/jstris_review.py responses target/runs/base.responses.jsonl target/runs/alerts.jsonl
python3 -B scripts/jstris_review.py rank target/runs/check.jsonl
```

`fork` 参数依次为原 P1、原 P2、实验、P1 手数窗口、额外匹配供给数、`auto` 或指定 P1 手次、原回放。它使用固定搜索量和默认权重，先校验录制动作，要求原选择可复现。两条分支都由裁判掌握供给，原版和替代手看到相同公开状态，替代只发生在第一手。随后双方用原策略重新决策。额外样本保留已知预览和余袋约束，重新抽取未知块与未揭晓洞位。样本按供给身份与手次匹配，不把它们算成新增的独立对局。真实回放、额外样本和短期分差要分开看。

- `wide` 每局按连击、高盘、来袭与其他类别选高风险点，用 192 宽复算。`rank` 同列正例和反例。变化排序先看窗口内胜负，再看双方新包涨行差，配对统计包括没有改招的对局。
- `singles` 在 `spin` 基线上对照避开零攻单消、低压罚分、延后连击奖励等。在 `spin-180` 系列上仅测试保留原旋转权限、当前手避开普通零攻单消的 `skip` 分支。用 `skims` 将其输出和同一批 `singles` 标签联接。`doubles` 用同名报告，`alerts` 可和 `responses` 联接，核对原局预测是否兑现及误防代价。
- `t-singles` 检查普通、Mini 和完整 T 单消，找首个落地的 T 就能旋转双消的路线，可在当手兑现。`t-setup` 只检查普通 T 单消，按原回放往前数两次 P1 落块，要求当时已看到 T 且中间未用过 T。两者都排除原局全消，选同深无已上涨行的最高分合格路线。该路线首手不同时才分叉，不遍历次优首手。原束里没有合格路线并不能证明可达解不存在。
- `rank` 的 `first_t_results` 统计改选后实际落地的首个 T 做了双消、做了其他落点或窗口内未用 T。`first_t_detail` 按原供给的队列序号与 Hold 区分双消是否用原来单消的 T，分别记为 `same` 和 `different`，窗口未覆盖原单消时记 `unknown`。另列当手双消、对照也做双消、对照首次用 T 时机改变和未满窗口次数。一个选点可重演多次，换招概率与重演兑现比例要分开解读。
- `jstris_packets.py` 审计收到、抵消、上涨和尚未结算的行数，要求每方守恒。`by_clear` 按发送方消行类型追踪每行最终去向。每个新包净送至少 4 行时观察收包方后续 5 和 10 手。多个包可重叠，不能把它们当独立胜率样本。

### 对战与配对

```sh
for style in spin spin-ren
do
  python3 -B scripts/bench.py --lab-against tactics --threads 1 --jobs 2 \
    --style "$style" --pps 2.75 --p2-pps 3.025 --start 630275 --pairs 8 \
    --timeout 300 --out "target/runs/$style"
done
python3 -B scripts/compare.py --before target/runs/spin --after target/runs/spin-ren
python3 -B scripts/jstris_pairs.py --before target/runs/spin --after target/runs/spin-ren \
  --solver target/release/examples/jstris --singles --forks target/runs/first.jsonl
python3 -B scripts/jstris_review.py rank target/runs/first.jsonl
python3 -B scripts/jstris_matrix.py --solver target/release/examples/jstris --base spin \
  target/runs/spin target/runs/spin-ren
```

同一对交换两侧供给，胜计 1、平 0.5、负 0。对照保持相同二进制、对手、供给、时钟和线程。先检查 `games.csv` 的 F、E 与剔除数，`jstris_pairs.py` 含完整对照中的首次分歧和重放摘要核查。用 `--forks` 时要求同一冻结构建、固定搜索和标准权重。等时限对照给两份 `bench.py` 命令都加 `--lab-ms 25`，不要按确定性首手分叉解释时限结果。

`jstris_matrix.py` 可传同一对手的多组速度，每组每种策略一个目录。策略和种子缺失、种子跨组重复或有故障都会报错。`conditions` 中是整组按总量相除的观测值。`candidate_minus_control` 是逐局求比率、两腿取均值、再算配对差，各速度组等权。分层自助法按完整供给对重抽 10,000 次，随机种子 42，给出 95% 百分位区间。不同分母可能导致两种差异不完全一致。多策略筛选没有做多重比较校正。

`jstris_matrix.py` 也可单独比较采用 `--budget-ms` 的外部 TBP 计时对战。要求对手二进制摘要相同且每局均发送 `seven_bag` 规则并收到 `ready`。[握手](../crates/games/jstris/src/opponent.rs)无法确认对手是否在搜索中利用余袋信息。默认不接受弃权。只有外部计时对照可以加 `--exclude-forfeits`，整组的所有策略一并排除出现 P2 弃权的供给对。查看 `attempted_games`、`games`、`forfeits` 与各策略 `all_results`，不能只报有效子集。没有共同有效对、超时或程序报错时仍拒绝比较。

每次计时以最后一次可见信息写出为起点。记录本地决策返回、向外部进程请求建议和请求后的响应耗时三项。前两项用同一个起点，最后一项从发请求起算。`summary.json` 的 `tbp_window` 只汇总正常局。用 `local_late / samples` 检查我方返回时是否已到时，用 `request_extra_1ms / samples` 检查请求是否晚了至少 1 ms。各局的 P50、P95、P99 在 `games.csv`。汇总分位数要说明是逐局统计量的分布，不能把均值充当合并后的分位数。

[计时等待](../crates/games/jstris/src/opponent.rs)在本地选招提前结束时分段休眠，每次按同一截止时刻计算剩余时长。普通未计时的 TBP 启动与增量等待保持原设置。[Rust 文档](https://doc.rust-lang.org/std/thread/fn.sleep.html)说明唤醒可能晚于请求时长。分段休眠仍受调度、两边各自提前结束和进程传输影响，不保证双方实际消耗同样的 CPU 时间。

### 延迟与 Worker

```sh
python3 -B browser/build.py
node browser/test-worker.cjs
node browser/test-watch.cjs
python3 -B browser/test_watch.py
python3 -B scripts/latency.py --engine target/release/tetrisbot --threads 1 \
  --style spin --seven-bag --meter --enemy --count 500 \
  --worker-html target/runs/worker-spin.html target/runs/spin/*.tmr
```

进攻版另用 `cargo build --offline --locked --release --features attack --target-dir target/offense`、`python3 -B browser/build.py --attack`、`node browser/test-worker.cjs --attack` 核对所有旋消策略均明确回退到 Power。

用相同回放、参数和抽样方式分别测各策略。`--guest-clock` 去掉对手精确周期、序号与相位，只保留名义间隔。`--worker-html` 把本地 Worker、公开观察和原生落点打包，浏览器打开后点「开始测时」。耗时含消息往返，不计握手和前十次预热。`mismatches` 给出与原生落点不同的样本下标。`path_mismatches` 单独检查按键路径、是否必须半转及双向 90° 能否抵达相同占格。`alert_mismatches` 另对照全消预警和回退原因。`paths`、`used_180`、`requires_180` 统计原生上报路径、用过半转和必须半转的手数。没有诊断路径的策略不计入三项手数。Worker 的离线结果不包含站点的计时器、DOM 和联机延迟。

## 对照过哪些上游做法

[Jstris 的攻击说明](https://jstris.jezevec10.com/about)和[垃圾机制说明](https://jstris.jezevec10.com/guide)是本地规则的参考。各对手的原始分数和时钟不能直接套在本地。下列链接固定到核查的版本，观察到的实现不等于同预算下的胜率。

| 参考实现 | 确认的机制 | 当前取舍 |
|---|---|---|
| Cold Clear [默认配置](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/lib.rs#L68-L82)、[模式切换](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/mod.rs#L185-L240)、[桌面线程池](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/desktop.rs#L142-L161) | 默认一线程且未启用 PC 循环。满足底部、Hold 和预览条件再尝试切换，使用共享工作池 | 己方 `pc`/`tempo` 在多线程时对非一手的全消和备用束搜索用 `rayon::join`。`spin` 将己方最多六行的解作为束内见证，扩宽同一局面时复用。对手三手核实受同一时限约束，失败回退普通预测 |
| [Zetris 解算](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L516-L640)、[PPT 选项](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris.PPT/Preferences.cs#L78-L112) | Misa 与 PerfectClear 有独立入口，检查盘面，PPT 的 PC 选项默认关闭 | 目前逐次新观测计算。对手预警仅占少量候选，尚无单独开常驻线程的耗时依据 |
| zxcl [建议入口](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L224-L277)、[全消边界](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L406-L459)、[作者运行说明](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/README.md#L75-L94) | 在空盘进入循环，专门规划四行全消。无法衔接时不给出动作。作者报告单线程 WASM 在边界约需 5–15 秒，建议回合制 | 本地仅用当前块、五预览和 Hold。未补齐隐藏块，未使用该解算器。保留短窗限时和非全消后备。I 块半转的差异见[踢墙表核对](jstris-rotations.md#旋转搜索与协议) |
| [KasugAI 搜索与推测](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L807-L850)、[废消权重](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/eval.rs#L937-L960)、[Alice 配置](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/config/weights/alice.toml#L166-L175) | 每个首手取最佳终局。废消权重默认与可选配置有区别，PPT2 的垃圾节奏不同 | 用缺失首手补算和低压单消消融分别验证，保留本地 500 ms 结算 |
| [Nana 配置](https://github.com/nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Config.hpp#L9-L82)、[消行评分](https://github.com/nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L430-L466)、[Cold Clear 2 默认权重](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/default.json#L10-L41) | 单消有独立代价，同时考虑其他清行和连击等因素。Nana 默认目标规则与这里不同 | 用本地真实垃圾和攻击标签拆开，避免将全消前手和保命单消统一降权 |
| [Clys](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/beam.cpp#L133-L244)、[Sold Slear 实验分支](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/rg-spike-rerank.mjs#L16-L34) | 候选访问与余袋估值、相近首手的压力比较 | 限制额外首手数，使用本地可见队列，未移植对方长预览、假设来袭量和 S2 攻击公式 |
| Opponent-Aware Tetris AI [默认入口](https://github.com/jaredtambua/opponent-aware-tetris-ai/blob/02d3592289a5149a125783e5a30c6523c4669e82/main.py#L429-L437)、[传入对方盘面](https://github.com/jaredtambua/opponent-aware-tetris-ai/blob/02d3592289a5149a125783e5a30c6523c4669e82/main.py#L718-L727)、[状态控制器](https://github.com/jaredtambua/opponent-aware-tetris-ai/blob/02d3592289a5149a125783e5a30c6523c4669e82/src/ai/efficient_ai_opponent_aware.py#L139-L196) | P2 默认深 6、束宽 14。对方最高列超过 16 且成组洞数不超过 4 时，允许自己在更高的盘面采用乐观权重。缺对手观测时回到常规门槛 | 先查对手状态是否真能改变选择，再检查收益。该条件不能确定三手全消的概率，未在相同规则和速度下对战。本地继续以锁定前的可见信息、到包顺序和抵消空间判断 |
