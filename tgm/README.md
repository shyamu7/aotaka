# TGM3 Ti 离线引擎

独立 Rust 工作区，目标为 Steam EXTRA 的 MASTER 和 SHIRASE。只需要本目录和 Rust 1.88+。源自父仓库 4ac2aee 中的 TGM 模型，保留 Ti 所需的几何、随机流、动作模拟和评级。直接依赖为 serde、serde_json。Aotaka 原命令和旧回放格式保持独立。

Windows 实机操作见 [Aotaka Launcher](LAUNCHER.md)。启动器提供常驻虚拟手柄、纯内存菜单导航和 WORLD / CLASSIC 对局接管，离线引擎可独立运行。

## 构建与复验

在本目录运行。依赖已缓存时可给 Cargo 加 `--offline`。

```sh
cargo build --release --locked
cargo test --release --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
target/release/tgm run shirase ars 42 3000 | target/release/tgm verify
target/release/tgm run ti-master srs 42 3000 --gm-exam | target/release/tgm verify
```

`run <ti-master|shirase> <ars|srs> <seed> <limit>` 从空场 0 级开始。ars 对应 CLASSIC，srs 对应 WORLD。上限为 1–10000 次选招，提前停下的回放也可以验证，完整通关须看 phase=Complete。标准输出是一份 Ti v1 JSON，可保存至新文件，再用 `tgm verify < trace.json` 复验。verify 按种子生成可见序列，逐手重放动作并比对事件、首次按键变化帧和最终状态，不调用搜索选招。它检查内部一致性，不能认证数据来源。旧版 Aotaka JSONL 仍由原程序读取。

- MASTER 普通局不预设资格。仅 `--gm-exam` 设置已登记、资格 MM、目标 GM 的模拟考试。结果不能证明实机认证。
- SHIRASE 默认使用 [Quad 四消优先](SHIRASE-POLICIES.md)，维护右井并优先留 I。用 `--target` 恢复原 Target 策略。`--race` 启用实验策略，按上涨后的井深、底行完整性和全场高度调整。几何上的通井仍需检验 I 能否到达。没有据此宣称提速。
- CLI 使用自适应搜索、当前块和三个可见预览、默认按键约束，未设置实际墙钟上限。种子和隐藏发块器仅在模拟及回放层可见。

## 运行时与边界

原有 `runtime::plan(obs, cfg, deadline)` 仍返回可检查的计划，要求启用 Controls。`deadline` 是调用方已预留传输时间的本地发出截止时刻。搜索前后和生成日程后均检查剩余时间，过期返回 Late。直接使用 plan 的调用方仍须自行复核。

需要发出前复核时使用 `runtime::prepare(obs, cfg, deadline)`，从 `Outcome::Ready` 取出一次性的 `Pending`，发出前调用 `pending.release(current, now, reserve)`。

- `current` 应重新观测同一锁定边界。完整 Position（含锁定时钟、Hold 和蓄力）、当前块及全部可见预览必须一致。按键按集合核对，顺序可变，Cw1 与 Cw2 分开。调用方检测到换局、漏采或中途按键变化时应直接丢弃，两个快照无法证明中间历史一致。
- `now` 是已处理的最后一帧，与 `Position::clock()` 同一绝对帧轴，不能早于锁定帧。`reserve` 是传输预留帧数。首次变化在第 54 帧且预留 1 帧时，最晚第 52 帧可发。无变化时到达帧最多等于末帧。溢出、过期、没有未来采样或快照失配均拒发。
- `Ok(Some(frames))` 只含 now 之后的绝对帧，发送端按帧调度，不补发错过的帧。`Ok(None)` 或校验错误均应丢弃并重新观测。调用会消耗 Pending，失败后也不能再次使用。

路线枚举在首次展开及随后每 8 个父状态前检查预算。中断时丢弃该批，首层可回退到已结算并经重放核对的候选，无候选时报告预算错误。深层保留上一完整层。掩码构建、单次展开、排序与复验仍会耗时，不能保证硬实时。

SHIRASE 550 级的合成回归中，右井上涨后两种旋转均能在干净井四消。隔一列有高 7 格的凸起（上涨前）时，6 帧入场延迟中将 lead 从 4 调至 5，两者均未枚举到 I 入井路径。几何评分不能保证可达，有限枚举未命中也不能证明无解。

`search` 的束层去重比较完整 Position、预览偏移和累计收益。底层路线枚举仍有状态上限和落点剪枝，不能保证保留所有同落点不同耗时的路径。逐帧模型暂按保守的旋转输入、入场松键重蓄、先旋转后横移处理。A/C 独立边沿、上涨时点、首帧重力和 Windows 真实延迟仍需校准。

