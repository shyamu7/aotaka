# Jstris 全消与连击实验

在 0.13.0 的本地规则上增加两个可选策略。保持贪心、默认束搜索和原有实验策略的选择入口。在线房间可能使用不同的[攻击表和垃圾配置](https://jstris.jezevec10.com/about)，下列数字只适用于本地模型。

```sh
cargo build --release --locked
target/release/tetrisbot --threads 2 --pps 2 lab pc bag 42
target/release/tetrisbot --threads 2 --pps 5 lab tempo bag 42
python3 -B browser/build.py
node browser/test-worker.cjs
```

原生 lab、timed 以及 TBP 的 suggest.tm_style 接受 pc 和 tempo。完整策略需要当前块和五个预览，短队列沿用普通 TBP 出招。访客脚本的选项为「全消搜索」和「全消与连击」。两个选项都按需同步出招，后台思考开关仍走原来的 Nova。没有收到对手或垃圾包信息时，不填入猜测值。外部 timed 对战的双方看不到垃圾表与对手视野。

## 调研及取舍

逐项核对以下上游提交。它们采用的规则、预览和时间模型各异，这里对照决策方式，没有用它们的配置或胜率代替本地测量。

| 上游 | 实际路径 | 本地取舍 |
|---|---|---|
| Cold Clear 279edd7 | [默认关闭](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/lib.rs#L68-L82)的 [PC Loop](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/mod.rs#L185-L239) 在底行空且已知块足够时切换模式。可 Hold 时连暂存要有 11 块，禁用时 10 块。原生端用同一个 [Rayon 池](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/desktop.rs#L141-L162) 调度任务，无法给出方案时可切回常规搜索。[防守](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L150-L174)检查中间列及净压力，危险时保留爆发候选。 | 本地仅 5 预览，不从隐藏队列补足十块。用已有线程池，在可行的浅盘上保留主搜索备选。 |
| Zetris f2cfbe1 | [Bot.cs](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L512-L570) 在安全时发起 MisaMino 和可选的 PerfectClear 请求。决策时能中止未完成的任务，复核盘面和路径，失败用 Misa。支持[预求解和独立线程数](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L715-L857)，[该前端初始值](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris.TETRIO/Preferences.cs#L76-L100)为关闭和 1 线程。 | 独立的求解请求不代表始终占用一个专用线程。本地不跨回合沿用 PC 计划，每手复算，避免来袭破坏旧路线。 |
| Cold Clear 2 ed8b193 | [Freestyle 评价器](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L131-L166) 中 PC 可覆盖消行、续链和连击奖励，[默认权重](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/default.json#L35-L42) 开启该选项。 | 保留 [Chain::score 和 Attack::total](../crates/games/jstris/src/rules.rs) 的全消固定 10 行。 |
| Lemon Tea fb70e73 | [搜索](https://github.com/citrus610/lemon-tea/blob/fb70e735dfcab727d5ff1862ce4e02c3afc57a4a/bot/search.cpp#L395-L474) 保留最大爆发备选，中间四列高度加来袭、减候选爆发达到 20 时可改选。[REN 评分](https://github.com/citrus610/lemon-tea/blob/fb70e735dfcab727d5ff1862ce4e02c3afc57a4a/bot/eval.cpp#L163-L175) 在高度 10、15 加权，[预设](https://github.com/citrus610/lemon-tea/blob/fb70e735dfcab727d5ff1862ce4e02c3afc57a4a/bot/eval.h#L61-L79) 分别加 5、50。 | 本地每手消行都挡涨。先排除已知致死动作，再随堆高及到期行数提高抵消价值，保留零攻单消挡涨机会。 |
| Nana 3cb49c6 | [动作特征](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L254-L269) 按当前规则计算攻击，[评分](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L430-L475) 分开计算 B2B 消行、保链、攻击、操作时间和高盘代价。[默认规则和权重](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Config.hpp#L9-L55) 并非本地 Jstris。 | 分开计算抵消和实际送出。固定 PPS 下不把路径长度折算为真实锁定时间。 |

## 实现

**pc** 保留 Bag 的定式、估值、袋尾推断、束宽和对手压力项。定式没有命中时，[全消搜索](../crates/games/jstris/src/search/pc.rs)只检查总面积整除 10 且目标高度覆盖当前盘面的至多四行区域。每个目标仍限 700 次状态展开。相邻两列若在目标高度内没有任何同行空格，后续方块不能横跨这个边界。消行只会删除共同的整行，无法打通边界。因此边界左侧空格数必须为 4 的倍数。新策略在每层排除不满足这一条件的分支，旧策略保留原搜索顺序与预算。

[调度](../crates/games/jstris/src/search.rs)按一次观测最多执行一次专项搜索。多手目标在原生多线程池使用 Rayon join，与束搜索共享线程、等待双方返回。单线程、WASM 和一步收尾走串行。达到软截止时间会停止深入，全消无解、超预算或首手路径无法还原时采用束搜索。并行计数包含备选搜索工作。单线程命中时可提前返回。attack 构建沿用禁用专项 PC 的设置。

若已有连续三手消行，或已有到期垃圾，全消捷径必须每手消行。否则从已知第一包到期的那一手起必须消行。即使先前已经抵消全部垃圾，捷径也保守地维持该要求。这个限制只作用于全消捷径，常规束搜索仍可选其他路线。例子见[两手 O 收尾测试及超时回退](../crates/games/jstris/src/search/tempo.rs)。

**tempo** 在 pc 上增加以下调整。

- [每层先计算](../crates/games/jstris/src/search/live.rs)当前观测中尚未到期的原始行数 D。设父状态剩余 P 行，则到期量为 max(P−D, 0)。FIFO 保证剩余包是原队列后缀。攻击可以抵消全部 P，没消行时只移除到期量。分支[缓存键](../crates/games/jstris/src/search/graph.rs)包含 min(D, P)。不读取真实洞位。束搜索对已上涨部分沿用风险估值和出生检查，后续层没有重建完整的新地形。
- [战术评分](../crates/games/jstris/src/search/tempo.rs)在低盘、连击尚短时提高断 B2B 的代价。续连奖励取决于实际净送出和对手压力。最高列加到期量超过 10 后，抵消奖励随危险程度增加，到 16 封顶。已到期的抵消权重高于未到期。评分不改变裁判结算。
- 额外参数是实验假设。对手未来攻击、连击中途主动蓄力的收益仍由有限预览和已有估值近似。还没有跨回合的并行 PC 预取或独立线程性能对照。

## 测量结果

**建议保留 Bag 作为对照，优先用 pc 做后续全消实验。** 暂无依据替换默认策略。

[专项试验](../crates/games/jstris/src/search/tempo.rs)固定左四列各高四格，其余为空，独立取 215000–215127 的七袋流。先模拟一次空 Hold 以初始化暂存和预览，不把这块放进测试地形。关闭开局定式，单线程逐手重新搜索，每手都重放路径并用逐格裁判检查。六手内实际清空棋盘的次数为 Bag 102/128（79.7%），pc 和 tempo 均为 123/128（96.1%）。这一项只反映合成地形的完成率，样本未逐个证明有解。没有把它当成自然开局概率。

首轮调试用 211000 和 211010–211015。5 PPS 时首版 tempo 对 Bag 的 12 局均打满，净送出 5487 对 6050。随后把效率奖励和出招压力计算中的紧急量改为已到期量，按堆高及到期量调整额外抵消奖励，并加入全消分区剪枝。不同种子上的结果不能用来归因于单一改动。

### 配对对战

共 192 局。每对交换供块和垃圾洞位流，使用 [lab](../crates/games/jstris/src/arena.rs) 的 180 模拟秒上限、当前块加 5 预览、Hold、可推断袋状态和相同的公开观测。双方均用 2 线程、内置权重、常规束宽 24、战术束宽 56、默认深度 6，可确定袋尾时最多 7 层。采用固定工作量模式，双方均无额外墙钟截止。Nova 另有 64 次树迭代，和 Bag 的计算量不同。所有对战均通过回放校验。每组最后一位为 PPS，胜负以左侧为准，得分平局计半，方括号为按种子对重采样的 95% 区间（%）。每侧锁定数相同，其他双值按左右顺序列出。

| 组别 | 胜/负/平 | 配对得分 | 每侧锁定 | 原始攻击 | 净送出 | 抵消 | 全消 | 死亡 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| bag-nova-2 | 8/2/14 | 62.50% [50.00, 75.00] | 7123 | 6650 / 6502 | 4920 / 4722 | 1730 / 1780 | 14 / 12 | 2 / 8 |
| pc-bag-2 | 8/10/30 | 47.92% [40.62, 54.17] | 14340 | 13226 / 13343 | 9543 / 9871 | 3683 / 3472 | 32 / 29 | 10 / 8 |
| pc-bag-5 | 2/2/20 | 50.00% [50.00, 50.00] | 20043 | 17289 / 17185 | 10946 / 10988 | 6343 / 6197 | 146 / 76 | 2 / 2 |
| tempo-bag-2 | 6/7/35 | 48.96% [41.67, 56.25] | 14320 | 13152 / 13210 | 9610 / 9594 | 3542 / 3616 | 24 / 23 | 7 / 6 |
| tempo-bag-5 | 0/2/22 | 45.83% [39.58, 50.00] | 20981 | 17803 / 17936 | 11054 / 11659 | 6749 / 6277 | 119 / 91 | 2 / 0 |
| tempo-nova-2 | 5/2/17 | 56.25% [45.83, 66.67] | 7161 | 6601 / 6591 | 4763 / 4871 | 1838 / 1720 | 14 / 13 | 2 / 5 |

5 PPS 的 pc 每个种子对恰好都得一半分，得到零宽重采样区间。该样本只有 12 对，不能据此推断真实胜率恰为 50%。同批种子对 Nova 的[配对比较](../scripts/compare.py)中，tempo 相比 Bag 得分变化为 −6.25 个百分点，95% 区间为 −20.83 到 +8.33 个百分点。

[连击统计](../scripts/pressure.py)把上手结束时连续消行至少四手的落块算作机会，下一手继续消行算成功。它是实战条件比例，分母不保证有可续连的合法动作。爆发统计连续四手净送出至少八行的窗口。

| 对 Bag | 续连成功 / 机会 | 对侧 Bag | 爆发窗口比例（左 / 右） | T 双消（左 / 右） |
|---|---:|---:|---:|---:|
| pc 2 PPS | 795 / 1302 | 762 / 1243 | 5.26% / 5.39% | 807 / 813 |
| tempo 2 PPS | 790 / 1292 | 707 / 1181 | 5.57% / 5.55% | 753 / 831 |
| pc 5 PPS | 475 / 813 | 445 / 796 | 4.35% / 4.02% | 1334 / 1405 |
| tempo 5 PPS | 483 / 864 | 369 / 694 | 3.64% / 3.69% | 1401 / 1551 |

5 PPS 时 pc 得到更多全消，但净送出仍少 42 行。tempo 的长连续接比例较高，净送出少 605 行，T 双消也更少。高堆（落块前最高列超过 13）时，tempo 在 2 PPS 只有 26 次长连机会，5 PPS 更只有 2 次。下一轮宜从同一个真实局面分别测试保留 T、放弃全消及提前消行，单独测到期前后和高堆挖掘。再以新种子复测，检查能否在不增加死亡的前提下提高净送出。单看全消或续连次数容易误判获益。

### 延迟和复现

[延迟脚本](../scripts/latency.py)从上述 2 和 5 PPS 的 tempo 对 Bag 各取最先四对回放，以固定随机种子 42 混抽同一批 1000 个 P1 盘面。恢复公开的七袋和垃圾时序，不含对手快照。每次重新带盘面启动 TBP 搜索，10 次预热后测量写入请求至收到完整建议的墙钟时间。单位为毫秒。单次本机测量包含调度噪声，线程数同时影响主搜索，不能单独归因于全消并行。

| 策略 | 单线程中位 / P95 | 双线程中位 / P95 |
|---|---:|---:|
| bag | 3.20 / 6.54 | 3.01 / 5.45 |
| pc | 2.86 / 6.37 | 2.74 / 4.99 |
| tempo | 3.17 / 6.87 | 2.74 / 5.11 |

以下命令需使用新输出目录。策略版本由源代码和 bench 的 run.json 可执行文件摘要标识。首次 tempo 评估后添加了 pc 独立入口，未调节 tempo 权重。对 Nova 的比较使用同一版本的程序。

```sh
cargo test --offline --locked --release six_lock_pc_drill -- --ignored --nocapture
for s in pc tempo; do
  python3 -B scripts/bench.py --threads 2 --jobs 2 --style "$s" --lab-against bag --pps 2 --start 212000 --pairs 24 --out "target/recheck/$s-bag-2"
  python3 -B scripts/bench.py --threads 2 --jobs 2 --style "$s" --lab-against bag --pps 5 --start 213000 --pairs 12 --out "target/recheck/$s-bag-5"
done
for s in bag tempo; do
  python3 -B scripts/bench.py --threads 2 --jobs 2 --style "$s" --lab-against nova --pps 2 --start 214000 --pairs 12 --out "target/recheck/$s-nova-2"
done
python3 -B scripts/compare.py --before target/recheck/bag-nova-2 --after target/recheck/tempo-nova-2
for seat in 1 2; do
  python3 -B scripts/pressure.py --seat "$seat" target/recheck/tempo-bag-5
done
for s in bag pc tempo; do
  python3 -B scripts/latency.py --engine target/release/tetrisbot --style "$s" --seven-bag --meter --threads 1 --threads 2 --count 1000 target/recheck/tempo-bag-2/21200[0-3]-*.tmr target/recheck/tempo-bag-5/21300[0-3]-*.tmr
done
```

另按 moves 字段逐条比对上述 1000 个样本。三种策略各自的单、双线程动作均一致。双线程 Bag 与未改的 0.13.0、双线程 tempo 与增加 pc 入口前的评估程序分别逐条核对，完整 TBP 回复也相同。PC 并行会额外计算备选节点，所以不同线程数的完整回复摘要可能不同。最终程序另跑 5 PPS 种子 213000，与之前的 tempo 对 Bag 记录逐字节一致。

本机验证包括默认 release 全部 70 项、attack 常规 52 项、Python 9 项、格式和 Clippy、WASM 构建及 Node 的 Worker 回归。Chrome 隔离页另用真实 Worker，按访客适配器的配置方式分别启动 pc 和 tempo，测试 5 PPS、9 行已到期、暂存 I、右侧四行井，两者均握手并建议竖 I 收尾。没有连接站内房间，站内数据供给和实际节奏尚未校准。
