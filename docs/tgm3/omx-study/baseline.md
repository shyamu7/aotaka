# TGM3 横移与预蓄力核对

覆盖 MASTER、SHIRASE 的 CLASSIC 与 WORLD。优先以 Bot 实际决策和发键代码为依据。玩家录像只用于发现局面和辅助核对。

## 分段参数

[TetrisWiki 的 Ti 表](https://www.tetris.wiki/Ti)按可观察帧计，按下算 DAS 第 1 帧。两套操作共用公开表，未见按旋转系统区分的 DAS。MASTER 每个已生效的 section COOL 使速度等级增加 100，达到 15 分钟转用 SHIRASE 600 档。SHIRASE 看实际等级。

ARR 列均为本地模型假设，单位为帧/格。社区有 [TGM 系列约 60 Hz 连移的描述](https://tetrisconcept.net/threads/taming-tetris-timing.424/page-2)，缺少 Steam Ti 双规则逐段实测。表中最后一列是本地默认按键搜索是否纳入提前按方向的候选，依次为普通入场和消行后入场，假定该段内稳态、非开局、无跨段。它不代表实机可否预充，也不保证搜索最终选中。

|模式|速度段|DAS|ARR 假设|普通 ARE|消行后 ARE|消行动画|锁定|预充候选 普通 / 消行|
|---|---|---:|---:|---:|---:|---:|---:|---|
|MASTER|0–499|16|1|27|27|40|30|有 / 有|
|MASTER|500–599|10|1|27|27|25|30|有 / 有|
|MASTER|600–699|10|1|27|18|16|30|有 / 有|
|MASTER|700–799|10|1|18|14|12|30|有 / 有|
|MASTER|800–899|10|1|14|8|6|30|有 / 有|
|MASTER|900–999|8|1|14|8|6|17|有 / 有|
|MASTER|1000–1099|8|1|8|8|6|17|无 / 有|
|MASTER|1100–1199|8|1|7|7|6|15|无 / 有|
|MASTER|1200+|8|1|6|6|6|15|无 / 有|
|SHIRASE|0–99|10|1|12|8|6|18|有 / 有|
|SHIRASE|100–199|8|1|12|7|5|18|有 / 有|
|SHIRASE|200–299|8|1|12|6|4|17|有 / 有|
|SHIRASE|300–499|8|1|6|6|4|15|无 / 有|
|SHIRASE|500–599|6|1|6|5|3|13|无 / 有|
|SHIRASE|600–1099|6|1|6|5|3|12|无 / 有|
|SHIRASE|1100–1199|6|1|6|5|3|10|无 / 有|
|SHIRASE|1200–1299|6|1|6|5|3|8|无 / 有|
|SHIRASE|1300 BIG 表值|6|1|6|6|6|15|无 / 有|

## Bot 的决策和执行

- [PoochyBot 4de098d](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/net/tetrisconcept/poochy/nullpomino/ai/PoochyBot.java#L159-L202) 在启用预搜等条件下组合预旋和方向。目标与出生横坐标相差超过一格才尝试方向。此版本正差发 LEFT、负差发 RIGHT，非零 setDAS 赋值被注释，而 [活动帧判断](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/net/tetrisconcept/poochy/nullpomino/ai/PoochyBot.java#L630-L634) 又要求方向匹配。可借鉴提前算目标和受阻重算，不能据此认定连移已正确生效。
- [DeathBot 826dd04](https://github.com/DemoninCG/deathBot/blob/826dd04c362ac2622c867a3bdacef5671786a8d0/deathbot_sim/src/pathfind.rs#L42-L103) 把预旋起点记在路径上，能限制为无预旋或指定预旋。可借鉴为每条路线记录真实可用的初始输入。单格横移边不能直接换算成 Ti 按住方向的帧数。
- [ir5 30a1f20](https://github.com/ir5/tetris20g-ai/blob/30a1f204a703192ba0014380c3ad647a607b3b2d/tetris20g_ai/src/enumeration.rs#L73-L113) 横移受阻后保留方向，下一步允许同向横移与旋转组合。可借鉴保留受阻状态。其锁定计数阈值为 4，不能照搬为 Ti 时序。

## 本地差异

源码根目录为 tgm-independent/tgm/src。ti.rs:275、timing.rs:27、position.rs:106 选档。position.rs:343 将消行动画与消行后 ARE 相加。controls.rs:19、91 默认预留一帧。motion/routes.rs:250 要求剩余窗口至少达到 DAS，允许晚一帧仍能在出生时触发。motion.rs:247、369 在有入场延迟时重新起算，最多预蓄 DAS−1，活动帧首次换向尝试横移，撞墙保留重复相位。

SHIRASE 1200 段普通入场可用 5 帧，恰好为 DAS−1。同向按时衔接时模型允许第 1、2、3 活动帧连续尝试横移，冷启动持续按住则为第 1、6、7 帧。前者被保守筛选排除。晚一帧、改向、提前松键、旋转受阻、Hold 换块和消行期间实际可蓄帧数都需要分开核对。尤其不能把消行动画全程可蓄或跨锁继承视为已证实。以上为源码推导，未做实机测量或收益实验。
