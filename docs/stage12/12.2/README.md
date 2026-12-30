# 12.2　从席位配置到实际落锁

本阶段把 Jstris 和 TETR.IO 两季的配置入口、决策记录与落锁确认连在一起。目标是能回答“这手看到了什么，用了哪个搜索器，建议是否真的执行”。搜索宽深、战术权重和赛季计分沿用第十一阶段的实现。没有启用新的默认策略。

## 看一手实际选择

在本工作树根目录构建。再次运行时换一个未使用的输出文件名。

```sh
cargo build --release --locked
target/release/aotaka config --match-config config/matches/s2-response.toml | jq .bindings
target/release/aotaka play --match-config config/matches/s2-response.toml --seed 42 --pps 3,4 --frames 480 --out target/turn-s2.json
target/release/aotaka s2-replay target/turn-s2.json
jq '. as $game | .decisions[1] | {turn, policy, confirmation, actual: (if .confirmation.state=="locked" then $game.events[.confirmation.event] else null end)}' target/turn-s2.json
```

这个配置的两席都用 `tetrio_planner`，都允许看自己的来袭。左席关闭对手观测，右席开启。`policy.selection` 表示本手实际使用的选择模式。`policy.proposed`、`retained`、`compared` 与 `selected` 分别记录各战术在选招过程中的进度。最后看 `confirmation` 指向的结算，才能判断是否全消、实际送出了多少行。

```sh
target/release/aotaka play --match-config config/matches/jstris-book.toml --seed 42 --pps 0.5,0.4 --out target/turn-j.tmr
target/release/aotaka replay target/turn-j.tmr
jq '.diagnostics.right[0] | {turn, opening_proposal, selected, reason, confirmation, confirmed}' target/turn-j.tmr.config.json
```

Jstris 的记录按席位分别保存。`confirmed` 为实际结果，`projection` 为搜索时的预测。TBP 与 Worker 只在 `move_info.turn` 中给出建议，宿主随后发来的合法 `play` 才推进实走状态。

## 调用关系

| 环节 | 代码 | 责任 |
|---|---|---|
| 解析与绑定 | [配置入口](../../../src/config/mod.rs) · [分发](../../../src/config/run.rs) | 继承、CLI 覆盖、限制与校验完成后，每席由同一策略导出 `bindings`。这是生效配置的只读视图，不能再次作为覆盖字段。旧配置摘要不因增加诊断而改变。 |
| 共享接口 | [engine/turn.rs](../../../crates/engine/src/turn.rs) | `Binding` 指明规则、后端、基础样式、搜索预算和观测权限。`Request` 表示一手的可见输入，`Proposal` 记录建议，`Confirmation` 记录是否落锁及事件位置。 |
| Jstris | [Seat](../../../crates/games/jstris/src/configured.rs) · [搜索](../../../crates/games/jstris/src/search/configured.rs) · [主持对局](../../../crates/games/jstris/src/arena/controller.rs) | 先裁剪观察再进入 `jstris_beam`。使用同一席位的实际输入进行比对。裁判先结算两席，再写确认。 |
| TETR.IO | [赛季绑定](../../../crates/games/tetrio/src/configured.rs) · [选择](../../../crates/games/tetrio/src/planner/decision.rs) · [记录](../../../crates/games/tetrio/src/record.rs) | 两季共用规划器，保留赛季身份、输入和裁判。按席位和此前已锁手数关联裁判事件，分叉后重算链接。 |
| 消费 | [样本导出](../../../tools/lab/samples.py) | 先独立复验回放，再核对生效配置、手数、输入、盘面、来袭和落锁事件。拒绝将改手或错配的战术标签归给实走。旧归档仍走原校验。 |

### 数据与预算边界

- `turn.ply` 从 1 开始，作用域为当前席位。TBP 无可靠锁定序号的重同步会从本次会话重新计数。用对局、席位和手数关联实际记录，不能只凭动作字符串匹配。
- `turn.position` 保存规则、十列位板、含当前块的可见序列、Hold。它用于核对落点输入。时钟、动作权限、余袋、来袭包序、对手状态和战术进度未全部编码，不能作为跨手搜索缓存键。相同占格也不能代替旋消或按键证据。
- `turn.incoming` 为已知待收总量。`null` 表示无权限或信息不完整，`0` 表示已观测且没有待收。`binding.opponent` 是权限，`opponent_seen` 表示本次是否提供了对手视图。真实裁判始终保有完整状态。
- `turn.binding.search` 是该次请求的宽、深和微秒预算。`budget_us = 0` 不读取墙钟来建立截止时间。探查时显示覆盖后的宽深和零时限。两季的 `planned_width` 与 `planned_depth` 还会反映局面自适应，`turn.depth` 为返回结果的深度。
- `turn.source` 区分常规搜索 `search`、降级搜索 `reduced_search`、首层保底 `legal_reserve`、直落 `hard_drop` 和无计划 `no_plan`。是否命中专项看战术证据，是否触及时限看 `expired`。PCF 首步命中并不保证后续全消。
- `confirmation.state` 可为 `pending`、`no_plan` 或 `locked`。只有落锁时才有 `matched` 与从 0 开始的 `event`。Jstris 的索引指向本席诊断序列，TETR.IO 的索引指向全局 `events`。回放复验始终从实际输入重建，不调用 Bot 重新选招，也不把诊断当裁判依据。

