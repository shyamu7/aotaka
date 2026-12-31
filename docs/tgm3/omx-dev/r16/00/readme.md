### R15–16 离线对照与严格交付

每局独占一个 `runtime::DeliverySession`，使用不复用的会话号。`deliver` 在规划前和发出前各取一次可信的锁定边界采样。即使同帧，`serial` 也须递增。计划外的按键变化须推进 `history_epoch`。首手确认队列为空才传 `Queue::Empty`，整批含尾帧接受后用 `Queue::Accepted(batch.id)`。缺少可靠历史或采样传 None。拒收、超时、错误或外部发送失败时停发并取消外部队列。确认清空后从新观测重算，已返回批次的锁边界不能重复发送。该接口无法撤回外部输入。见 tests/delivery_session.rs。

构建用 `cargo build --offline --locked --release --examples`。以下命令从 target/release/examples/ 下运行。

- `./delivery --check-chain trace.json` 用每手 30 秒上限检查连续交付逻辑。测 16667 微秒窗口用 `--chain`，两者均调用严格会话入口。
- `./pair a.json b.json` 复演同种子、模式、规则、考试与搜索预算的两条轨迹，允许不同策略。前缀按记录手数计算，含到期事件。部分回放也能通过，须另查终局。帧差为后者减前者，片尾单列。
- `./policy_pair new-dir ars-731058 srs-731058` 生成 Target 与 AvoidDoubleWell 两组回放。后者仅对 SHIRASE 涨行后多个单宽深井追加代价，旧版不能解析该新策略名。
- `./partial_das` 对照合成窗口。`Motion::partial_landings` 以旧段消行动画长度或零为中性前缀，late 再晚一帧。仅枚举当前块，可能丢点。`./window trace.json` 复查普通短窗非 Hold 手的同落格、同旋消提速机会，不将改动传播至下一手。两个候选都不会改变默认 CLI 选择。
