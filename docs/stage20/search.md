# 驻留图、并发与落点

[Cold Clear 2 的同步器](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/sync.rs#L80)把进招、补块和工作循环分开。本轮采用确认动作后推进根、多个工作线程独立展开和发布可读结果的思路。Aotaka 仍由按席位保存的 [Session](../../crates/engine/src/exploration.rs) 统一修改图结构，保持本地固定工作量回放可复核。

## 从出招到下一手

1. 设置 `exploration.algorithm = "dag"`、`persistent = true`，并给出正的 `capacity` 和 `memory_kib`。[图缓存](../../crates/engine/src/exploration/graph.rs)按完整状态键和两枚取块信息查找转移。散列仅供分片，状态仍做相等比较。只有实际执行并确认的命令能指定下一个根，未采用的探索建议不能推进图。
2. 核对游戏状态、可见后缀与可推断袋状态。从匹配的首手分支重新找根，按可达性保留缓存。宽度改变时舍弃旧拓扑。确认失败、已知预览不一致或找不到对应边时回到新图，不把旧值当成当前分数。
3. [跨手继承](../../crates/engine/src/exploration/dag/live.rs)保存父子关系与已准入的共享转移行。只有每个后继都只对应一个分支，且键所需的两枚块均已公开并一致，才复接内部边。其余位置按当前可见队列和袋余量重建分支。重新计算深度、概率与共享节点的全部父边回传。根占一次展开，沿用的内部转移不重复展开，继承遍历还受当手展开上限约束。
4. `carried` 统计沿用的已展开后继，`relinked` 是其中直接复接拓扑的数量。`generation` 是连续推进的代数。`retained_bytes` 只计驻留拓扑，`resident_bytes` 合计转移表和保留结构。缓存满时可以只留下转移行。估算不包括堆分配器、线程栈与当手临时工作区，进程内存另看 `peak_rss_bytes`。

## 线程与时间

- 单批最多预留 8 个叶，按完整键去重，命中的行直接复用。未命中部分在调用线程与常驻线程间轮转。各线程仅返回自己的展开结果，按原次序合并、回传并发布。`owners` 是可用展开线程数，`peak_lanes` 为一批分配过工作的最多路数。线程数包含调用者，PC 临时借走配额时让多余线程等待。
- [Jstris 原生 TBP](../../crates/games/jstris/src/search/configured/exploration.rs) 可单独开启 `background`。在 [邮箱](../../crates/engine/src/exploration/background.rs) 发布阶段性候选。新请求、确认和取消使旧代发布失效。中途取用按已预留上限计费，`completed` 记录当时完成量。离线 Jstris 模板不启用 TBP 邮箱。
- [S1/S2 本地对战](../../crates/games/tetrio/src/configured.rs) 可以在驻留图和至少两个线程下启用 `background`。先扣除 PC 占用，再决定探索能否与当前首层生成重叠。`root_overlap` 表示已分派，`pc_reserved` 表示暂时没有第二个可用线程。首层缓存只供当前决策消费。
- 本轮实现了跨手保留、按批并发展开和确认后回传。落子间没有无期限持续扩图，多个线程也不会同时改写同一个节点。固定预算确定性检查不涵盖墙钟截断时的线程时序。

## 落点

参考 [Cold Clear 2 的落点生成](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/movegen.rs#L8)。[Jstris 碰撞表](../../crates/games/jstris/src/moves.rs)先将十列空位扩展为两侧带阻挡的数组，再按形状偏移批量计算横坐标对应的高度掩码。保留首手真实输入路径和[后续层](../../crates/games/jstris/src/moves/frontier.rs)的不同职责，旋转表与旋消判定不改。两项忽略测试用独立参考路径复核一万局面和可达袋序含 Hold 的局面。未单独测量这项变更的加速比。
