# 第十六阶段 · Jstris 选招

在 `[decision]` 段启用 `adaptive = true` 后，[搜索入口](../../crates/games/jstris/src/search/configured.rs)对每个完整搜索层做一次首手比较。[适配器](../../crates/games/jstris/src/search/configured/decision.rs)只接受已合法落锁的分支。即使图搜索或其他探索器给了不同建议，也先核对首手、风险和战术证据，再交给[共享决策](../../crates/engine/src/decision/adaptive.rs)。中断的层不能替换已发布的结果。若首层未完成则使用既有保底落点，没有对应的决策表。

## 16.1–16.3　每条路线提供的证据

| 复盘字段 | 来源及限制 |
|---|---|
| `kind`、`slots` | 由当前路线的父节点索引回溯到首手。[第一手计划](../../crates/games/jstris/src/search/configured/plan.rs)提供战术标签与可见 T 支持的投影行数。未开多手战术时由共享层按已有首手事实分类，按该手消耗后的 Hold 与可见队列计算最多三层 T 槽。关闭对应战术后，连击、挖掘和旋消的专用指标归零，裁判事实保留在实走记录中 |
| `input`、`inputs`、`timing_ms` | `input` 是实际候选命令，包含确认过的等价路径优化。`inputs` 来自优化前最短见证，Hold 计一次、选择当前块的 P 不计。固定锁定间隔无法证明每次输入耗时，`timing_ms` 填 0 |
| `due`、`pending`、`cancelled`、`dug` | 前两者分别是本手已到期和扣除抵消、上升后的到期行数。延迟包允许抵消，不能作为本手已上升量。仅己方可见时不能预知隐藏包的抵消，预计送出可高于实走值。挖掘行数按消行掩码与已知垃圾行掩码交集计算 |
| `raw`、`sent`、`ren_delta`、`chain_delta` | 首手原始与净攻击来自同一落锁。分别清零此前连续消行和 B2B，用相同旋消、消行、全消条件重算[攻击表](../../crates/games/jstris/src/rules/attack.rs)。全消替代普通攻击时两项差额为零，不把诊断组件再叠到实际攻击上 |
| `ren`、`bank`、`released` | 首次消行为 1，B2B 只有 0 或 1。本规则没有 Surge，释放固定为 0 |
| `future_sent`、`future_cancelled`、`future_rise` | 同一路线第二、第三手的送出与抵消之和，第一手和第四手起的火力不进入这两项。末盘按实际完成深度取值，未知垃圾只以累计上升高度随末盘传递 |

## 16.4–16.7　观察、仲裁和保底

- [配置席](../../crates/games/jstris/src/configured.rs)在缓存匹配、后台探索、主搜索前先按权限筛选。缺失来袭观测时清空包。需要同时具备 `visibility = "both"` 和 `opponent.enabled = true` 才观察对手。对手的隐藏行、余袋及未授权包不参与判断。
- [公开时钟](../../crates/games/jstris/src/cadence.rs)使用已发生的敌方锁序号乘精确锁定间隔，累计后取整至毫秒。时间相对于该席位时钟起点，估速只取差值。缺相对时钟或没有已发生的锁序号时不提供时间。重复建议从已确认的历史重新计算，成功落锁才推进记录，重启清空。
- `decision.adaptive.origin` 指仲裁入口的候选来源。`ordinary` 为常规排序，`force` 为有证据的强制战术，`exploration` 为通过本地复核的探索建议。`rows[].selected` 标出仲裁结果，`root` 对应根动作编号，`rank` 为本次比较顺序。核对实走时还应查看 `confirmation.matched` 和 `confirmed`。
- [Cold Clear 的中央安全筛选](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/changed.rs#L153-L170)与 [clys 的访问顺序](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/ai.cpp#L127-L156)提示在首手实际消行后检查中部高度。本地枚举阶段已排除已知无法出生的下一块。未揭示的后续块不作存活保证。
- [Nana 的公开敌情特征](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/OpponentConditioning.hpp#L31-L58)与 [KasugAI 的四宽应对](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/strategy.rs#L82-L100)用于区分对方压迫和可攻击程度。没有导入训练权重，也没有把预计攻击写入来袭队列。

## 16.8–16.9　核对方法

```sh
cargo test --release --locked --offline -p aotaka-jstris --lib adaptive_
```

[配置席用例](../../crates/games/jstris/src/configured/tests.rs)包括空场 I 块的按键代价改选、中央受 18 行来袭的保命筛选、真实 PC 与普通四消的差额、四手路线的火力归属、单父节点限额、敌情遮蔽、公开时钟及双席整局复验。[TBP 用例](../../crates/games/jstris/src/tbp/tests.rs)检查同一局面更新来袭后替换建议，实走补块后不复用旧来袭。用例证明特定条件下的选招和执行，未测同预算胜率或时延。
