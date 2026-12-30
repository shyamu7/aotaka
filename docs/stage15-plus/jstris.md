# Jstris 对战补充

## 判断与执行

- [主搜索](../../crates/games/jstris/src/search/configured.rs)只消费当前块、预览、Hold 和可推断余袋。若补入唯一可知的第七块，先让余袋消费它，再把新袋传给定式、PC 和续连预测。PC 和四宽随模拟手数检查中盘权限，PC 也检查承接权限。四宽的危险线取启用后的 `campaign.danger`，最高列加待处理垃圾达到阈值即停止构筑。发块生存检查独立执行。
- [同层比较](../../crates/games/jstris/src/search/configured/campaign.rs)在同一父局面的可走落点中检查有无可消，计入 Hold。主动断连和弱连由共享计划计算，按深度折扣一次。不能借用另一个父局面的消行机会处罚当前路线。
- 每层最多复查八条候选，优先覆盖不同首手。可见 T 或 Hold 中的 T 必须有实际可达旋消才能贡献下一手旋消潜力。末层还用可消比例、原四宽井内可消比例、到期垃圾的实际抵消与挖掘来比较走法。缺一块时只为续连枚举可推断余袋的各块，未知块不作为攻击、防御或续手指令的证据。
- 同一手的续连、旋消和防守估值取最大值，避免把互斥走法的收益累加。该值只参与当层排序。下一层重新生成实际落点和结算。可查 `campaign.next` 的 `hits`、`possible`、`in_well`、`spin_lines`、`relief` 和 `score`，激活连击时另给出 `campaign.ren_coverage`。实际攻击、取消、挖掘与旋消次数只来自已展开路线，跨手只确认已执行的首手。
- 设置墙钟或扩展数上限时跳过额外预测及并发 PC 求解。无上限时预测消耗计入搜索工作量。八条候选可能漏掉更低排名的构筑，不能据此证明无解。

## 定式与连续全消

- 扩展镜像定式经 `checked_opening_hints` 逐步校验本地可达性。[连续全消比较](../../crates/games/jstris/src/search/configured/strategy.rs)按实际旋转、Hold、路径和消行结果重建候选，并检查每步棋盘和剩余队列。只有 Jstris180 允许使用可选 ZXCL 边界值，四分之一旋和缺表环境保留普通查询。
- [本地配置席](../../crates/games/jstris/src/configured.rs)默认单线程、四分之一旋。原生离线双席可分别设置 `game.allow_180 = true` 和 `limits.workers = 2`。180° 权限由[比赛时钟](../../crates/games/jstris/src/arena.rs)记录，双方同时启用时 v4 回放掩码为 3。TBP 和 WASM 无此新增权限。
- 第二线程只在 PC 可用、允许续接、开启 `strategy.pc_chain`、无待处理垃圾、无有效优先复用尾线且无显式预算时尝试启动，与根落点枚举重叠。`resources.pc_parallel` 记录实际启动。结果按当前请求核对，失败时走同步路径。任务不跨决策保留。

## 依据与验证

[KasugAI 的续连判断](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L543-L556)和[定式](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/opening.rs#L672-L688)促使搜索在同一父局面检查续连并核实后继。[clys 的捐赠估值](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/eval.cpp#L322-L346)用于区分构筑潜力和实际旋消。[ZXCL](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs)与 [Zetris](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L715)分别提供连续全消边界评估与 PC 线程调度参考。本地候选数、权重、权限和调度均受 Jstris 实现约束。

运行 `cargo test --offline --locked --release -p aotaka-jstris --lib campaign_`。 [专项用例](../../crates/games/jstris/src/configured/tests.rs)覆盖强制第七块、阶段切换、同井续连、Hold 断连、镜像复合旋消、挖掘、PC 排他、单线程和双线程选招与整局日志一致、180° 实际输入、回放复验和撤销权限后的拒绝。可用 `AOTAKA_ZXCL_VALUES` 指定本地可选值表复查。上述验证覆盖规则与执行，未衡量胜率或耗时收益。
