# 需要区分的 11 组问题

表中每个编号只归入一组。编号指向上游，已有行为指向本地实现，展开[交互清单](index.html)可以查看完整的上游位置和本地证据。缺失指未找到对应实现，不代表该机制适合直接移植。

## 1　搜索状态与跨手复用

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [SOLD-02](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src/state_key.rs#L29) | 完整局面键、当前块键、含暂存键 | 部分 | [配置版用赛季、列、可见队列、Hold 标识落点观察，同一请求加宽时可复用根落点。](../../../crates/engine/src/turn.rs#L65) | 没有上游完整局面、当前块、可用 Hold 三种独立键。当前键省略时钟、连击和分包，不能作为跨手搜索缓存键。 |
| [CC2-03](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/data.rs#L12) | 余袋、保留块和连击状态归一 | 部分 | [本地跟踪余袋并显式处理空 Hold 多消耗一个预览。Jstris TBP 将连击截到 12，两季各自保留规则值。](../../../crates/core/src/supply.rs#L42) | 未采用 CC2 空 Hold 预取首枚为 reserve、逆推袋状态及 combo 上限 255 的统一图键。 |
| [CC-07](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/dag.rs#L687) | 按代合并与实走换根 | 部分 | [Jstris 独立 Planner 在新手交换两张分支缓存，命中时取回旧边。配置版同手加宽复用根。](../../../crates/games/jstris/src/search/live.rs#L450) | 没有多代 DAG 按实际落子晋升根并跨手保留子图、父链和回传值。 |
| [CC2-09](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/map.rs#L15) | 分片并发状态表 | 缺失 | [Jstris 独立图由协调者管理映射，工作线程填充不可变分支。两季支持并行批处理。](../../../crates/games/jstris/src/search/graph.rs#L1) | 未实现按状态哈希分片、读写锁保护的并发图表与跨父更新。 |
| [KASUGAI-10](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L759) | 按等价键择优截断中间层 | 部分 | [Jstris 用状态、涨行、首手、战术及井位区分等价分支后限宽，两季为部分战术补位去重。](../../../crates/engine/src/beam.rs#L58) | Jstris 刻意保留不同首手，两季未对全部中间层统一按等价局面择优。 |
| [CLYS-10](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/layer.cpp#L20) | 在线置换表与有界堆 | 部分 | [有层内择优和限宽，Jstris 在截断阶段处理等价状态。](../../../crates/games/jstris/src/search/configured.rs#L855) | 没有把 clys 的累计动作分拒绝表与在线堆组合接入生成阶段。 |
| [SOLD-12](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/s2_search.rs#L149) | 共享节点的根工作量归因 | 缺失 | [根动作按输入路径累计访问量。](../../../crates/games/tetrio/src/planner/control/dispatch.rs#L25) | 没有共享状态图中的跨根可达集合、共享计数及唯一归属规则，访问统计不能替代节点去重归因。 |

## 2　未知队列与多束

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC-08](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/tbp/src/lib.rs#L55) | 未知块分层与揭示 | 部分 | [独立 Jstris 深度六且满足 Hold、余袋等条件时可按下一次揭示求期望。配置版有全消下一枚概率估计。](../../../crates/games/jstris/src/search.rs#L295) | 没有通用未知层、揭示后保留命中分支并重算祖先的搜索图。 |
| [CC2-08](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L52) | 按余袋共享落点并计算叶端风险 | 部分 | [独立 Jstris 在满足条件时对下一枚可能揭示的后续评价求平均。](../../../crates/games/jstris/src/search.rs#L207) | 未在配置主搜索为余袋和 reserve 各块共建落点集、按死亡分支惩罚做通用多层风险回传。 |
| [KASUGAI-09](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L198) | 按可能揭示块预先计算多份答案 | 缺失 | [短程全消可对下一次揭示累计命中率，新预览可进入后续请求。](../../../crates/engine/src/odds.rs#L22) | 没有针对每个可能揭示块提前保存不同最佳方案并在揭示时切换。 |
| [KASUGAI-12](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/bot/src/main.rs#L68) | 预览更新后保留旧解的覆盖门槛 | 缺失 | [同一观察可复用已有建议，变更预览会更新状态。](../../../crates/games/jstris/src/configured.rs#L182) | 无保留旧答案至新轮束宽达到覆盖门槛后再替换的策略。 |
| [CLYS-07](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/beam.h#L11) | 多未来队列的蒙特卡洛束搜索 | 缺失 | [主束受预览约束，全消可选择估计下一次揭示。](../../../crates/engine/src/preview.rs#L5) | 没有从余袋生成多个未来队列并并行或轮流推进各自的束。 |
| [CLYS-08](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/beam.cpp#L71) | 多束存活后代归票到根动作 | 部分 | [已按首手累计展开或保留后代，可参与选招。](../../../crates/games/jstris/src/search/configured/decision.rs#L54) | 没有跨未来束投票，单祖先不会折算成多束满宽票数，两端计数口径也不同。 |
| [CLYS-09](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/beam.cpp#L15) | 空 Hold 抽取与同块去重 | 部分 | [空 Hold 可抽下一块，常规搜索对已持有的相同块种去重。](../../../crates/games/jstris/src/search/simulation.rs#L44) | 两季保留空 Hold 跨袋同种时不同的耗块与时间状态，不能一律合并。 |
| [CLYS-14](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/ai.cpp#L127) | 访问次数排序后的中央安全过滤 | 部分 | [可选 visits 模式考虑中央四列、来袭和全险回退。](../../../crates/engine/src/decision.rs#L189) | 本机用结算后涨行和待涨估险，票数来自束搜索。上游按攻击及消行扣减高度，TBP 传入垃圾量为零。 |

## 3　异步交付与取消

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC-02](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/desktop.rs#L60) | 异步请求与轮询、阻塞两种交付 | 部分 | [Jstris 非配置版 tbp --ponder 可后台提交并读取最新答案，桌面逐行应答，网页消息交付。](../../../crates/games/jstris/src/tbp/ponder.rs#L120) | 配置版没有按请求轮询 Waiting、Dead 或阻塞取同一建议的双接口。 |
| [CC-10](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/lib.rs#L78) | 后台工作上下限 | 部分 | [Jstris 独立预思考按时限停止，配置版三规则有每手整层预扣和截止时间。](../../../crates/games/jstris/src/tbp/ponder.rs#L123) | 缺少常驻图的最小思考量交付门槛和最大驻留节点双阈值。 |
| [CC2-10](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/sync.rs#L61) | 节点达限阻塞与实走唤醒 | 缺失 | [本地预算不足时停止当前轮次，Jstris 非配置版能取消并提交新预思考。](../../../crates/engine/src/turn.rs#L190) | 没有达到节点上限后保留后台任务阻塞、由实走和补块唤醒继续扩展的机制。 |
| [KASUGAI-01](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/arena/src/agent.rs#L41) | 内置与外部选手共用事件接口 | 部分 | [Jstris 内置和外部共享同一裁判，S2 可在同一时钟注入出招函数，配置席位有实走确认。](../../../crates/games/jstris/src/arena/controller.rs#L55) | 内外席位仍用不同的适配分支，没有统一的 start、更新、途中改手和后台能力事件契约。 |
| [KASUGAI-02](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/arena/src/agent.rs#L48) | 迟到预览与落下途中改手 | 部分 | [Jstris TBP 接受后补 new_piece 并更新供给状态。](../../../crates/games/jstris/src/tbp.rs#L676) | 未看到双席模拟延迟揭示后在软降途中重新决定 Hold，两季按出生时刻发出整条指令。 |
| [KASUGAI-13](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/bot/src/main.rs#L355) | 按代取消、倍增束宽并发布快照 | 部分 | [配置版有倍增宽度和完整搜索结果交付，独立 Jstris ponder 另有代号取消。](../../../crates/engine/src/turn.rs#L162) | 未在同一配置搜索中实现后台持续扩宽、按代取消和异步快照发布。 |
| [ZETRIS-05](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L517) | 常规搜索和全消求解分别取消 | 缺失 | [有单次截止时间与独立的旧 Worker 思考入口。](../../../crates/engine/src/resources.rs#L305) | 没有配置版常规搜索和 PC 求解各自的任务、取消及保留缓冲解策略。 |
| [ZETRIS-06](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L574) | 局面失配后的 RushTime 限时重搜 | 缺失 | [新观察可重算，超时有保底动作。](../../../crates/games/jstris/src/configured.rs#L182) | 没有纠偏失败后的单独 RushTime 窗口和针对旧目标的二次限时重搜。 |
| [X-ZETRIS-03](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L825) | 分离主搜索与 PC 的并发预算 | 缺失 | [本机能设置两季主搜索并发数。](../../../src/config/mod.rs#L378) | 上游可在运行中单独更新 PC 求解线程数。本地没有独立 PC 线程预算与动态入口。 |

## 4　树策略与预算

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC-09](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/dag.rs#L218) | 叶节点加权抽样 | 缺失 | [独立 Jstris tree 根据均值和访问探索项选边，常规束按排名截断。](../../../crates/games/jstris/src/search/tree.rs#L177) | 未实现相对当前最差合法评价和排名赋权、随机抽取非死亡叶的 CC 选择器。 |
| [CC2-07](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/dag/known.rs#L74) | 已知及推测层按排名采样 | 缺失 | [常规束保持排序与截断，独立 tree 按访问置信度探索。](../../../crates/engine/src/beam.rs#L58) | 缺已知层和推测层共用的按探索系数变换随机数再按排名抽样机制。 |
| [NANA-05](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/UCT.hpp#L32) | 排序先验驱动的 PUCT | 缺失 | [独立 Jstris 树使用对数 UCT，配置主线用束搜索。](../../../crates/games/jstris/src/search/tree.rs#L177) | 未见基于候选排名先验的 PUCT 优先级或调度。 |
| [NANA-06](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Search.cpp#L97) | 按节点归属调度并行树搜索 | 缺失 | [两季并行展开父组，独立 Jstris 另有后台作业。](../../../crates/games/tetrio/src/planner.rs#L355) | 没有节点归属线程、选择回传消息与工作负载迁移。 |
| [NANA-07](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Search.cpp#L52) | 按模拟次数主动结束 | 缺失 | [可在下一层前按父节点额度截断束搜索。](../../../crates/engine/src/turn.rs#L190) | 按父节点计费，未见按蒙特卡洛模拟次数自停并按 TBP thinks 交付的回路。 |
| [SOLD-11](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/s2-nn-selfplay/src/search.rs#L278) | 合法动作先验与多叶并发访问 | 缺失 | [本地搜索为分层束搜索，按保留后代统计根动作。](../../../crates/games/tetrio/src/planner.rs#L319) | 没有基于合法动作先验、在途访问和待答叶队列的 PUCT 并发调度。可分离的搜索机制单计，网络部分按 SOLD-16 排除。 |
| [SOLD-13](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/s2_transport.rs#L5) | 搜索扩展前的容量核算与提交 | 部分 | [可在分发前整层预扣父节点，保留已完成层，避免中断的宽轮次覆盖较深结果。](../../../crates/engine/src/turn.rs#L190) | 上游的节点、边、单批动作及常驻内存联合预检与图提交未接入。路径恢复的快照限额不适用于主搜索。 |
| [SOLD-14](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/bot/freestyle.rs#L260) | 逐批并行计算与按序消费 | 部分 | [配置版 S1／S2 分批并行展开并按父序消费，等分排序稳定，有跨线程对照。](../../../crates/games/tetrio/src/planner.rs#L352) | 本地每组等待并行结果齐备后合并，上游支持首段就绪时按序消费并与后续生产重叠。 |
| [SOLD-15](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/f14_compat/transport.rs#L347) | 区分精确选择次数与限时上限 | 部分 | [区分墙钟截止与父节点上限，候选采集拒绝非零时间预算。](../../../crates/engine/src/turn.rs#L54) | 固定工作模式也可提前停止，没有精确达到指定 selection 次数的契约和限时模式的最少一次检查。 |

## 5　PC 循环与投影

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC-14](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/lib.rs#L79) | 长预览 PcLoop 的异步切换与取消 | 缺失 | [本地有同步短解和可选余步复用。](../../../crates/engine/src/resources.rs#L219) | 没有空场长预览触发的 PcLoop 异步切入、独立任务取消与回退。上游 Hold 开启需至少 11 枚含 Hold，本地可见权限不足。 |
| [KASUGAI-16](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/pco.rs#L321) | 从 PCO 首手估算未知余袋的成功率 | 部分 | [非空低盘汇总同首手对下一枚公开可推断揭示的 PCF 几何命中率。](../../../crates/engine/src/odds.rs#L22) | 只适用 1 至 4 枚可见块和最多一步未知揭示，没有完整 PCO 开局的多步延续抽样与实走成功率。 |
| [ZXCL-01](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/lib.rs#L59) | 嵌入表与外部表两种 WASM 初始化 | 缺失 | [离线可读原表，内建定式用另一格式。](../../../tools/lab/projection.py#L32) | WASM 不接受 zxcl 的双模式初始化。固定版本未确认表的再分发许可。 |
| [ZXCL-02](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L107) | 四行横向反序压缩表示 | 缺失 | [PCF 以 10y+x 构造最多六行的位板。](../../../crates/engine/src/resources.rs#L211) | 未实现 zxcl 底四行反列序键，直接混用会定位错误。 |
| [ZXCL-03](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/movegen.rs#L106) | 四行 PC 图与实际半转权限 | 部分 | [Jstris 按本地旋转表生成并复核半转。](../../../crates/games/jstris/src/moves/frontier.rs#L121) | 未构建 zxcl 四行全消图，不能据本地半转存在推定图的边集相同。 |
| [ZXCL-05](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L226) | 连续 PC 边界状态与终点剪枝 | 缺失 | [可复用有限全消路线的尾部。](../../../crates/engine/src/resources.rs#L211) | 没有从空场循环边界构建终点可达子图并跨轮回传价值。 |
| [ZXCL-06](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs#L78) | 按层稠密索引与量化最大值回传 | 缺失 | [现有主束滚动保留两层，PCF 独立生成路线。](../../../crates/engine/src/beam.rs#L33) | 没有按稠密层索引使用量化向量做图上最大值回传。 |
| [ZXCL-07](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L226) | 空场循环边界与可见队列门槛 | 缺失 | [本地 PCF 从非空低场开始，受可见深度约束。](../../../crates/engine/src/resources.rs#L218) | 未接入空场循环门槛。空 Hold 时当前块加五预览不够上游七枚输入，不能补读隐藏块。 |
| [ZXCL-08](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L429) | 投影过滤与下一轮全消边界价值 | 部分 | [离线工具直接运行上游投影与边界价值探针。](../../../tools/lab/projection.py#L49) | 主搜索不消费这两张投影表和值表，未取得跨轮选招能力。 |
| [ZXCL-09](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L269) | 逐步揭示与同一首手跨补全取均值 | 部分 | [同一首手可按下一枚合法揭示计几何命中率，实走后再推进。](../../../crates/engine/src/odds.rs#L22) | 没有多次揭示的补全均值及跨轮价值，几何命中不保证执行。 |
| [ZETRIS-08](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L653) | 当前 PC 余步缓存与未来 PC 后台预解 | 部分 | [pc_reuse 可在确认后续用剩余 PC 目标，检查锁序、盘面、供给。](../../../crates/engine/src/strategy.rs#L289) | 没有当前轮与未来轮两路后台解和跨轮预解缓冲。默认关闭。 |
| [X-ZXCL-03](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs#L196) | 按剩余集合合并不同揭示顺序 | 缺失 | [本地按下一枚揭示计算几何命中，不保留隐式全消子图。](../../../crates/engine/src/odds.rs#L22) | 上游用盘面、深度、Hold 与余袋掩码组成紧凑键，合并不同揭示次序。区别于值向量量化。 |

## 6　定式与战术兑现

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC-17](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/opening-book/book-builder/src/main.rs#L97) | 多页重排、PC 终点展开和价值回传 | 部分 | [按原页构建候选，可用 strategy.book_depth 对有限后续的可构筑性重新排序。](../../../crates/engine/build.rs#L87) | 没有完整枚举多页合法排列、从终点展开全消并向所有可达父局面回传书值。 |
| [KASUGAI-19](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/opening.rs#L723) | 按可构筑率挑选及重新挑选 TD | 部分 | [依可见后缀可继续或完图的数量和进度排序，后续请求会重查。](../../../crates/engine/src/resources/ranking.rs#L89) | 未按未知袋样本估算 TD 构筑率并执行上游开局状态机的重选。 |
| [KASUGAI-20](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/opening.rs#L389) | 受击跟图、续图缩窄及出图转全消 | 部分 | [按当前盘和实走延续定式，Jstris 确认后可延续 PC 相关状态。](../../../crates/games/jstris/src/configured.rs#L276) | Jstris 涨行会清除跟图，不具备受击平移后续图、收窄变式并按模板跳转全消的完整流程。 |
| [KASUGAI-22](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/shape.rs#L711) | 四宽井内 TSD 捐献与提前开火惩罚 | 部分 | [对井内已兑现 TSD 且保持通道的路线计分，也可惩罚无压力提前开火。](../../../crates/engine/src/strategy.rs#L220) | 未建上游专门的静态捐献构型估计，提前开火条件也不同。 |
| [KASUGAI-28](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/aim.rs#L85) | 从最优计划解释意图与续连目标 | 部分 | [按已发布路线标注意图，并区分计划连消和已检查分支最长连消。](../../../crates/engine/src/debug.rs#L6) | 无额外下挖续连求解或井形目标重估，受已完成深度及筛选范围限制。 |
| [SOLD-17](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/f14_compat/select.rs#L2444) | 特定旋消后以可兑现 TSD 识别 B2B 过渡 | 部分 | [可对同一搜索分支中 Mini 消行或完整旋单消后，下一手实际接成 TSD 且续 B2B 的路线加分。](../../../crates/games/tetrio/src/planner/strategy.rs#L50) | 本地在下一手兑现后记分，未在首手对所有可用下一手做独立 TSD 见证搜索和互斥分类。 |
| [CLYS-13](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/gaze.cpp#L6) | 主动接垃圾前的反击条件检查 | 部分 | [可评价接垃圾后下一手确实完成的 TSD 或四消。](../../../crates/engine/src/strategy.rs#L216) | 缺少主动接入前对 PC、中央高度、T 槽和 I 井的联合判断。上游也仅确认辅助函数。 |
| [X-KASUGAI-01](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/arena/src/bin/c4w_audit.rs#L142) | 四宽兑现率与可避免断连审计 | 缺失 | [现有逐手井形和连击汇总可用于回看。](../../../tools/lab/training.py#L61) | 未对四宽每次蓄井到断连逐段复查可用块合法续消，无法区分主动断连和无路断连。 |
| [X-KASUGAI-02](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/examples/td_gen.rs#L3) | 离线自动生成并按袋序覆盖筛选 TD 续图 | 缺失 | [可导入指定 TD 文件并按可见后缀排序。](../../../crates/engine/build.rs#L156) | 上游 td_gen 可枚举第三袋 5040 种次序，生成 TSD 到全消的续图，还能比较不同底座覆盖。没有将生成器或 td_generated.json 接入本地资源流程。 |

## 7　评价与敌情

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC2-13](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L119) | PC 奖励与普通消行收益的互斥开关 | 部分 | [pc_exclusive 可在 PC 时抑制若干附加连击、B2B 等策略项，Jstris 另对部分基础奖励生效。](../../../crates/games/jstris/src/search/configured.rs#L522) | 没有覆盖全部普通清行奖励。Jstris 仍计原始攻击，四消修正无论开关都排除 PC。两季保持按实际送出与抵消估值。 |
| [KASUGAI-14](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/eval.rs#L1575) | 对战局势驱动攻防计分 | 部分 | [按己方高危耗时、来袭抵消、敌方危险高度与净送出加权。](../../../crates/engine/src/scoring.rs#L191) | 侧重本次可见信息，未逐项复现上游 battle_value 的累计量、分包及致死判断。 |
| [NANA-09](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Config.hpp#L76) | 基于隐藏对手状态的应对价值 | 部分 | [以可见信息更新攻击概率，按攻防动作变化加分，另有离线八态拟合。](../../../crates/engine/src/decision/model.rs#L62) | 在线使用手写概率更新，未将离线 IOHMM 后验和采样接入搜索节点。 |
| [NANA-10](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L478) | 敌方特征门控与动作权重调整 | 部分 | [敌方压力与危险门控改变根动作的抵消、降高和送出偏好。](../../../crates/engine/src/decision/model.rs#L80) | 未把条件方向向量应用于整个搜索评价，也无上游方向变化停搜重启机制。 |
| [X-SOLD-01](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-surge-release-spike-evaluator.mjs#L27) | 同一落点下的 Surge 防守与进攻增量归因 | 缺失 | [本机记录 Surge 原始释放量，并对总送出与抵消计分。](../../../crates/games/tetrio/src/attack.rs#L61) | 上游保持同落点、连击、队列与时钟，只清零源 B2B 重算，分解释放带来的抵消增量与净送出增量。本机未做双结算归因。 |
| [X-SOLD-02](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-ren-quad-tsd-spike-evaluator.mjs#L20) | 四消和 TSD 的连击净增量归因 | 缺失 | [本机按真实 combo 算伤害，附加分按续连档位配置。](../../../crates/games/tetrio/src/attack.rs#L78) | 上游只清零源 combo 重放相同动作，比较抵消加送出的增量，仅对续连且增量为正的四消或 TSD 计入。本机没有该反事实评分。 |
| [X-SOLD-03](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-conversion-qualified-ren-finisher-classification.mjs#L5) | 续连终结与过渡的互斥分类 | 缺失 | [已有续连、B2B 过渡和释放统计，可分别累加手工调整。](../../../crates/engine/src/strategy.rs#L200) | 上游将高 Surge 终结、四消或 TSD 续链、下一手 TSD 过渡、高连或防守、低价值续连按优先级互斥分类。本机缺整套分支选择，不能用单项桥接加分代替。 |
| [X-SOLD-05](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/replay/replay-opponent-screen.mjs#L26) | 按己方决策帧重建对手可见屏幕 | 缺失 | [外部 TTRM 导出双方可视时间线，本机对战有独立的对手观察结构。](../../../tools/replay/session.mjs#L117) | 没有从外部时间线按己方上一次落锁帧截取对手盘面、Hold、最多五枚预览和链状态的专用接口。缺帧时应留空，不能使用决策之后的信息。 |

## 8　执行恢复与协议

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC-03](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/libtetris/src/moves.rs#L29) | 按移动模式选择落点搜索 | 部分 | [Jstris 可选旋转动作集，两季分几何路径和逐帧物理。](../../../crates/games/jstris/src/moves.rs#L230) | 旋转许可及软降速度不能替代上游 ZeroG、ZeroGComplete、TwentyG、HardDropOnly 四种全局落点搜索模式。 |
| [CC2-06](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/movegen.rs#L86) | 按软降格数保留最小代价落点 | 部分 | [Jstris 配置版只对已选首手作二次寻路，在停顿、软降段、操作数之后比较软降格数。两季另按实际耗时。](../../../crates/games/jstris/src/moves/route.rs#L12) | 没有对每个地下规范落点以软降格数为第一目标保留全局最优路径。 |
| [KASUGAI-06](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/core/src/movegen.rs#L6) | 软降途中停顿、段数、操作数词典序 | 部分 | [Jstris 配置版对已选首步按中断、软降段数、操作数、软降距离寻优。](../../../crates/games/jstris/src/moves/route.rs#L12) | 未以此代价枚举全树，时限不足保留原输入，两季依各自路径成本。 |
| [SOLD-05](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/cc2-s2-final-placement-candidates.mjs#L46) | 候选逐条验真与拒绝原因 | 部分 | [S2 外部 TBP 按顺序核验 Hold、格子、旋消与逐帧路径，留下拒绝原因与获选排名。](../../../crates/games/tetrio/src/rival.rs#L208) | 首个可用项即停。没有严格模式下收集整段已验证候选再供比较器使用的接口。 |
| [CLYS-04](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/path.cpp#L61) | 固定目的地的多条件寻路 | 部分 | [Jstris 在首选落点上尝试更容易的路径。](../../../crates/games/jstris/src/moves/route.rs#L30) | 路径代价次序不同，两季按实际帧约束寻路。上游独立寻路模块也不保证每条入口调用。 |
| [ZETRIS-03](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L268) | 垃圾增高后的等价板与坐标补救 | 缺失 | [棋盘变化可触发重同步或清理旧建议。](../../../crates/games/jstris/src/opponent.rs#L81) | 不会剥离底部垃圾判等、平移旧落点再独立寻路。 |
| [ZETRIS-04](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris.TETRIO/TetrioBot.cs#L284) | 执行中从当前姿态恢复输入 | 缺失 | [可从出生姿态回放或改良输入。](../../../crates/games/tetrio/src/planner/simulation.rs#L148) | 未接入执行中任意坐标、朝向和锁定时钟的剩余路径恢复。 |
| [NANA-15](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/tbp.cpp#L546) | 非法建议的局面与根统计诊断 | 部分 | [开启日志后记录外部非法建议、可见局面、有限候选和对手提供的根统计。](../../../crates/games/jstris/src/opponent.rs#L151) | 发生在接收侧，未提供本机出招端对内部根动作集合的同级诊断，外部缺数留空。 |
| [X-CLYS-01](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/ai.cpp#L38) | 先验整批新块再推进供给 | 部分 | [Jstris 补块会检查余袋并在矛盾时降为未知。](../../../crates/core/src/supply.rs#L57) | clys 在推进前验证整批追加块，不合法就拒绝推进。本地仍接收可见块，缺少批量事务式拒绝。 |
| [X-ZXCL-01](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/tbpcoord.rs#L40) | 对称块按坐标集合统一协议朝向 | 部分 | [已有 TBP 四格解析和以实际路径朝向编码。](../../../crates/protocol-tbp/src/lib.rs#L33) | zxcl 输出前将 O 固定朝北、I/S/Z 限北西。本机未强制这一序列化规则。 |
| [X-ZXCL-02](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L147) | 已发块流尾部修复与相位保持 | 部分 | [本地在 start 时用当前预览与显式袋重建，验证余袋。](../../../crates/games/jstris/src/tbp.rs#L626) | zxcl 非空盘重同步对比已发队列尾，冲突仅重建尾部并保留按发块数计算的相位。 |
| [X-SOLD-04](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src/fallback_policy.rs#L55) | 按局面和后续可达机制判定是否允许引擎降级 | 缺失 | [配置暴露能力，超时可退回已有计划或直落。](../../../src/config/mod.rs#L375) | 上游分别评估当前局面确实启用的机制和后续可达机制，区分自动精确、推测、用户指定降级及拒绝。本机缺按局面审查跨引擎降级的逻辑。 |
| [X-CC-04](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/battle/src/controller.rs#L33) | 控制器按落下事件逐键执行并等待 Hold 确认 | 部分 | [两季 Flight 可逐帧推进，Jstris 本地按落锁时刻取整条指令。](../../../crates/games/tetrio/src/physics.rs#L364) | 没有统一接收 PieceHeld 和 PieceFalling、按输入计时器逐键发出的控制器。该差异仅关系到需要逐键交互的宿主。 |

## 9　规则与宿主差异

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC-06](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/battle/src/game.rs#L404) | 单次涨行上限与逐行改洞 | 部分 | [S2 单次涨行上限 8 且拆包保留同洞。Jstris 和 S1 按各自规则结算。](../../../crates/games/tetrio/src/lib.rs#L12) | 三套规则未照搬 CC 的可配上限与每行概率重选洞位，不能直接当成规则缺陷。 |
| [KASUGAI-07](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/core/src/rules.rs#L28) | 全消覆盖与基础攻击叠加方式 | 部分 | [Jstris 全消替代，S1 在连击计算后加全消，S2 独立发包。](../../../crates/games/jstris/src/configured.rs#L14) | 没有上游同一规则内用 perfect_clear_flat 切换保留 B2B 与连击奖励的开关，不能混用。 |
| [KASUGAI-08](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/core/src/rules.rs#L124) | 按抵消与全消改变垃圾飞行时间 | 缺失 | [Jstris 按固定毫秒，S1 与 S2 按赛季处理到达帧。](../../../crates/games/jstris/src/rules.rs#L46) | 无全消加速与发生抵消后额外延迟的组合模型，是否适用于目标规则须另核对。 |
| [NANA-04](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/game/EmulationGame.cpp#L21) | 按回合延迟及可选攻击爬升 | 缺失 | [S1 使用零延迟，两季以帧为基准。](../../../crates/games/tetrio/src/s1.rs#L3) | 没有 S1 按回合调垃圾延迟和可选攻击爬升，不能用 S2 时间模型抵扣。 |
| [SOLD-06](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/ruleset-admission.mjs#L110) | 规则清单校验与操作许可分离 | 部分 | [配置快照区分规则和可用功能，导入工具另检查 S2 版本、选项、事件和操作键。](../../../src/config/mod.rs#L329) | 没有按外部规则清单摘要及逐项语义分类，为各操作分别出具准入和降级结论。 |
| [SOLD-10](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/fixtures/golden/garbage-confirm-arrival.json#L23) | 按包 ID 确认并修正到达帧 | 部分 | [外部 TTRM 会话按 gameid 与 iid 关联确认及发送帧，本地裁判仅处理已知到达帧的包。](../../../tools/replay/vendor/src-js/replay/ttrm-simulator.mjs#L411) | 本地 Duel 未实现按来源和包 ID 找到未确认包并改写到达帧的独立状态转换。 |
| [CLYS-01](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/tbp/main.cpp#L237) | 同一几何落点的多种旋消声明 | 缺失 | [Jstris 宿主能逐个校验外部备选，自身按实际旋消编码。](../../../crates/games/jstris/src/tbp.rs#L159) | 没有为同一落点依次发送三种旋消声明，保留真实判定更适合现有协议。 |
| [CLYS-06](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/tuner/battle.cpp#L216) | 按横移软降与消行动画折算回合 | 缺失 | [Jstris 有 PPS 时钟，两季有逐帧路径。](../../../crates/games/jstris/src/cadence.rs#L28) | 未采用调参场的横移、软降高度、出生及消行动画的合成代价。 |
| [X-CC-01](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/libtetris/src/piece.rs#L514) | 可替换的出生行及初始下落规则 | 缺失 | [本地按规则校验固定出生姿态。](../../../crates/games/jstris/src/moves.rs#L111) | 上游可独立选择 Row19Or20 或 Row21AndFall，并在搜索前用所选规则出生。三套规则不应无条件增加该开关。 |
| [X-CC-02](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/normal.rs#L260) | 全局 Hold 许可与搜索分支裁剪 | 缺失 | [本地按可见队列与 Hold 状态生成可行交换。](../../../crates/games/jstris/src/search/simulation.rs#L44) | 上游 use_hold 可在整局禁用交换并同步改变搜索分支。初始 Hold 为空不代表禁用 Hold，本地配置无此独立能力位。 |
| [X-CLYS-02](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/tuner/battle.cpp#L136) | 后发攻击合包并继承到达时间 | 缺失 | [本地 Jstris 新攻击独立入队，保留各自到达时刻。](../../../crates/games/jstris/src/rules.rs#L43) | clys 调参场可把后发攻击并入已有首包并沿用其倒计时。会改变抵消窗口，不建议直接迁移。 |
| [X-ZETRIS-01](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L452) | 按赛季与旋消范围限制两行 PC | 缺失 | [本地依据填充面积和深度找目标行数。](../../../crates/engine/src/resources.rs#L225) | 上游在 S2 的特定旋消搜索类型下关闭两行 PC 路径。属于求解策略，不能据此修改裁判。 |
| [X-ZETRIS-02](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L621) | 低盘的搜索 B2B 下限 | 缺失 | [本地用实际 B2B 状态结算并传给搜索。](../../../crates/games/tetrio/src/planner/simulation.rs#L72) | 上游低盘占格不超过 25 时能给常规搜索传入至少 1 的 B2B 值。只宜作为启发式对照。 |

## 10　接口与配置

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [CC2-01](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot.rs#L42) | 可切换的搜索模式协议 | 缺失 | [三规则配置将基准策略与后端绑定在席位上，局势切换改变选招偏好。](../../../crates/engine/src/turn.rs#L10) | 没有在实走后由模式返回切换请求并据当前状态重建搜索器的协议。CC2 本版也只定义 Freestyle，不能把它算成多种可运行搜索算法。 |
| [KASUGAI-04](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/bot/src/main.rs#L587) | 兼容 CC2 JSON 的权重载入 | 缺失 | [Jstris 可载入本机权重，S1 和 S2 使用配置项。](../../../src/config/files.rs#L174) | 未见 CC2 freestyle_weights 解包和字段兼容转换，不能直接加载 CC2 权重。 |
| [NANA-01](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/tbp.cpp#L354) | 握手时协商线程与模拟次数 | 缺失 | [本地启动可定工作线程，S2 对手协议传 PPS 和思考毫秒数。](../../../crates/games/jstris/src/tbp.rs#L182) | 未协商 set_threads、set_thinks，线程配置和模拟次数不等价。 |
| [SOLD-01](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src/abi.rs#L28) | 独立调用的单步规则转换接口 | 部分 | [Rust 可独立推进双席同帧结算，或在给定局面重放单手输入。](../../../crates/games/tetrio/src/lib.rs#L248) | 未提供以完整局面和 placement、收包、确认、tick 为输入的统一 JSON／WASM 单步接口。 |
| [CLYS-03](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/tbp/main.cpp#L102) | 进程首次启动时生成默认权重文件 | 缺失 | [已有版本化默认文件和样式继承。](../../../config/default.toml#L1) | 首次启动不会向运行目录自动写出权重。建议保留只读行为。 |
| [ZETRIS-02](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris.TETRIO/Preferences.cs#L27) | 可编辑、可导入导出的样式对象 | 部分 | [样式文件可继承，研究台可覆盖并在局档保存生效值。](../../../web/src/match.ts#L319) | 缺少桌面式样式库导入导出和选中索引持久化，复盘快照不等于可编辑样式。 |

## 11　训练与工程工具

| 编号 | 能力 | 状态 | 已有行为 | 缺口或适用边界 |
|---|---|---|---|---|
| [KASUGAI-26](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/arena/src/bin/az_record.rs#L102) | 候选分布蒸馏与三路价值目标 | 部分 | [导出软化候选分布、胜负、30 手攻击减涨行和顶出目标。](../../../tools/lab/training.py#L89) | 本地标签使用可执行指令索引，按用户范围排除神经网络蒸馏训练。 |
| [SOLD-20](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/s2-nn-selfplay/src/convert.rs#L114) | 根候选合法索引与访问分布 | 部分 | [给有合法路径的根指令分配局部索引，保留 Hold、访问次数和归一化分布，检查实选与未映射项。](../../../crates/games/tetrio/src/planner/control.rs#L585) | 索引基于本地完整路径，访问来自束层保留次数，不等于上游动作空间的树边访问分布。 |
| [CLYS-15](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/tuner/tuner.h#L178) | 对局指标分层及长连击档位 | 部分 | [分席记录实际攻击、抵消、全消以及结束的 6、8、10、12 档连击。](../../../tools/lab/training.py#L61) | 未将胜负、火力和全消逐级比较完全照搬为训练选择器。 |
| [X-NANA-01](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/tuner/health.py#L57) | 调参前的负向对照与灵敏度检查 | 缺失 | [已有固定 TSD 战术护栏和同种子比较。](../../../tools/lab/optimize.py#L131) | 未用刻意劣化的一组参数与基线配对以检出参数未进搜索或目标函数不敏感。 |
| [X-NANA-02](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/tuner/stadium.py#L38) | 调参加权外部对手池 | 缺失 | [可同种子换席，对固定对手或种群候选计分。](../../../tools/lab/optimize.py#L123) | 未见带独立参数与模拟次数的多家外部对手池及按权重分配对局的适应度。 |
| [X-CC-03](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/dag.rs#L222) | 交互式优先分析指定多手路径 | 缺失 | [两季支持从已录动作处分叉或复盘探查，战术可离线强制。](../../../crates/games/tetrio/src/record.rs#L493) | 上游可注入一段指定落点序列，优先沿可匹配前缀扩展分析叶。本地没有让运行中搜索优先分析指定多手的入口。 |
| [X-CC2-01](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/data.rs#L317) | 按目标指令集选择满行压缩实现 | 缺失 | [本地已有逐行移位的可移植压缩。](../../../crates/core/src/lib.rs#L61) | 上游在 x86_64 且启用 BMI2 时对未消行位执行 PEXT，其余平台保留普通路径。当前平台未必适用，不能据此推断性能收益。 |
| [X-CC2-02](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/main.rs#L22) | 可选的搜索内部作用域性能追踪 | 缺失 | [本地记录整手工作量，另有离线落点分组计量。](../../../crates/engine/src/debug.rs#L44) | 上游可在构建启用 puffin_http 后用 --profile 切换细分运行时采样，区分 movegen 和 eval 等作用域。当前未有等价内部分段时间线。 |
| [X-NANA-03](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Util/Affinity.cpp#L214) | 按物理核与 L3 分组布置工作线程 | 缺失 | [本地按并发上限分发父节点。](../../../crates/games/tetrio/src/lib.rs#L312) | Nana 可选 spread，按共享缓存分组分散线程并绑定核心。平台能力、线程数及收益需分别检查。 |
| [X-SOLD-06](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/process-memory-sampler.mjs#L13) | 子进程工作集与峰值内存采样 | 缺失 | [本地有端到端延迟测量和动作恢复快照预算。](../../../scripts/latency.py#L134) | 未记录实际进程工作集。该上游实现仅在 Windows 采样，其他平台返回空值。 |
| [X-ZXCL-04](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bin/sim.rs#L1) | 跨轮 TBP 发块扰动与物理盘面核对 | 部分 | [已有 Worker 重启、输入拒绝和重同步测试。](../../../browser/test-configured-worker.cjs#L86) | 未见同一实例连续多轮指定第几块扰动、逐手比对物理盘和循环内部盘面并检查放弃时机的测试。 |