规则来源见父仓库 docs/tgm-steam.md、[Ti 规则整理](https://tetris.wiki/TGM3) 和 [HBM 实战笔记](https://gist.github.com/hebo-MAI/04cef2784552fb7ce084afcc58370def)。程序没有接入 Steam，不采集游戏状态或发送系统按键。


### 连续调度与回放测量

在同一台机器的离线模型中，若上一手锁定时仍按着键，第一帧通常必须松键。预留 1 帧传输就可能错过这次变化，哪怕搜索瞬间完成。可以在发出上一手时使用 `pending.dispatch(current, now, reserve, previous)`。第一次传入 None。

1. 成功时得到 `Dispatch`。按绝对帧执行 `frames`，用 `choice` 复核预测。下一次有入场延迟且不会在入场前结束时，末尾另含一帧中性输入。仅当整批已确认排队才保留 `tail`。没有确认或排队后取消时应丢弃，外部队列也必须作废。
2. 下一手在锁定边界采样，`held` 仍是锁定时真实按键。把上次的 `tail` 作为 previous 传回。预测局面、当前帧、锁定按键与日程首帧必须匹配，才能省去已经排好的松键帧。调用方负责观测连续性和队列确认，凭据本身不能证明设备执行成功。实际帧已经前进时重新观测，不重发。
3. 没有入场延迟时不能预排未知的下一手。测量工具在开局和转入片尾时明确使用同帧路径（reserve=0）。如果实际通道需要至少一帧，必须照实传入并接受拒发，不能把这类样本计作一帧余量成功。

```sh
cargo build --offline --release --locked --example delivery
target/release/examples/delivery --timed trace.json
target/release/examples/delivery --chain trace.json
```

先独立 verify，再逐手重建。默认只检查日程。`--timed` 单手探测，保持 1 帧预留。`--chain` 连续重算，使用记录的策略与搜索参数，在有入场窗口时预留 1 帧。逐手校验选招、事件和发出的日程，超时或分歧即报错。两种测量均使用本地 16667 微秒窗口，计时包括 prepare 和发出前复核，不含设备传输。带墙钟预算的搜索可能因调度而无法精确重现。CSV 依次为文件、从 0 开始的手序、重力（1/256 格）、入场帧数、零预留可发、一帧预留可发、理论预排可发、结果、微秒。skip 包含未计时和片尾到期。仅用于受控路径名，不含设备 I/O。

### Windows 接入边界

当前仅有本地 Rust 模型。适配器须提供可靠的同局标识、连续绝对帧、真实按键历史、完整锁定局面与可见块。无法确认时停发。应分开记录采样、规划、排队、游戏实际采纳的帧和时间，用 [QPC](https://learn.microsoft.com/en-us/windows/win32/sysinfo/acquiring-high-resolution-time-stamps) 一类单调计时设施实测抖动和余量。Windows [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) 的返回数量不能证明游戏在哪一帧采纳输入。校准前不假定零延迟、独立旋转边沿或真实 DAS/ARR。没有在 Windows、Steam 或实际控制器上验证。

### R15–16 离线对照与严格交付

每局独占一个 `runtime::DeliverySession`，使用不复用的会话号。`deliver` 在规划前和发出前各取一次可信的锁定边界采样。即使同帧，`serial` 也须递增。计划外的按键变化须推进 `history_epoch`。首手确认队列为空才传 `Queue::Empty`，整批含尾帧接受后用 `Queue::Accepted(batch.id)`。缺少可靠历史或采样传 None。拒收、超时、错误或外部发送失败时停发并取消外部队列。确认清空后从新观测重算，已返回批次的锁边界不能重复发送。该接口无法撤回外部输入。见 tests/delivery_session.rs。

构建用 `cargo build --offline --locked --release --examples`。以下命令从 target/release/examples/ 下运行。

- `./delivery --check-chain trace.json` 用每手 30 秒上限检查连续交付逻辑。测 16667 微秒窗口用 `--chain`，两者均调用严格会话入口。
- `./pair a.json b.json` 复演同种子、模式、规则、考试与搜索预算的两条轨迹，允许不同策略。前缀按记录手数计算，含到期事件。部分回放也能通过，须另查终局。帧差为后者减前者，片尾单列。
- `./policy_pair new-dir ars-731058 srs-731058` 生成 Target 与 AvoidDoubleWell 两组回放。后者仅对 SHIRASE 涨行后多个单宽深井追加代价，旧版不能解析该新策略名。
- `./partial_das` 对照合成窗口。`Motion::partial_landings` 以旧段消行动画长度或零为中性前缀，late 再晚一帧。仅枚举当前块，可能丢点。`./window trace.json` 复查普通短窗非 Hold 手的同落格、同旋消提速机会，不将改动传播至下一手。两个候选都不会改变默认 CLI 选择。

严格会话还检查零入场等待时的跨手边沿。上一锁仍按住同向旋转、上下冲突或直接横向反转时，若首动作不合法则返回 NoAction。旧回放按单手语义验证，verify 通过不保证连续可发。

### R18–19 新局与候选

在上述 examples 目录运行 `./delivery --fresh shirase srs 91762031 replan 0`。标准输出只写可复验的新局 JSON，标准错误写每手锁数、绝对帧、搜索是否截断、整次会话调用微秒和改道分类。失败返回非零，保留首个失败信息。模式为 normal、exam、shirase 或 race，规则为 ars 或 srs。上限 3000 手，终局包含顶出，须另查 grade 和 phase。换用 `--check-fresh` 只核对逻辑。

- 省略最后两项等同 strict 0。replan 使用 `DeliverySession::with_replan(id)`。零 ARE 首键冲突时尝试调整等待或取消旋转，要求完整 Lock 相同。否则从真正排入首帧的中性输入继续搜索，先匹配格子，再按重合度和活动时长选择。Hold 冲突不改道。equal 保留完整 Lock，cells 仅同格，alternate 改落点。只接受刷新、按键、队列、时限均通过的批次。replaced 仅诊断。
- sprint 在 replan 上选择 Sprint 或 SprintRace。仅 SHIRASE 主游戏无洞且最高不超过 8 时增加路径和下一次入场时间的成本。旧版不识别这两种回放策略名。最后一项为 `with_search_reserve_us` 的微秒数，正数提前停止首搜，零为原逻辑。均不延长交付截止。
- 每手 16667 µs 从调用 deliver 前到返回，包含两次模拟采样路径，不含外部传输、日志、模拟推进和复验。没有批次时，expired 仅记录本次规划已确认过期且不消耗方块的提案，禁止执行。none 必须由裁判独立确认出生前到期或顶出，否则停发报错。离线 verify 不证明真实按键已采纳。

外部五例回归 `probe_edges` 需把 TGM_R15 指向含 tgm-91762031、tgm-91762032 的 R15/00 目录。运行 `cargo test --release --locked --offline --test replan -- --include-ignored --nocapture`。每处先断言原拒发及同格恢复，再独立报告 10 对 16667 µs 探针。逻辑测试通过不代表探针全部准时。

## 上游策略与输入对照

开发规则时先看 [MASTER 与 SHIRASE 数值及实机核对清单](../docs/tgm3/ti-rule-checks.md)。

`--poochy` 在 Target 上启用部分蓄力搜索和 20G 地形评分，可与 MASTER 的 `--gm-exam` 合用，不能与 `--race` 合用。运行示例见下，输出路径请选用新文件。

```sh
target/release/tgm run ti-master ars 42 3000 --gm-exam --poochy | target/release/tgm verify
target/release/tgm run shirase srs 42 3000 --poochy > target/poochy-srs-42.json
cargo run --offline --release --locked --example charge_audit < target/poochy-srs-42.json
```

- [PoochyBot](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/net/tetrisconcept/poochy/nullpomino/ai/PoochyBot.java#L1704) 的 calcValleys 已移植到 [poochy.rs](src/poochy.rs)。按 I、J、L 需求估算地形代价，保留右井，限制指数惩罚。thinkMain 的三档消行权重按四消 200 分缩放，取整后叠加在原奖励上。只在普通游戏的 20G 阶段应用。入场搜索在所有有采样约束的阶段允许未蓄满 DAS 的横移，沿用逐帧 IRS、IHS 和路径复验。
- [Tracking](src/runtime/tracking.rs) 是可选的逐块反馈接口。锁定时调用 start，入场后用 update 提供从该边界开始的完整实际按键历史、当前帧方块和截止时间。历史及姿态吻合时沿用计划，实际按键偏差能解释姿态时从已消耗的帧继续搜索。先取消旧队列，再使用 pending 的未来帧。无法解释的姿态、已确认历史变化、超时或锁定都须停发。换局或下一块必须重新建立跟踪。调用方负责采样、队列撤销及发出前复核。离线 run 没有外部输入反馈，不会模拟漏键。
- [Cambridge Marathon A3](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/marathon_a3.lua) 的 COOL、REGRET、普通与隐形卷轴加分和 [Survival A3](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/survival_a3.lua) 的上涨阈值用作回归对照。COOL 绝对上限处 Cambridge 用严格小于，本地保留含等号判定。bone_blocks() 从 SHIRASE 1000 级起提供骨块显示标记，不改变碰撞。1300 级继续使用已有大方块模型。
- [Classic3 和 StandardGIZA](https://github.com/nullpomino/nullpomino/tree/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-run/config/rule) 用作输入对照。charge_audit 先验证回放，再统计横移按住期间允许蓄力的样本数。Classic3 排除消行动画及 ARE 末帧，StandardGIZA 包含两者。该统计不推断实际横移次数。旋转回归覆盖 ClassicPlus 的贴地 I 踢和 StandardSymmetric 的八组 I 踢顺序。保留本地 CLASSIC 水平 I 踢优先级，未把任一配置等同于 Steam。
- 上游许可随源码保存在 [licenses](licenses/) 中。分发二进制时一并提供 Cambridge、NullpoMino 和 NullNoname 的许可及声明。

### 种子 42 离线复验

同一自适应配置，选招上限 3000，无墙钟限制。每格为当时的默认 Target 与 Poochy 的主游戏帧数，均完成卷轴并通过 verify。MASTER 使用模拟 GM 考试。每组仅一个种子，未测实机延迟或长期成功率。

| 模式 | CLASSIC | WORLD | 两策略评级 |
| --- | --- | --- | --- |
| MASTER | 14255 / 14244 | 14081 / 14157 | GM |
| SHIRASE | 10793 / 10429 | 10227 / 10092 | S13 |
