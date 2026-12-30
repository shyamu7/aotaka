# 15.2 与 15.3　连续全消和定式续接

目标是改善可见块序下的候选质量。资源层只交付几何路线和条件覆盖计数。Jstris 的[动作验证](../../crates/games/jstris/src/search/configured/strategy.rs)和 TETR.IO 两季的[逐帧验证](../../crates/games/tetrio/src/planner/strategy.rs)仍各自检查整条当前 PC 路线。定式逐手匹配当地可达落点，实走偏离后重新查图。进入下一轮前仍须确认真实全消、余袋和来袭。

## 开启条件

在已有配置各自的表中修改以下字段。默认两个新增开关均为 false。下例不启用专门的时间或展开数上限，适用于本地复查。配置席有墙钟或展开数上限时跳过新增的资源探索，保留原有受限搜索路径。不要通过拉长对局时限来推断胜率收益。

```toml
[search]
depth = 6
budget_us = 0
max_expansions = 0

[tactics]
pc = "auto"
opening = "auto"

[pc]
allow_continuation = true

[strategy]
pc_chain = true
pc_reuse = true
pc_order = "first"
book_mirror = true
book_depth = 6
```

- `pc_chain` 需要当前阶段允许 PC 且允许后续全消。存在待处理来袭时，配置席对 PCF 还有单独的安全限制。定式关闭或显式名单排除 `cc-dpc` 时不查 DPC 续接。
- `pc_reuse` 保留之前经过确认的几何余招，优先尝试。当前局面或供给不匹配会放弃复用。下一轮覆盖统计只附在原路线首步，不随余招传递。
- `book_mirror` 开启对称查询和扩展排序。深度为 0 时只匹配当前图，不推测后继。定式预选仍受实际游戏的家族、阶段、安全、PC 权限和局面条件约束。

## 15.2　全消后的下一轮

