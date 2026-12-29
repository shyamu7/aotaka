# 在 Jstris 本地规则下提高每块攻击

`spin` 优先找第六、七块能做的 T 双消，常规搜索负责中盘、捐赠、反击和挖掘。`tdpc` 使用同一套中盘策略，空盘先试蜂蜜杯、迷走炮，争取第 20 块全消，再走 DPC。用[旋消图鉴](jstris-patterns.md)逐手看同一供块，用 [S1 实战资料](tetrio-s1-players.md)核对选手样本与打法来源。

两种策略都使用[本地规则](../crates/games/jstris/src/rules.rs)。全消固定 10 行，B2B 和 REN 由真实消行结算。每次消行均可挡涨，来袭延迟 500 ms。2 PPS 下一次锁块就可能上涨，5 PPS 要到第三次。S1 的 B2B 连锁、Combo 倍率、SRS+ 和垃圾机制与这里有差异，未移植 S1 的分数。

## 对手是否相同

[历史记录](m2.md)中站内显示 `Cold Clear 2020-05-05+jstris4`，本地为 [Cold Clear 279edd7](https://github.com/MinusKelvin/cold-clear/tree/279edd7c3177ff8077f6a930193397814b281f27) 的 `cc-tbp`，握手显示 `Cold Clear 2020-05-05`。可以确认同系列。站内后缀、补丁、权重、时间片、线程和后台预搜无法凭版本名对齐。五小时测试时独立访客页面触发站点验证。之后在已连接的 Chrome 访客房间验证了出招，未核实站内 CC 的构建参数。历史单局 APM 不作为本地标杆。

本机参考文件的 SHA-256 为 `6703bd209634c634e32743191ea98c9812be73b725475727ad8775b57f7421ec`。新编译产物的散列可能不同。计时对局双方使用相同预览、Hold 和可推断的袋余量。按 [TBP 约定](https://github.com/tetris-bot-protocol/tbp-spec/blob/31a589f4d1b53e4ce24c9fcc052865407d849457/text/0001-randomizer.md#L32-L51)在初次及垃圾重同步时发预览之后的无序余袋，按固定枚举顺序传输。参见 [CC1 接收端](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/tbp/src/lib.rs#L25-L74)。旧版未传余袋的战绩不能直接拼入，比较脚本会检查握手。标准 TBP 计时对局不提供额外的对手快照或垃圾表。

## 哪些机制值得借鉴

| 参考实现 | 源码中的条件 | 本地选择及验证 |
| --- | --- | --- |
| [Cold Clear 1](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L228-L297) | 标准评价同时看 T 的消耗、收益和残形。[空中槽](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L496-L520)允许中心更深 | 低压识别悬空双消，另测堵塞入口。单消可为第二颗 T 修形 |
| [Cold Clear 2](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L131-L178) | Freestyle 将单消也纳入 T 的机会成本，区分全消和普通消行 | 主要指标只算 TSD、TST，另报含 TSS 的比例、Mini 和全消前的 T。不会为一个槽重复移除多层 |
| [Lemon Tea](https://github.com/citrus610/lemon-tea/blob/fb70e735dfcab727d5ff1862ce4e02c3afc57a4a/bot/eval.cpp#L18-L47) | 投影保留至少两行的机会，[动作评价](https://github.com/citrus610/lemon-tea/blob/fb70e735dfcab727d5ff1862ce4e02c3afc57a4a/bot/eval.cpp#L154-L175)还使用连击和堆高 | 分开计实际攻击、解井和后续潜力，危险时仍考虑普通单消挡涨 |
| [Nana](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L319-L358) | 识别可利用的形状，[结合 T 的距离](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L466-L476) | Hold 与下一块同时为 T 时，交换无法推迟使用。分开统计这类冲突和一般浪费 |
| [MisaMino](https://github.com/jezevec10/MisaMinoBot/blob/254d55534d87c22d878acb8898f5c7c7b87ac378/tetris_ai/tetris_ai.cpp#L235-L265) | 横向空间影响可插入洞的评价，[模式](https://github.com/jezevec10/MisaMinoBot/blob/254d55534d87c22d878acb8898f5c7c7b87ac378/tetris_ai/Bot.cpp#L232-L261)会影响做 T 的偏好 | 对照横移补洞、第二个深井及 I 到达时间。用逐格裁判检查 J、L、S、Z、I 的翻入 |
| [sfinder-cpp](https://github.com/knewjade/sfinder-cpp/blob/827a56d0cdbf8a5787edba82095ee430ff5fe254/src/finder/perfect.cpp#L10-L106) | [旋消偏好](https://github.com/knewjade/sfinder-cpp/blob/827a56d0cdbf8a5787edba82095ee430ff5fe254/src/finder/perfect.cpp#L373-L403)影响全消解的排序 | 有全消机会时尝试在清空前先做 TSD、TSS 或多消，最后仍允许普通解。按实际结算核对收益 |

[PC 调度对照](jstris-tempo.md)中的两种常见办法有不同的触发条件。CC1 的 PC Loop 默认关闭，原生版启用后与主搜索共享 Rayon 池。可 Hold 时需要合计 11 块，超出这里的预览。Zetris 可另发 PerfectClear 请求，安全性变化或来不及时能中止并用 Misa 的结果。本轮两种策略都在当前手同步求解，受节点预算和原生截止时间限制。同一手加宽时复用已证前缀，下一手重新验证。常规束搜索仍可选保命、续连或更早送出。没有给全消额外的后台线程。若改为并发，需在固定总线程数下复测超时、废弃请求和净送出。

[明治大学的 GPW 2025 论文](https://int.cs.meiji.ac.jp/wp-content/uploads/2025/12/GPW2025_CameraReady.pdf)在表 3、图 5 和图 6 分别考察井的位置、完成形与完成前一两手的形状。其消融实验显示，仅去掉 TSD 前置形也会降低旋消效率。本地用两侧支点、缺格数和可能加顶的位置给尚未完成的低盘加分。近井的判断和最终 SRS 可达性分开测试，论文中的权重没有直接照搬。

[zxcl 的 TBP 入口](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L224-L325)从空盘切入纯 PC 循环，在循环内根据新揭示的块计算后续选择。其[四行投影过滤器](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/proj.rs#L1-L17)用多个小表排除不可能状态。[作者说明](https://github.com/muse918/zxcl-pc-jstris-tbp/tree/a4964a36a7cc5b1a54d83c080097b487c880fe48#readme)要求首手当前块加六预览，离开循环会放弃，建议回合制。这里需要在五预览、垃圾和截止时间下继续对战，因此只借鉴先排除不可行形状的思路。

## 引擎与搜索

- [定式求解](../crates/games/jstris/src/search/setups.rs)保存目标格子和条件。对每一步枚举可到达落点与 Hold 选择，再由首层路径生成器找实际按键。未消行的搭建阶段按剩余连通分量是否为四的倍数剪枝。[PC 收尾](../crates/games/jstris/src/search/pc.rs)用固定分隔列和奇偶列平衡剪枝。中间可以消行的局面不能套用未消行阶段的连通性判据。
- 袋余量由 [Supply](../crates/games/jstris/src/supply.rs) 在揭示新预览时维护。只使用当前块、五预览、Hold 和可推断余袋。余一块时类型确定。空 Hold 接 DPC、余两块未知时，两种顺序都必须找到相同首手。没有余袋信息时只允许可见块独立证明的六块双消。开局阶段根据实盘重建，不依赖对局开始时间或重同步次数。
- [捐赠](../crates/games/jstris/src/search/spin.rs)先查连续四行是否同洞，再找一到两次 TSD 后用竖 I 收井的实际路径。正在高连、高盘或存在来袭时优先交给常规搜索。地形投影只影响排序，实际攻击、抵消、涨行和胜负仍由裁判算。
- [图缓存](../crates/games/jstris/src/search/graph.rs)区分剩余 T 数和已经上涨的高度。相同表面下，一条路线可能抵消了垃圾，另一条已经吃进垃圾。后者需要抬高出生碰撞检查，也不能给表面清空计 PC。[束搜索](../crates/games/jstris/src/search.rs)判重同样保留这项差别。未知垃圾洞位不作为可走的落点。
- [每手攻防](../crates/games/jstris/src/search/tactics.rs)区分已知垃圾、对手预测和实际送出。预测只能影响风险和路线排序，不会凭空产生可抵消的垃圾。根据对局 PPS 和 FIFO 更新预测包的可抵消窗口。
- 只用公开的包大小和先后顺序跟踪最大一包还剩几行。一包四行可以形成一口井，两个两行包可能有不同洞位。低盘且有余量时会考虑保留完整井，危险时提高实际抵消的价值。地形评价对两侧都高的洞、只露一侧的洞、可从两列宽一侧滑入的洞分别计价，也评估第二个深井对 I 的竞争。
- [逐格验证](../crates/games/jstris/src/moves/tests.rs)覆盖 Fin、Neo 和相同四格不同末转的分类，比较首手路径与后续落点。仅在开发样本试过社区 180° 表，1,283 个局面新增 9 个落点，其中 5 个消行，未增加全尺寸 T 旋。缺少站点判定和 TBP 兼容证据，正式走法仍只用顺逆 90°。

## 定式与攻防回归

首袋逐一检查 5,040 种排列，按第一手选择归类。Spin 有 3,060 种六块双消、380 种 TKI、280 种其他七块双消、1,096 种 SDPC 单消、108 种 MKO、92 + 24 种 PCO。Tdpc 有 2,688 种蜂蜜杯插入变体、616 种普通蜂蜜杯、1,736 种迷走炮。这是无干扰的起步覆盖率，后续的垃圾和对手预测可以随时改变路线。

种子 313003 的 Tdpc 在无来袭时于第 14、15、20、28、33、35 块依次做出 TST、TSD、PC、TSD、TSD、PC。前 35 块共 40 行。两次 PC 各给 10 行，第 28 块和第 33 块合计 9 行。T 在两次全消间还有一次旋消机会。

[地形试题](../crates/games/jstris/src/search/spin/tests.rs)使用原盘和镜像，各换 12 组后缀。每手只揭示当前观察，独立重放按键并判定。判据随题目不同，例如 SJ、LS 要求两次 TSD 后接四消，累计至少 14 行。单消修形题先用教程路线重放得 7 行，另测同一初盘和供块下双 TSD 得 9 行。ICLY 题单独检查转入第二次攻击的可行性，未将人工补块归入选手录像。[Kazu 题](tetrio-s1-players.md#kazu-在高位先消一行)再比较无干扰和次手 6 行到期两种局面，验证连续消行挡涨和延后做 T 双的取舍。

## 五小时实验版结果

单线程，7-bag，当前块加五预览。开发样本按种子换边，两边各用自己的策略预算。总攻击与净送出按落块汇总，T 双或三以实际锁定的 T 为分母。胜负平从 Spin 看。

| 对手 | PPS | 种子 | 胜负平 | APP | 对手 APP | 净送出/块 | 对手净送出/块 | T 双或三 | 对手 T 双或三 |
| --- | ---: | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Power | 2 | 359200–359219 | 12/5/23 | 0.9955 | 0.9713 | 0.7886 | 0.6701 | 52.1% | 39.1% |
| Power | 5 | 359500–359519 | 2/0/38 | 0.9329 | 0.9128 | 0.6743 | 0.5486 | 61.9% | 49.3% |
| 本机 CC1 | 2 | 424000–424005 | 10/1/1 | 0.9614 | 0.7910 | 0.7445 | 0.6099 | 58.8% | 34.5% |

CC1 只做计时兼容检查，双方各 25 ms。测试期间另有计算，Spin 的 1,397 手中有 9.23% 超时。没有弃权或程序错误。软预算不能保证每手耗时相等，这 6 对不足以判定长期胜率。92 局均经 replay 重放。TETR.IO S1 的攻击标签不与本地数据相加。

另测 Tdpc 单人种子 423000–423127，每局 350 块。44,800 块共 45,345 攻，1.0122 APP，2,444 次 PC，TSD 2,453 次、TST 1,238 次，6,397 颗 T 中两者占 57.7%。每局从空盘开始，没有垃圾干扰。对战尚未稳定达到 1 APP。

匿名样本中预留的 2,190 题统一束宽 96，每题六手。用 T 双开井再把下次消行打成同列 I 四消，Power 为 539 题，Spin 为 789 题。至少一次 T 双分别为 1,452 和 1,635 题，总攻击为 18,186 和 18,537。指定图形回归另算，15 种各 24 题，Spin 为 358/360。有两题没有按 IJ 题指定的四手顺序打出双消和四消，原盘实走在第五手全消，六手攻击从指定路线的 9 增至 17。正式报告保留这两题为未达标。

## 浏览器并行满档

此项在五小时版之后加入。访客脚本选择「T 槽攻防 · 并行满档」，保持 2 PPS，正常的垃圾表和对手预览仍随每次建议更新。只在当前标签页生效。站内 ColdClear 的内部搜索设置不受此项控制。

- 协调 Worker 先做束宽 256 的全盘搜索，每个子 Worker 负责一部分首手，后续层允许所有合法选择。按浏览器报告的硬件并发数预留两个线程，子 Worker 上限为 6。每个分区从 256 逐步加宽到最多 2048，只有全部分区都回报的轮次才能参与比较。优先采用最宽完整轮，在相同推演条件下与全盘候选比较深度和分数。面板分开显示分区宽度与最终采用的宽度。
- 2 PPS 每手以 430 ms 为初始预算，3 PPS 对应 333 ms 周期、286 ms 初始预算。周期短于 333 ms 时回退单线程。每十个请求间隔评估一次，落后目标超过 2.5% 时减少 70 ms，恢复到目标的 1% 内时增加 35 ms。同步计算与浏览器调度可能超时。站点重同步会影响逐块消息，面板上的请求间隔只反映调用节奏。以站内结算为准。
- Hold 非空、没有来袭且安全余量足够时，若余袋未知，对七种来块等权估计下一手。此估计不能证明某一块必然出现。不会用于推断袋边界或执行定式。已证明的定式可以直接出招。子 Worker 不可用时保留单线程路径。
- 实机观测到六个分区各完成 1536 宽，某一手耗时 398 ms，同一窗口十次请求平均间隔 501 ms。这是浏览器功能验证，尚无新版与旧版的配对胜率结论。可运行 `python3 -B browser/build.py`、`node browser/test-worker.cjs` 及 `cargo test --offline --locked --release --lib spin_workers` 复查。

## 复现入口

从仓库根目录运行。对手构建见 [M2](m2.md)。每次换一个空输出目录。计时对战会受机器负载影响，已录动作可用 `replay` 逐手复验。

```sh
cargo build --release --locked
cargo test --release --locked -p tetrisbot-jstris --lib first_bags -- --ignored --nocapture
cargo test --release --locked -p tetrisbot-jstris --lib all_carries -- --ignored --nocapture
cargo test --release --locked -p tetrisbot-jstris --lib setup_benchmark -- --ignored --nocapture
python3 -B browser/patterns.py
python3 -B browser/watch.py --style spin --pps 2
```

`lab` 使用各策略自身的固定搜索量，比较的是整套策略。等宽局面可用 `scripts/app_windows.py`。外部对战使用 `--budget-ms`，每个种子交换供给，一对两局。弃权或程序错误单列。T 的分母是实际锁定的 T，主指标分子为全尺寸 TSD 加 TST。按所有有效落块汇总 APP、净送出，避免一局短爆发和一局长对战获得相同权重。
