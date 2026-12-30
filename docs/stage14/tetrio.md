# 14.1–14.4　TETR.IO S1 和 S2 逐帧寻路与恢复

[执行入口](../../crates/games/tetrio/src/movement/execution.rs)接收活动块与可见局面，调用已有 [Flight 物理](../../crates/games/tetrio/src/physics.rs)。它单独验证当前块剩余动作，不推进整局对战时钟。原有两季规划器、出招策略和回放恢复入口继续使用原来的路径。

以下请求从左移一帧后的 T 块出发，场地底部多出一行垃圾。原目标平移后，返回的剩余输入为 `RH`，不重复已执行的 `L`。列从左到右，底格为第 0 位，坐标以左下角为 (0, 0)。

```json
{"rules":"tetrio-s2","piece":"T","before":[0,0,0,0,0,0,0,0,0,0],"board":[0,1,1,1,1,1,1,1,1,1],"prefix":"L","target":{"cells":[[3,0],[4,0],[5,0],[4,1]],"spin":"none"},"mode":"complete","max_frames":4,"trace":true}
```

## 落点与代价

| 字段 | 行为 |
|---|---|
| `rules` | `tetrio-s1` 只承认满足角和踢墙要求的 T 旋，`tetrio-s2` 同时按本地 All-Mini+ 规则判定不可移动旋消 |
| `mode=fast` | 使用已有的压缩状态 BFS，优先找到能执行的动作，无全局最优性保证 |
| `mode=complete` | 在剩余帧数内按物理状态逐层展开，包含等待、长按、原地 O 旋、自然锁定与硬降。按格子和赛季旋消类型去重 |
| `mode=auto` | 默认。只求较快的帧路径时先用 fast，未找到安全目标且预算尚足时追加 complete。请求枚举或按键、软降优先时直接用 complete |
| `cost` | `frames` 依次最少帧、输入、软降帧。 `inputs` 按输入、帧、软降帧排序。 `soft` 按软降帧、帧、输入排序 |
| `enumerate`、`trace` | 前者输出每个已验证落点的后缀，后者输出选定后缀逐帧的姿态和是否锁定 |

每帧使用一个动作。大写 L、R 分别是左右单击，小写 l、r 是长按，C、A、F 为顺转、逆转、半转，S 是软降，H 是硬降，点号为等待。连续相同长按动作和连续 S 各计一次按键，等待不计按键。路径中 S 是软降，Hold 在调用方单独处理。检索范围不含亚帧操作或一帧内的组合按键。即使在 complete 模式，只有 `complete=true` 才表示该帧限内已遍历完整，`optimal=true` 还要求命中目标。

`handling` 支持 das、arr、dcd（十分之一帧）、sdf（1–40 或 41 瞬降）、lock_delay（帧）、reset_limit、allow_180、inclusive_delay 和 fixed_gravity（千分之一格每帧，省略时 S1 固定 20，S2 使用联赛重力曲线）。帧间操作遵循现有物理模型，单键编码不产生一帧内方向与旋转同时按下的 DCD 事件。

## 执行中恢复与应急

- 从出生位置恢复时提供起始帧 `start_frame`、可选的 `clutch` 与已执行的 `prefix`。前缀包含非法输入或已经锁定时拒绝继续控制。
- 从真实观察恢复时使用 `pose`，与非空前缀互斥。可直接回送上次结果的 `pose`，或未锁定的 `trace[i].pose`。最低要求为 x、y、r、frame、fall、lowest、contact、resets。r 为北东南西对应 0–3，fall 的单位是六百万分之一格，contact 和 held 的单位是十分之一帧。direction 取 −1、0、1。需要保留输入历史时一并提供 held、direction、soft、rotations、rotation_resets、kicks 和 last。缺省历史按零或无旋转证据处理，不会推测之前的输入。最后旋转记录由方向字符和踢墙偏移组成，必须通过首个合法踢墙验证。
- `before` 代表目标原来所在的场地。只有新盘保留全部原块且新增的每行恰有一孔时才上移目标。用前缀恢复时先在旧盘上逐帧回放，新盘上不猜测活动块被推高了多少，若活动块已经重叠就要求提供真实姿态。旧盘旋转证据不能直接用于变化后的场地。
- 场地不等价、目标不可达或预览下一个块会出生受阻时，优先保留能让已知下一块出生的候选，再看是否命中目标和局面风险。该检查基于消行后的当前场地，未包含未来来袭。预算不足时仍能返回已逐帧复验的硬降。如果全部候选均无法保护已知下一块，`next_safe=false`，不能据此推断存活。
- `max_frames` 为剩余 1–120 帧，默认 12。默认 `max_nodes=60000`、`max_bytes=8388608`，按存储的节点及其物理快照计费，未计索引、路径、结果 JSON 和分配器开销。两种搜索共享额度。原生 `budget_us` 为协作式搜索时限，0 表示不限时，无法保证硬实时。WASM 仅支持固定工作量。

[Zetris 等价盘目标修正](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L572)和[当前姿态寻路](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L784)用于确定恢复顺序。节点和快照预算参考 [SOLD 单键控制器](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/triangle/engine-frame-move-generation.mjs#L13)。本地实现复用已有物理和判定，不引入这两个项目的运行时依赖。

## 校验与成本

[差分测试](../../crates/games/tetrio/src/movement/execution_tests.rs)对七种块、两组场地和重力分别枚举 1–4 帧的 155540 个输入串，逐个从出生回放。对照 complete 返回的格子、旋消及最小帧、按键和软降帧代价，无差异。这一对照独立于搜索和剪枝，双方共用 Flight，无法证明物理本身与线上完全一致。另测姿态往返、两季旋消差异、涨行、下一块出生保护、时钟异常和预算回退。

Apple M1 原生 release 单次短测，空盘 T 向左到墙，帧限 5，每种模式预热 1 次后重复 100 次，含请求解析与结果值构造，不含进程启动和串行化。fast 每次 153 个节点、8568 字节快照，100 次共 3927 微秒。complete 每次 1568 个节点、87808 字节快照，100 次共 90495 微秒。此例只说明两种检索范围的代价，不能代表对战平均延迟。

```sh
cargo test -p aotaka-tetrio --offline --locked --release movement::physics::execution -- --nocapture
```
