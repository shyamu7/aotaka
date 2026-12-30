# 14.7　外部对手、候选验证与故障恢复

适用范围为本地可信 TBP 子进程。Jstris 和 TETR.IO 两季共用 [客户端](../../crates/protocol-tbp/src/client.rs)及[候选验证接口](../../crates/protocol-tbp/src/candidates.rs)。落点可达性由各自的裁判复核。可执行文件和外部配置目录只来自调用者，回放不会启动对手。

## 会话与兼容性

启动时收取 `info`，发送 `rules` 并等待 `ready`。对手在 `info.features` 数组中声明可选能力。下表名称均为本地扩展，不属于 [TBP 基础协议](https://github.com/tetris-bot-protocol/tbp-spec)。

| 能力 | 生效条件 | 处理方式 |
|---|---|---|
| `aotaka_tetrio_s1` | 接入 S1 外部对手时必须声明 | 发送 `ruleset = tetra-league-s1`，阻止把仅支持 S2 的程序误接到 S1 |
| `aotaka_request_id` | 对手支持请求编号 | 在 `suggest` 中发送递增的 `tm_request_id`，要求 `suggestion` 原样带回。丢弃更旧的编号，不能延长时限。缺失和未来编号都报错 |
| `aotaka_candidates_all` | 要求检查整组候选 | 按原排名收集经过本地复验的可执行路径，记录非法及重复项，默认采用首个合法项 |
| `aotaka_candidates_strict` | 优先于 all | 整组逐条验证。任何无效项、重复路径或仅等价的旋消声明都会使本次决策失败 |
| `aotaka_restart_once` | 仅发生断管或输出流关闭 | 一场至多重启一次。用原路径和参数重新握手，核对名称、编号和验证模式，恢复完整公开局面，再请求新建议 |

没有扩展声明时保留首个合法项即停的策略。传统 TBP 不含回合编号，客户端会拒绝请求前已收到的建议，但无法证明请求后才到达的无编号消息属于哪一手。

## 可见信息与候选

- [Jstris](../../crates/games/jstris/src/opponent.rs) 校验盘面、Hold、连击和 B2B、旧预览后缀及揭示后的余袋状态。全部符合时发送 `play` 和所需的 `new_piece`，失配则发送 `stop` 后重新 `start`。同一手准备与取建议之间观测变化会被拒绝。候选按四分之一转许可查找同格同旋消落点，并用独立路径重放和锁定检查复核。
- [TETR.IO](../../crates/games/tetrio/src/rival.rs) 每手发送新快照，最多六个可见块。按赛季转换垃圾到达时间，隐藏对手时省略对手观测。每个候选从当前帧重新检查输入，计入 Hold 帧、节拍、锁定和本季旋消规则。S1 对非 T 块不使用 S2 的旋消分类。S2 在非严格模式沿用零消行不影响计分的旋消等价处理。
- 明确给出的 `hold` 必须为布尔值且与实际可用块一致。缺省时按当前块和目标块是否不同推断。最多接收 64 项，超过上限整组拒绝。候选顺序从 0 起，重复按本地实际输入去重。对手给出的任意文本、路径或评价不能替代本地证据。
- `candidate_audit` 提供模式、合法排名及被拒排名和原因。两季对局在外部决策详情记录，Jstris 按调试开关写入事件。外部首项的击杀、爆发和目标信息不能套用到后续候选。

## 故障边界

每行回复最多 1 MiB，包含换行。输入和输出分别通过有界通道处理。单次读写等待上限 5 秒。一次协商重启会重新经过握手和同步，整次恢复耗时可能超过单次等待上限。无效 JSON、错误消息、协议错序、请求编号异常和超时都关闭原会话。没有有效候选时，空列表保留弃权语义。Jstris 非严格模式全非法候选按原策略弃权，两季全非法非空列表报错。无效候选不会触发进程重启。

## 来源与验证

- [Cold Clear 的协议入口](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/tbp/src/lib.rs#L68)保留传统建议及播放语义。[KasugAI 的扩展](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/bot/src/main.rs#L10)说明候选附属信息依赖原排名。
- [SOLD 的完整候选验证](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/cc2-s2-final-placement-candidates.mjs#L36)提供上限、记录后跳过、严格失败和局部复验缓存的对照。这里使用本地真实输入作为重复判据。
- [模拟对手](../../crates/protocol-tbp/tests/fixtures/rival.py)在测试中产生陈旧编号、畸形帧、进程退出、超时和可恢复的首次中断。默认模式仅用于空盘首手的固定样例，不是完整外部策略。

从仓库根目录复验。

```sh
cargo test --release --offline --locked -p aotaka-protocol-tbp
cargo test --release --offline --locked -p aotaka-jstris opponent::
cargo test --release --offline --locked -p aotaka-tetrio rival::tests
cargo test --release --offline --locked --test debug --test s2_replay
```
