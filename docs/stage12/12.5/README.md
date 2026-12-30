# 12.5　对战手工评价

Jstris、TETR.IO S1 和 S2 的配置搜索共用一组可选权重。Rust 为候选动作打分，研究台按席位编辑配置、显示生效值和逐手分数。各规则保留自己的落点、攻击、时间与垃圾结算。六项机制与上游差异见[源码对照](coverage.md)。

## 设置

可在 [config/default.toml](../../../config/default.toml) 取消 `[scoring]` 和所需字段的注释，也可只在单个 Bot 配置中覆盖。权重均为 −100 到 100 的整数，正数奖励，负数扣分。默认权重全为零，保留原有选择和默认配置摘要。原有 Jstris `evaluation.weights` 仍然生效，调节埋深等重合特征时要考虑原有惩罚。

以下数值用于检查配置是否生效。十列井位统一加 7，便于检查分数是否随搜索深度重复累加。实际偏好某个井位时只给对应列加分。

```toml
[scoring]
covered_depth = -2
cover_cap = 6
well = [7,7,7,7,7,7,7,7,7,7]
tetris_wait = -12
tetris_wait_height = 8
```

从工作树根目录执行，输出路径需未被占用。此例仅改变左席。

```sh
cargo build --release --locked
target/release/aotaka play --match-config config/matches/s2-pc.toml \
  --seed 42 --pps 3,4 --frames 90 --set left.scoring.covered_depth=-2 \
  --set left.scoring.tetris_wait=-12 \
  --set 'left.scoring.well=[7,7,7,7,7,7,7,7,7,7]' --out target/score-s2.json
target/release/aotaka s2-replay target/score-s2.json
jq '.decisions[0] | {evaluation,confirmation}' target/score-s2.json
```

研究台新建双席实验，在「附加评价权重」分别调整两侧。数组按从左到右的顺序输入十个逗号分隔的整数。校验后可核对配置来源，完成对局后在复盘中查看每手评分。

## 每一分从哪里来

[公共计算](../../../crates/engine/src/scoring.rs)把权重乘以下列特征。搜索保留当前节点的地形分，进入下一层时用新地形替换。动作分随路线累积，沿用各规则原有的折扣方式。

| 字段 | 计入 | 特征与条件 |
|---|---|---|
| `covered_depth` | 地形 | 遍历各列最高占用格以下的每个空格，包含井列。每格取列高减从零开始的行号，按 `cover_cap` 单独封顶后求和。上限默认 6，可取 1 至 64 |
| `above_floor` | 地形 | 行号大于等于最低列高度、又低于所在列高度的空格数 |
| `floor` | 地形 | 最低列的高度，即使没有空洞也可能大于零 |
| `columns` | 地形 | 十个列高分别乘对应权重后相加 |
| `well` | 地形 | 取最低列对应的一个权重，并列时取最左列 |
| `jeopardy` | 动作 | 落块后的最高列加尚未体现在棋盘中的涨行，超过 10 的部分乘时间和权重后除以 10。时间最多取 600 |
| `counter_cancel` | 动作 | 该步推演抵消的行数，最多计入可见来袭和 64 行 |
| `rush_sent` | 动作 | 净送出量最多取 64 行，乘对方第 4 至 7 列最高值与其待涨之和（上限 20），乘权重后除以 20。仅在 `game.visibility = "both"`、`opponent.enabled = true` 且有对方观测时生效 |
| `tetris_wait` | 动作 | 有四消机会却延迟时计一次，用掉 I 时计两次。负权重鼓励及时出手 |

四消机会要求本手可直接拿到 I，或通过 Hold 拿到 I，且除最低列外的九列从井底起连续填满至少四行。落前堆高加可见来袭和未体现在棋盘中的涨行，须达到 `tetris_wait_height`（默认 8，可取 0 至 64）。命中定式、全消、四消或 Full 旋消两行以上均免计。这里检查井形和手牌，实际能否抵达仍由落点生成器决定。

- [Jstris](../../../crates/games/jstris/src/search/configured.rs) 用首步路径优化前的最短输入数，计入 Hold 和硬降。后续层没有逐键路径，耗时项取零。未落到实体棋盘的涨行只影响危险高度和四消门槛，不猜洞位。
- [S1 和 S2](../../../crates/games/tetrio/src/planner/control.rs) 用每步模拟帧差，包含 Hold 和等待。涨行已反映在模拟棋盘中。对手信息取决策当时的可见快照。两种时间单位下同一权重的效果可能不同。

## 读复盘与验收

启用非零权重并交付有效搜索结果时，`evaluation.score = reward + position`。`reward` 是整条选中路线的累计动作分，`position` 包括当前地形和局面偏好。`delta` 仅列末步各项加权结果，位于 Jstris 深度折扣之前。Jstris 还记录 `root_delta` 和 `root_inputs`。这些分数解释搜索选择，攻击和锁定以裁判与回放为准。无有效搜索结果时不补造分数。

- [配置回归](../../../tests/configuration.rs)覆盖席位隔离、继承、覆盖、非法输入与摘要。[Jstris](../../../crates/games/jstris/src/configured/tests.rs) 和 [TETR.IO](../../../crates/games/tetrio/src/configured.rs) 用代表局面验证列权重能改变真实落点，并检查输入路径及可见性。Jstris 的一例原始攻击 10 行，抵消 3 行后只用剩余 7 行计算净送出。
- 与 12.4 二进制对照，种子 42，Jstris 的 pc、book、four-wide、cc 模板用 0.5 和 0.4 PPS，S1 的 pc 及 S2 的 pc、response 模板用 3 和 4 PPS、480 帧。七组默认配置摘要一致，共 816 手的动作和结算一致，旧记录可由新版本复验。
- 研究台左右席同时应用上方示例，种子 42。Jstris book 共 720 手，S1 pc、S2 pc 各 80 手。三局复验通过，880 手逐一满足分数等式，井位项均为 7。该检查验证配置传递和记分，未测胜率或最佳权重。