[PCF 入口](../../crates/engine/src/resources.rs)沿用项目锁定的 [MIT PCF](https://github.com/MinusKelvin/pcf/blob/64cd95557f3cf56e11e4c91a963fce9700d85325/src/solve.rs#L58)，不额外启动求解进程。常规入口最多四手，增强入口按搜索深度及可用活动块取上限，最多六手。PCF 位板上限为六行。矩形最小高度由现有最高占位和四格整除条件确定。空盘两行 PC 需要五手，空盘四行需要十手，因此本接口不能在空盘直接给出十手的确定解。已经部分构筑的四行或六行目标可在剩余空间符合限制时求解。

[连续全消排序](../../crates/engine/src/resources/chain.rs)按以下步骤工作。

1. 仅以当前可见队列和 Hold 生成本轮候选。保留先硬降、再考虑简单旋入的既有次序。最多保留 16 条路线，优先不同首着，游戏侧通常取 8 条。PCF 只在组合之间检查停止标记，无法保证某个组合内部的固定耗时。
2. 将 PCF 原矩形坐标逐格压缩到实际消行后的棋盘。每一步都保留四格、方块、是否 Hold、储备和可见队列消费游标。本轮最后一手必须清至空盘。禁止访问下一轮的假设抽取来完成本轮。
3. 对每种不同的剩余 Hold 与游标组合单独计算下一轮。相同组合在本次查询内共享结果。重置后优先考虑两行 PC 的硬降覆盖，再比较满足条件的 DPC 两手图谱覆盖。两项各自计数，不能相加。相同覆盖保留原始次序。
4. 选择 `first` 时先验证排序后的首个可行解。`fastest` 与 `attack` 仍按游戏裁判验证后的时间和原始攻击选择，第一阶段排序影响候选截断及同分顺序。资源层不改变计分、抵消、垃圾或死亡判定。

| 首步 `pc_reset` 字段 | 分母 | 分子 |
|---|---|---|
| `two_line_total` 与 `two_line_hits` | 补齐下一轮五手及一个潜在储备所需的完整块序数，含已有 Hold | PCF 找到可重建的两行硬降几何解的块序数 |
| `dpc_total` 与 `dpc_hits` | 补齐下一轮两手及储备所需的完整块序数，含已有 Hold | 余袋兼容完整一袋加一个额外块，且能顺序接上同一 `cc-dpc` 家族两条边的块序数 |

每项最多向前枚举两个未知块。已知袋内不放回，跨袋时新袋含七种块，最多 42 种等概率顺序。信息足够时分母为 1，缺口超过两块、余袋不明且需要推测或禁用该项目时分母为 0。分母为 0 表示未估计。DPC 的两个图谱动作仅表示有构筑起点，**不能据此声称完成 TSD、全消或整个 DPC 循环**。

### 三个可复查用例

- 对列 `[1,1,1,0,0,0,0,1,1,1]` 仅看到 O 且空 Hold，即使余袋只剩 I，也不能把 I 当成本手交换后的可用块。
- 空盘、空 Hold、队列 `LJTOLJ`、余袋 `ITSZ` 时，增强入口深度 5 可返回两行全消。深度 4 必须拒绝同一路线。另有一例六手中盘，逐步复核储备、消费游标和消行后的位板。
- 列 `[3,0,1,1,1,1,0,3,0,3]`、Hold 为 J、队列 `LJOTIJ`、余袋 `IOTSZL`。在深度 5 下开启 DPC 续接排序，前列候选保留 T，六种下一块都能接上两条图谱边。关闭 DPC 资格时，原首条路线保留其他块，不查 DPC。该样例只验证资源排序和权限。

## 15.3　定式、镜像与跨袋

[原有构建器](../../crates/engine/build.rs)已为 Cold Clear 生成正反图，共 3650 条带供给条件的候选。增强查询不再复制这部分数据。可选 KasugAI 图谱在运行时用镜像后的棋盘、Hold、可见队列和余袋重新查询，J 与 L、S 与 Z 互换，返回时把横坐标还原为 9−x 并排序。重叠候选仅保留一份。镜像之后的踢墙、旋消和操作路径必须在原局面重新验证。

[后继排序](../../crates/engine/src/resources/ranking.rs)限定每条路径使用相同家族，KasugAI 图还须保持相同图式编号。正反两侧都遵守 `opening.allowed` 与 `strategy.exclude`。明确的家族顺序最高，随后按能达到目标深度或完成本图的后继数、累计进度排序。深度最多 6，正反两侧共用 8192 次非终止递归的额度。额度不足时放弃整个后继排序，保留满足权限的基础候选。未知袋仅比较已知前缀，退出定式后交还普通候选。不会把尚未公开的新块算作当前动作。

## 上游来源与边界

| 来源 | 采用方式 |
|---|---|
| [Cold Clear 全消循环](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/pcloop.rs#L44)与[镜像导入](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/opening-book/book-builder/src/main.rs#L170) | 复用现有图谱和 PCF，按下一轮 Hold、队列和镜像手牌处理 |
| [KasugAI](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/opening.rs#L519) | 参考同一构型的续接率和章节排除。这里保留完整的有限后继集合，超过额度即回退 |
| [ZXCL](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs#L1)与[FOUR 的 DPC 例子](https://four.lol/perfect-clears/dpc) | 引入全消后剩余手牌的比较。没有引入整张边界值表或无限循环求解，也没有把玩家示例概率作为权重 |
| [Zetris](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L647)与[clys](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/eval.cpp#L15) | 全消余招与实际路径分离，后继与储备参与比较，推测不提供本手输入 |
| [CC2](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L133)、[Nana](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/game/EmulationGame.cpp#L188)与[SOLD](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/triangle/attack-adapter.mjs#L49) | 区分真实清空、估值与攻击倍率，避免在共享层预先计入游戏专属收益 |

导入资源及许可见[第三方清单](../../third_party/README.md)。未复制无法确认再分发许可的 ZXCL 值表或 KasugAI 外部原图。使用本地可选输入核对正反图的章节过滤、Hold 和重复动作，提交范围只含源码和说明。

## 验证

```sh
cargo test --locked --offline --release -p aotaka-engine resources::
cargo clippy --offline --locked -p aotaka-engine --all-targets -- -D warnings
cargo check --offline --locked --release -p aotaka-engine --target wasm32-unknown-unknown
```

在独立资源工作树中，默认构建与本地可选模板构建分别通过 75 个引擎单测和 4 个导入用例。可选输入的 SHA-256 为 `68d9b054085706a71ca514b1e7e43e196d625dc12d1640d0d058e24310759ba0`，连同 Cold Clear 共 36,764 条候选记录。测试包括 6 项新增用例。上述验证不推断对战胜率。
