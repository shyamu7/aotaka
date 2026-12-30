# 第十六阶段 · TETR.IO 两季的最终选招

## 观察与承接

[配置席](../../crates/games/tetrio/src/configured.rs)在 `decision.adaptive` 启用时，每个己方锁数保留一次观察前的模型快照。同一手改建议时从该快照重新读取，逐轮加宽只使用同一份判断。己方锁数回退会清空该段统计。[实走与回放分支](../../crates/games/tetrio/src/record.rs)用公开观察重建历史。上一手的战术计划和 PC 余招仍须通过实际输入、锁数、时钟、场地、供给、连锁和来袭核对。

| 可见条件 | 能进入决策的内容 |
|---|---|
| `own` | 自身盘面、Hold、可见块、规则和时钟。移除待处理包与洞位提示 |
| `meter` | 另加自身已有垃圾包以及已揭示的洞位 |
| `both` 且 `opponent.enabled` | 另加对方已锁定的可见 20 行、待处理行数、B2B、连击和公开落锁时刻。未知 Hold 和预览保持未知 |

[对手快照](../../crates/games/tetrio/src/battle.rs)取最近一次实际锁定的帧号，以每秒 60 帧换算为整数毫秒。未锁定或时刻无法对齐时不提供该时间。估计的每秒块数有毫秒取整误差。S1 不提供 Surge 蓄力，S2 提供按公开 B2B 推算的当前实储。未观察到的攻击不会加入裁判的来袭队列。

## 从候选到输入

1. [束搜索](../../crates/games/tetrio/src/planner.rs)完成首层后，按 Hold 和完整按键串确定首手编号。在这一层记录首手井形、供给、攻防和构型证据。后续层保留相同的编号，访问次数统计本轮各层的存活分支。
2. [路线比较](../../crates/games/tetrio/src/planner/control/dispatch.rs)逐条读取已完成路线的末盘和第二、三手净送出与抵消。两条路线即使同首手也不能交换预估收益。末盘已包含模拟上升，`future_rise` 为 0。连续爆发在净送出为零时中止。
3. 操作数含 Hold，扣除按键串中的等待帧。首手耗时包含等待和 Hold 帧。用 `due` 区分首手锁定时已经成熟的垃圾与仍可提前抵消的包。已有 [campaign](../../crates/games/tetrio/src/planner/control/campaign.rs) 时直接使用该首手的构型与边际值。单独开启自适应决策时使用相同的边际计算，T 槽只按剩余可见 T 做几何预测。
4. 原有选招、显式战术和探索先产生一条合法推荐，随后进入[共享安全筛选与比较](../../crates/engine/src/decision/adaptive.rs)。强制战术可因安全问题被否决。进入反击模式后，重新判定开局和中盘权限不会恢复该手已放弃的四宽构筑。超时或降级时不使用未完成的额外比较。
5. `decision.adaptive.origin` 是进入最终比较前的推荐来源。检查 `rows` 中 `selected=true` 的 `input` 是否等于 `turn.command`，再按 `confirmation.event` 核实裁判结果。相同首手改用另一后续路线时，`changed` 可以为真而 `action_changed` 为假。训练记录使用实际选中分支的原生搜索分和累计收益。自适应分解另存，未写回裁判。

## 计分与规则差异

| 证据 | S1 | S2 |
|---|---|---|
| 首消、首个 B2B | 首消的连击长度为 1。首个 B2B 的 `bank` 为 1，断链为 0 | 同样从 1 计连击。`bank` 只计实际 Surge 实储，未达到阈值时为 0 |
| 旋消和储备 | 只承认本季 T 判旋和链长攻击，没有释放 | 本季 All-Mini+ 判定，`released` 记录实际释放量，已经计入攻击 |
| 边际值 | 同锁定帧、同 FIFO 队列分别去除连击或 B2B 重算 | 同样重算，含本季开局抵消和分包。两个差额各自解释当前攻击，不相加当作新攻击 |
| 风险 | 使用同一条路线的首手和末盘风险 | 另有可见高度和剩余来袭的偿付检查。已经上升的行只扣一次 |

例如十列位板 `1 1 1 0 0 0 0 1 1 3`，B2B 内部计数为 4，第 0 帧收到 8 行，第 19 帧开始用 I 硬降。S2 在第 20 帧释放 4 行，结合开局抵消后实际抵消 8 行。去除 B2B 后的有效攻防差为 8，不能再次加到送出量。S1 相同动作没有释放。起始帧提前一帧时，S2 同一包尚未到期。

## 来源与验收

- [Nana 的可见对手特征](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/OpponentConditioning.hpp#L11-L17)用于区分对手威胁与可施压程度。本地两季没有对手预览与 Hold，相应输入不参与估计。
- [KasugAI 的四宽和连击差](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/strategy.rs#L76-L103)用于限制同手后续的构筑选择。这里能直接读取对手公开连击数，无须从盘面格数反推。
- [SOLD 的偿付判定](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-amount-only-post-tank-solvency.mjs#L4-L22)及[改选条件](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-amount-only-public-candidates.mjs#L39-L46)用于 S2 按来袭行数做风险过滤。实际能否出生仍由本季动作模拟判断。

[专项回归](../../crates/games/tetrio/src/planner/control/dispatch/adaptive.rs)覆盖两季起链、到期抵消、可见权限、同手重复建议、单双线程、单父节点限制、强制战术、探索建议被安全否决以及实际改选。两季分别用种子 42、双方 3 PPS、240 帧核对实走和回放，重建探针和分支的判断。没有据此推断胜率或性能变化。

```sh
cargo test --offline --locked --release -p aotaka-tetrio adaptive
cargo test --offline --locked --release -p aotaka-tetrio
cargo clippy --locked --offline -p aotaka-tetrio --all-targets --no-deps -- -D warnings
```