### 旧答案何时失效

| 事件 | 处理 |
|---|---|
| 同一观察反复 suggest | 重新评估，不推进实走手数。固定工作量下可逐消息比较原生与 Worker。 |
| new_piece、tm_update、重新开局或结束 | 清除未确认建议。更新敌情可保留已知包作估算，仍需当次完整快照才能确认总量。开始新局或重同步时重建阶段。 |
| 宿主改变动作、发生涨行或已完成 PC | 只按真实合法锁定推进。不能继承失配的定式或四宽，PC 续接依实际全消与阶段判断。非法输入不推进时钟，等待新的 start。 |
| 分叉与截止 | 保留已经发出的输入，重新匹配新对局的锁定。窗口结束时尚未落锁的输入保持待定，不产生已落锁样本。 |

## 12.1 的 21 项架构与接口条目如何处理

| 条目 | 本次取舍 |
|---|---|
| CC-01、CC-02、CC2-01、KASUGAI-01、KASUGAI-02 | 拆开补块、观察变化、索招和实走。同步入口保留，未引入异步轮询、跨手后台计算、局中切换算法或软降中途改手。 |
| CC2-02、CC2-03、SOLD-01、SOLD-02、CLYS-02 | 直接沿用十列位板和各自裁判。新增可见结构核对与落锁关联。未移植完整搜索状态键、单步 ABI 或上游的状态归一规则。 |
| CC2-04、KASUGAI-03、KASUGAI-04、NANA-01、NANA-02 | 复用现有默认文件、样式引用和未知键拒绝，增加每席生效绑定。CC2 权重需要特征语义映射。未启用跨引擎载入或 TBP 扩展线程协商。 |
| CLYS-01、CLYS-03、ZXCL-01、ZXCL-02 | 保留现有旋消与输入验证，不自动写权重。未引入 zxcl 的四行反序表与外部表初始化，避免把不同半转权限下的可达性直接混用。 |
| ZETRIS-01、ZETRIS-02 | 保持宿主与搜索器分离，配置来源由宿主管理。未增设桌面样式编辑器。 |

主要设计依据为 [Cold Clear 的建议与实走分离](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/desktop.rs#L48)、[Cold Clear 2 的模式接口](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot.rs#L42)、[KasugAI 的事件划分](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/arena/src/agent.rs#L46)和 [s2-bot-lab 的分用途状态键](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src/state_key.rs#L29)。本阶段复用了本地已有移动、求解、对战与回放实现，未新增外部依赖。

## 本轮验证

验证基线为 `codex/stage11` 工作树的实际内容，含未提交文件。先在独立工作树构建并保存基线二进制，再修改与复验。两个工作树的初始提交均为 `5deb72a`，仅检出这个提交无法复原第十一阶段。

- 固定搜索工作量，种子 42。Jstris 使用 `jstris-pc`、`jstris-book`、`jstris-four-wide` 和 `jstris-cc`，PPS 为 0.5 与 0.4，四局各 162 次落锁，前后版本的回放文件逐字节一致。
- TETR.IO 使用 `s1-pc`、`s2-pc`、`s2-response`，PPS 为 3 与 4，窗口 480 帧，三局各 56 次落锁。前后版本的动作、事件与摘要相同。新引擎可复验这七份基线记录和对应的新记录，样本读取路径也逐手核对通过。
- 两季的单帧分叉覆盖“已有输入但无实际落锁”。S2 示例的第二个建议对应全局第一个事件，实际选择模式为 `Cadence`，说明动作和事件不能按数组下标直接配对。
- Rust 格式、工作区 Clippy、工作区发行版测试和 attack 测试通过。另跑了 TBP 子进程对局。Python 的 scripts、browser、tools/lab 测试通过。Node.js 24 下核对标准 Worker 和两个配置构建，包括关闭 PC 与使用 Cold Clear 定式的分支。
- 以上只验证路由、诊断、兼容性与选取的局面。其余默认忽略的长测没有全跑。没有据此判断对战强度、速度收益或限时对局的逐手一致性。
