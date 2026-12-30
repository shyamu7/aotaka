# 第十三阶段与八个项目的对应关系

下表保留 13.10 时点。13.11–13.15 的变化及剩余差异见[补充复审](dag.md#补充复审)。

沿用 [12.10 清单](../stage12/12.10/matrix.csv) 的编号和判定口径。只对照源码和可调用路径，落实表示列出的核心行为可用。部分表示仍有具体差异，缺失表示未实现该机制。首列指向上游固定版本，末列指向本地对应实现或最接近的检查位置。

## 12.4 全部搜索项

| 上游 | 能力 | 12.10 | 本次 | 对照结果 |
|---|---|---|---|---|
| [CC-07](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/dag.rs#L687) | 按代合并与实走换根 | 部分 | 部分 | [实走后按后继局面和已知块序保留可达子图。没有跨手保存父链和历史回传分。](../../crates/engine/src/exploration/graph.rs) |
| [CC-08](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/tbp/src/lib.rs#L55) | 未知块分层与揭示 | 部分 | 部分 | [抽样尾部在新块揭示时重新核对，兼容边可保留。没有逐枚未知块的通用祖先回传。](../../crates/engine/src/exploration/frontier.rs) |
| [CC-09](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/dag.rs#L218) | 叶节点加权抽样 | 缺失 | 缺失 | [排名先验用于确定性树选择。没有按最差评价加权随机抽取叶节点。](../../crates/engine/src/exploration/puct.rs) |
| [CC-10](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/lib.rs#L78) | 后台工作上下限 | 部分 | 部分 | [有工作上限和协作取消。没有达到工作下限后才允许取结果的约束。](../../crates/engine/src/exploration/background.rs) |
| [CC2-07](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/dag/known.rs#L74) | 已知及推测层按排名采样 | 缺失 | 缺失 | [已知与推测层都按分数截断，未在两层按排名随机抽样。](../../crates/engine/src/exploration/frontier.rs) |
| [CC2-08](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L52) | 按余袋共享落点并计算叶端风险 | 部分 | 部分 | [多束共享相同局面的单步展开，保留存活票数。没有对所有余袋和暂存分支作死亡风险回传。](../../crates/engine/src/exploration/frontier.rs) |
| [CC2-09](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/map.rs#L15) | 分片并发状态表 | 缺失 | 部分 | [16 个分片支持批内并发读，批后由单个协调者按序写入。没有并发写和跨父更新。](../../crates/engine/src/exploration/graph.rs) |
| [CC2-10](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/sync.rs#L61) | 节点达限阻塞与实走唤醒 | 缺失 | 缺失 | [达限后本次工作结束。没有等待下一手放出容量再续搜的常驻树任务。](../../crates/engine/src/exploration/background.rs) |
| [KASUGAI-09](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L198) | 按可能揭示块预先计算多份答案 | 缺失 | 部分 | [按抽样块序并行评估多份首手，输出合并结果。没有为每种揭示单独保存可切换的答案。](../../crates/engine/src/exploration/frontier.rs) |
| [KASUGAI-10](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L759) | 按等价键择优截断中间层 | 部分 | 部分 | [探索束内按首手、耗块游标、局面保留较高分。保留不同首手以归票，未改动全部主束层。](../../crates/engine/src/exploration/frontier.rs) |
| [KASUGAI-11](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L211) | 保持父序的并行展开 | 落实 | 落实 | [两季探索批次按父序分配并按原序合并，调用者参与。Jstris 和 WASM 单线程。](../../crates/engine/src/exploration.rs) |
| [KASUGAI-12](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/bot/src/main.rs#L68) | 预览更新后保留旧解的覆盖门槛 | 缺失 | 缺失 | [状态变更时撤销旧答，没有用新预览的覆盖门槛判断是否保留旧解。](../../crates/engine/src/exploration/background.rs) |
| [KASUGAI-13](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/bot/src/main.rs#L355) | 按代取消、倍增束宽并发布快照 | 部分 | 部分 | [代号取消与自适应倍增加宽已接入。保留完整层，后台仅发布最终一次快照。](../../crates/engine/src/exploration/background.rs) |
| [NANA-05](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/UCT.hpp#L32) | 排序先验驱动的 PUCT | 缺失 | 落实 | [由合法边即时分排名形成归一化先验，结合平均回报和访问数选择，未迁移原作者的参数。](../../crates/engine/src/exploration/puct.rs) |
| [NANA-06](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Search.cpp#L97) | 按节点归属调度并行树搜索 | 缺失 | 部分 | [多叶并行展开，选择与回传由协调者完成。没有节点归属线程和负载迁移。](../../crates/engine/src/exploration/puct.rs) |
| [NANA-07](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Search.cpp#L52) | 按模拟次数主动结束 | 缺失 | 落实 | [完成模拟计数到上限时停止。取消、时限和父节点预算可使其提前结束。](../../crates/engine/src/exploration/puct.rs) |
| [SOLD-11](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/s2-nn-selfplay/src/search.rs#L278) | 合法动作先验与多叶并发访问 | 缺失 | 落实 | [合法动作使用手工排序先验，批中保留待处理访问，最多同时选择四条路径，按顺序回传。](../../crates/engine/src/exploration/puct.rs) |
| [SOLD-12](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/s2_search.rs#L149) | 共享节点的根工作量归因 | 缺失 | 部分 | [访问数按实际首手路径回传，同批相同展开只计一次。没有为整图维护跨根可达集合与唯一归属。](../../crates/engine/src/exploration/puct.rs) |
| [SOLD-13](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/s2_transport.rs#L5) | 搜索扩展前的容量核算与提交 | 部分 | 部分 | [批发出前检查父节点额度，缓存按整行边数接纳。无节点、边、临时工作区与字节数联合预检。](../../crates/engine/src/exploration/graph.rs) |
| [SOLD-14](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/bot/freestyle.rs#L260) | 逐批并行计算与按序消费 | 部分 | 部分 | [固定分组并行，整批返回后按原序消费。没有前后批次生产与消费重叠。](../../crates/engine/src/exploration.rs) |
| [SOLD-15](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/f14_compat/transport.rs#L347) | 区分精确选择次数与限时上限 | 部分 | 部分 | [区分模拟、展开和时限，模拟次数是上限，没有强制达到指定次数的模式。](../../crates/engine/src/exploration/puct.rs) |
| [CLYS-07](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/beam.h#L11) | 多未来队列的蒙特卡洛束搜索 | 缺失 | 落实 | [从可推断余袋独立于真实供给采样，多束按完整深度推进。样本去重，最多十六条。](../../crates/engine/src/exploration/frontier.rs) |
| [CLYS-08](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/beam.cpp#L71) | 多束存活后代归票到根动作 | 部分 | 部分 | [同深度各束胜者各一票，以存活束数和累计分打破平票。未按全部存活后代的数量加权。](../../crates/engine/src/exploration/frontier.rs) |
| [CLYS-09](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/beam.cpp#L15) | 空 Hold 抽取与同块去重 | 部分 | 部分 | [空 Hold 保留耗块数，两季保留不同帧成本。只合并状态与游标等价项。](../../crates/engine/src/exploration/frontier.rs) |
| [CLYS-10](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/layer.cpp#L20) | 在线置换表与有界堆 | 部分 | 部分 | [当前展开可查在线置换表。束截断使用稳定排序，没有有界堆。](../../crates/engine/src/exploration/graph.rs) |
| [ZXCL-05](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/bot.rs#L226) | 连续 PC 边界状态与终点剪枝 | 缺失 | 缺失 | [搜索仍按普通锁定推进，未接入多轮 PC 边界剪枝。](../../crates/engine/src/exploration/frontier.rs) |
| [ZXCL-06](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs#L78) | 按层稠密索引与量化最大值回传 | 缺失 | 缺失 | [没有连续 PC 专用稠密索引、量化最大值回传。](../../crates/engine/src/exploration/puct.rs) |
| [ZETRIS-05](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L517) | 常规搜索和全消求解分别取消 | 缺失 | 缺失 | [取消的是探索任务。没有分开取消主搜索与 PC 的两个执行器。](../../crates/engine/src/exploration/background.rs) |
| [ZETRIS-06](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L574) | 局面失配后的 RushTime 限时重搜 | 缺失 | 缺失 | [局面失配走主束，没有另开 RushTime 重搜。](../../crates/engine/src/exploration/background.rs) |

## 相关接口、缓存和并发预算

| 上游 | 能力 | 12.10 | 本次 | 对照结果 |
|---|---|---|---|---|
| [CC-02](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/desktop.rs#L60) | 异步请求与轮询、阻塞两种交付 | 部分 | 部分 | [后台提供最新完整结果，未提供面向外部的轮询和阻塞双接口。](../../crates/engine/src/exploration/background.rs) |
| [CC2-03](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/data.rs#L12) | 余袋、保留块和连击状态归一 | 部分 | 部分 | [以当前与 Hold 状态、连击和可见前缀校验，另核对揭示后袋状态。没有合并不同 reserve 表示。](../../crates/engine/src/exploration.rs) |
| [KASUGAI-01](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/arena/src/agent.rs#L41) | 内置与外部选手共用事件接口 | 部分 | 部分 | [新增配置版 Jstris 后台请求。内置选手和独立进程尚无统一事件协议。](../../crates/engine/src/exploration/background.rs) |
| [KASUGAI-02](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/arena/src/agent.rs#L48) | 迟到预览与落下途中改手 | 部分 | 部分 | [补块、垃圾更新能作废旧建议。没有在方块已开始下落时改动剩余输入。](../../crates/engine/src/exploration/background.rs) |
| [SOLD-02](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src/state_key.rs#L29) | 完整局面键、当前块键、含暂存键 | 部分 | 部分 | [单步局面键含实际展开依赖与前两块。跨手确认用前缀和余袋，未建立三套独立索引。](../../crates/engine/src/exploration/graph.rs) |
| [X-ZETRIS-03](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L825) | 分离主搜索与 PC 的并发预算 | 缺失 | 缺失 | [探索和主束分配预算，未为 PC 设置独立并发配额。](../../crates/engine/src/exploration.rs) |
