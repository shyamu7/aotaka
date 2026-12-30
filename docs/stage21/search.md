# 21.1 持续搜索和跨手确认

[Cold Clear 2 同步器](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/sync.rs#L61)在推进落点、收到新块后唤醒搜索线程，达到节点上限后等待。这里也保留工作线程和搜索图。邮箱面向原生协议的当前观测，离线任务面向已经决定出招、尚待确认的下一手。达到上限不继续耗用 CPU。

## 选择宿主

| 宿主 | 入口 | 后台窗口 | 可读取结果 |
| --- | --- | --- | --- |
| 原生 Jstris TBP | [ponder-tbp](../../config/styles/ponder-tbp.toml)，同时开启 `background` | [协议](../../crates/games/jstris/src/tbp.rs)提供完整观测后启动，达到上限或被新一代中断 | [当前代邮箱](../../crates/engine/src/exploration/background.rs)每隔约翻倍的工作量发布完整批次的排名，suggest 只消费匹配观测的快照 |
| 原生离线 Jstris | [continuous](../../config/styles/continuous.toml)，两线程 | [发布实际输入](../../crates/games/jstris/src/configured.rs)后启动，允许跨过锁定确认继续搜索，直到下一次观测 | 锁定、无涨入、动作和完整状态都匹配后才可继承 |
| 原生离线 S1 / S2 | 同上，至少两个线程 | [发布定时动作](../../crates/games/tetrio/src/configured.rs)后启动。可与 `background` 的当手首层并行分别开关 | [新出生观测](../../crates/games/tetrio/src/planner/exploration.rs)先核对锁定序号、Hold 和输入路径，再核对状态 |
| WASM 或离线单线程 | 保留前台驻留 DAG | 不分派跨手任务 | 只使用前台搜索 |

## 从选招到下一手

1. 在 `[exploration]` 配置 `algorithm = "dag"`、`persistent = true`、正的 `capacity` 与 `memory_kib`。新增 `ponder = true`，默认关闭。独立的 `ponder_expansions` 默认 256，允许 1 至 65536。单次工作量上界取它与容量的较小值。启用 adaptive 且根观测有压力时再向上取整减半。前台保留原 `expansions`。离线存在每手墙钟或展开硬限额时关闭额外任务。原生 TBP 遇到硬限额沿用原探索份额，阶段性发布按完整预留量计费。
2. [Thinker](../../crates/engine/src/exploration/ponder.rs)只选实际发布命令对应的缓存边，沿边取下一局面并扣除消耗的公开块。空 Hold 按真实消耗扣两块。至少保留两个可见块作为转移键，远端分支只从可推断余袋采样。实际命令不在缓存、可见块不足、线程分配失败都放弃本次跨手工作。
3. 搜索图在前后台之间转移所有权，同一时刻只有一个协调者接边、去重、发布和更新祖先。线程可并行展开互异叶子，完成后按槽顺序合并，反向逐层更新全部父边。保留主线程，跨手计算最多用余下八个执行线程。[Jstris](../../crates/games/jstris/src/arena/controller.rs)和[两季](../../crates/games/tetrio/src/record.rs)在另一席选招前扣除尚在运行的跨手线程。下一手开始时先收回本席任务，再调度 PC 和首层。
4. 中断发生时拒绝未完成批次。未确认动作或命令不一致时丢弃预测。确认后仍须通过 [Expected](../../crates/engine/src/exploration.rs) 的完整状态键、可见队列前缀、补块和袋余量检查。估值依赖的条件指纹变化也应使缓存失效。真实补块与预测同根时，[复接拓扑](../../crates/engine/src/exploration/dag/live.rs)不会再走一次父边。稳定内部边可以复接，抽样边按新信息重建、回传。估算内存不足时允许只保留转移行。
5. TBP 的代号在提交、确认和取消时变化。旧工作线程即使随后完成，也不能覆盖当前建议。相同观测不会反复重启同一任务。后台提前推进没有改变前台动作合法性、战术审核或裁判规则。

## 读诊断和验证

离线 `exploration.ponder.status` 为 `started` 时仅表示已派发，`workers` 和 `limit` 是本次配额。下一手的 `previous` 记录上次已确认任务的展开收费、是否被中断、回传和并发路数。`reused` 是转移表成功换根，`carried` 是继承的内部后继数。未确认的任务不会生成成功回执。TBP 状态可为 `thinking`、`complete` 或 `budget`，`ponder.expansions` 是快照时完成的量。真实调度会改变完成批次数，不保证跨手模式每次取得相同排名。

仅做单元、两手局面和协议检查，不跑对局。

```sh
cargo test --offline --locked -p aotaka-engine --lib exploration
cargo test --offline --locked -p aotaka-jstris -p aotaka-tetrio --lib ponder
cargo check --offline --locked --target wasm32-unknown-unknown -p aotaka-jstris
```

[核心测试](../../crates/engine/src/exploration/tests.rs)覆盖预算退化、限额等待、中断时丢弃不完整行、错误动作、错误补块、改盘、改袋和未确认。Jstris 有[离线两手](../../crates/games/jstris/src/configured/tests.rs)和[协议中断](../../crates/games/jstris/src/tbp/tests.rs)检查。两季分别生成并重放第一手合法定时路径，再补块确认继承。没有测吞吐量或对战收益。
