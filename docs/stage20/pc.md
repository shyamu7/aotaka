# 全消求解与连续路线估值

本轮加入两个独立的可选开关。三个规则集都沿用本地裁判、可见块序和已有的 PCF 路线复验。默认两个开关都关闭。

```toml
[tactics]
pc = "auto"

[pc]
allow_continuation = true

[strategy]
pc_chain = true
pc_overlap = true
pc_expectimax = true
```

对局的 `[limits]` 至少需要两个可用线程才会实际并行，Jstris 还要求离线宿主。受当前全消阶段权限、可见来袭和几何可解范围约束。只要启用了每手墙钟或父节点上限，就跳过这两项额外工作。正常的束搜索仍能产生自然全消。开启 `pc_reuse` 后，已确认可复用的剩余路线优先。没有允许继续全消或启用 `pc_chain` 时，两项增强均不运行。

## 在可验证的时间点取回结果

- [PC 任务](../../crates/engine/src/resources/worker.rs)的请求键包括棋盘、Hold、当前及可见块序、袋余量、深度、候选上限、DPC 权限、旋转规则和估值开关。启动后保留一个计算线程，探索器只能使用其余配额。旧请求不匹配时丢弃并回收，单线程与 WASM 走同步计算。取消是协作式的，不能中断单次不可分的求解工作。
- [Jstris](../../crates/games/jstris/src/search/configured.rs)原有双线程路径与首层展开并行。开启后在探索器之前发起求解，首层落点生成后按本地可达性、每手消行与可见供给验证 PCF 结果。
- [S1 与 S2](../../crates/games/tetrio/src/configured.rs)从已按权限遮蔽的局面提前发起求解，定式检查与[主搜索首层实际落点生成](../../crates/games/tetrio/src/planner.rs)都可以和它重叠。新产生的首层只向预算记一次。必须在战术评分、保留候选和裁剪前取回结果，避免给同一条路线前后不一致的 PC 标记。后续层继续使用原有线程调度。
- 这是单次出招窗口内的并行，收结果时可能等待。没有让求解器在对局外持续运行，也不预测未确认的下一手。Jstris 的 `pc_overlap` 与 `resources.pc_parallel` 和两季的 `policy.pc_overlap` 与 `policy.pc_parallel` 记录实际任务路径，不能从中推断提速。

## 何时保留哪一块

[估值器](../../crates/engine/src/resources/expectimax.rs)只给已找到的当前全消路线排序。先对最多 16 条原始见证按全消后的 Hold 和块序游标去重估值，再取前 8 条交给游戏层验证。默认优先第一条合法路线，`pc_order = "attack"` 或 `"fastest"` 仍按真实攻击或代价决定。

1. 在两行十列的空矩形上枚举五次硬降，逆推每次是否用 Hold。缓存 7⁶ 个字节，每项保存一组能在清空时保留的方块。空 Hold 的当前块作为初始备选，实际指令始终由本地引擎重新生成。
2. 当前 PC 完成后，按可推断七袋无放回地补全下一周期首手会看到的六个方块。每个等概率分支都比较能达成两行全消的保留选项。对每种保留先在当时未知的后续块序上求出再次完成两行全消的概率，然后选择条件期望最大的保留。最后对初始分支求均值。不会用完整未来反选前一周期的动作。
3. 令 A 表示下一周期全消，B 表示随后再全消。报告 `pc_reset.expectation.units / 25_401_600` 为该两行模型下的 `P(A) + P(A 且 B)`，取值 0 至 2。分母为 (7!)²，两个周期的补全计数都是 7! 的约数。每个周期按可见程度最多补全 5,040 种后缀。另有 `outcomes` 和 `hits` 给出第一层的分母与分子。Jstris 的 `pc_reset` 在 `resources` 下，两季在 `policy` 下。
4. 仅 Jstris 180° 且构建时提供匹配的 ZXCL 表时，用下一周期成功后剩余手牌的平均边界码作同分比较，记录为 `next_boundary_milli`。缺表或无命中则不填。袋未知或矛盾、取消时不发布部分评分。原有定式、PCF 和本地动作校验不依赖额外数据。

上述期望只覆盖两次后续的五手两行硬降。没有给插入、旋转软降和完整十手四行路线附加成功概率。实战中对手来袭、时钟和重新决策都可能打断路线。

## 核验

```sh
cargo test --offline --locked --release -p aotaka-engine --lib resources
cargo test --offline --locked --release -p aotaka-jstris -p aotaka-tetrio --lib -- campaign_parallel_pc phase_permissions_change
```

带匹配表和无表各通过 26 项资源测试。按固定步长取 558 组六块输入，分别用已占用和空 Hold 对照 PCF 硬降解，检查可解性和最终保留。另检查 840 个后缀的条件加权、5,040 个完整补全、请求失效和路线上限。两项游戏层回归覆盖 Jstris 两种旋转、TETR.IO 两季、线程切换、来袭和硬限额。尚无同预算胜率或耗时收益结论。

## 来源

参考 [Zetris 提前求解](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L693)、[Cold Clear PC 循环中的路径复核](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/pcloop.rs#L77)、[ZXCL 的条件期望](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs#L271)及[重置边界估值](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/values.rs#L213)。本地动态规划依赖自己的硬降几何和既有 PCF 校验，未收录外部表。
