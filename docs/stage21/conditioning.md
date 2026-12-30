# 21.3 公开敌情条件评价

## 接入和来源

[条件评价器](../../crates/engine/src/decision/conditioning.rs)在每个搜索根读取一次对手的公开快照，生成两项条件系数。在同一轮搜索里，所有候选使用同一对系数。它们在排序和裁剪前影响落点收益、叶局面分数和图上的回传。原有 `decision.prediction` 负责连续观测后的消行概率，两者可独立使用。

直接使用 Nana [Config.hpp 的两行条件参数](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Config.hpp#L80)，包括 2×33 个对手特征权重、2×48 个落点评价权重和 2×2 个回传偏移权重。按照[上游列顺序](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/OpponentConditioning.hpp#L33)保存了 166 个原始数值。已核对固定检出的[许可证](../../third_party/nana/LICENSE)与仓库原件一致。权重文件顶部标注版权与 SHA-256。只在更新来源时需要上游文件，常规构建不读取外部目录。

```sh
# NANA 指向 3cb49c6cc680f07282382de2862f1aa656d9afa1 的本机检出
python3 -B third_party/nana/conditioning.py "$NANA/cpp/Tetris/bot/Config.hpp" |
  cmp - crates/engine/src/decision/conditioning/weights.rs
```

## 开关与信息边界

```toml
[opponent]
enabled = true

[decision]
conditioning = 10
condition_term1 = 10
condition_term2 = 10
condition_attack = 10
condition_terrain = 10
```

以上系数都是 0 至 100 的整数。总强度 `conditioning` 缺省为 0，其余四项缺省为 10。默认值不写入原有策略摘要。后四项依次调节两个落点方向、实发回传与局面回传，设为 0 可独立屏蔽相应列。表中 10 只用于接线复核。

- 还需宿主允许 `visibility = "both"`。缺少对手观测时，条件项归零，诊断中 `active=false`、`rows=[]`。明确观测到的空场仍是有效局面。对手盘面只取最低 20 行。缺失快照与空场分开处理。
- [Jstris](../../crates/games/jstris/src/search/configured.rs) 使用对手公开 Hold、六枚可见块、B2B、连击和已知来袭行数。T 距离为可见首个 T 的索引，Hold 有 T 时为零，预览无 T 时为预览长度。输入代价用落点水平位移和 Hold 估计，保证无动作路径的后续层也能计算。不读取对手袋余量。
- [S1/S2](../../crates/games/tetrio/src/planner.rs) 的观测没有对手 Hold 和预览，对应列置零。使用公开的 B2B、连击、已知垃圾及真实输入序列中的有效按键数。S1 非 T 旋转按无旋消处理。S2 按本地规则分类。使用消行后、来袭垃圾抬升前的局面做落点特征。本地基础评价仍使用计入垃圾的实际模拟状态。
- 对手与落点评价的几何定义按 [Eval.cpp](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L237) 计算井、转折、空洞、覆盖、悬空、危险高度等。对齐上游 32 行特征投影，裁判和可达性仍保留本地完整盘面。T 槽沿用[本地可见供给投影](../../crates/engine/src/slots.rs)，最多检查三次，当前只产生 0、1、2 行槽，三行槽权重保留但不激活。图缓存只使用单步可见的两枚块，槽估计可比主搜索保守。

## 评分和回传

按 [Nana 的根条件计算](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L568)，取 `signals[k] = round(10000 × U[k]·o)`，限幅 ±80000。`o` 是 33 维对手特征。两个系数分别与 V 的动作列、局面列相乘。采用 [UCT.cpp 的两项回传偏移](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/UCT.cpp#L72)，在本地以实发和基础地形分表示攻击与评价通道，未照搬上游 UCT 的存活访问数分母。`reward.attack` 与 `reward.terrain` 记录对应 R 列与 `signals` 的点积，均按万分位记录。

主搜索沿路径累加各步动作项及实发项，Jstris 适用同一深度折扣。局面项及地形回传只取当前叶。图搜索将动作与实发增量写进 `Edge.gain`，局面和地形增量写进 `Edge.terrain`，沿用现有共享子节点的多父回传。两通道独立取整，图分数可以与主搜索路径有舍入差别。位置键附加当前条件系数、强度和四个权重，条件改变后旧分值不能直接复用。[Jstris 图入口](../../crates/games/jstris/src/search/configured/exploration.rs)和[两季图入口](../../crates/games/tetrio/src/planner/exploration.rs)均使用相同的条件函数。

在完成选招且启用条件评价时，`decision.conditioning.rows` 提供候选输入、根序号和对应的 `basis` 四列，可从日志精确复算主搜索条件分。两季可能保留相同首手的不同后续，按路径逐行计分，不以输入字符串去重。

```text
delta = trunc_toward_zero(strength × sum(weights[i] × basis[i]) / 10000)
score = base + delta
```

`base` 是该条已入选路径扣除条件分后的值。重算固定候选集不能重现改变权重后被提前剪掉的路径。最终的攻防仲裁、强制策略和可执行性检查仍可选择其他首手。

## 验证范围

```sh
cargo test --offline --locked -p aotaka-engine -p aotaka-jstris -p aotaka-tetrio --lib conditional --no-fail-fast
```

新增六项测试覆盖空盘条件系数与上游原始行对照、隐藏行与缺失观测、当前局面替换、动作累计、配置默认值与越界、三套规则两层候选逐行复算、图键与实发和地形通道变化。只验证静态输入、局面与代码，不跑对局，不推断胜率。
