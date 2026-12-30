# 第十四阶段　落点、执行与对战系统

范围为 Jstris、TETR.IO S1 和 S2 的本地模型。原有搜索和策略继续选择目标。新增的执行入口可单独检查落点、按实际操作恢复路径。协议扩展由调用者显式请求，外部对手扩展按能力协商。其余配置默认保持原样。

| 专题 | 可用能力 | 验证与材料 |
|---|---|---|
| 14.1 落点生成 | 快速和完整枚举，按四格和旋消类型去重，逐条重放 | [Jstris](jstris.md) 对照深层位板和独立逐格搜索，[两季](tetrio.md) 对照短输入穷举 |
| 14.2 路径和时间成本 | Jstris 比较输入、软降距离和分段，S1/S2 比较帧数、按键、软降帧 | [四种模式对照](paths.py)和[两季代价测试](../../crates/games/tetrio/src/movement/execution_tests.rs) |
| 14.3 姿态和执行偏差 | 由实际前缀或活动姿态恢复，逐键发出和确认，Hold 单独确认 | [控制器](../../src/execution.rs)和[真实进程测试](../../tests/stage14.rs) |
| 14.4 涨行和紧急恢复 | 校验新旧盘是否只差单孔垃圾，平移并复验目标。失配则限额重选并检查可见后继的出生 | [Jstris 处理](jstris.md)与[两季处理](tetrio.md) |
| 14.5 迟到预览 | 批量补块、更正、版本校验、末块预计算和按观察复用 | [会话示例与来源](preview.md) |
| 14.6 对战与回放 | 明确三套时钟、攻击、抵消、可见信息和回放边界，补齐 S1 直接对战 | [结算对照及复盘命令](battle.md) |
| 14.7 对手协议 | 复验候选列表、编号、故障分类及可协商的一次重启 | [能力与限制](protocol.md) |

## 直接试用

从仓库根目录运行 `cargo build --release --locked --offline`。`execute` 的标准输入和输出每行一个 JSON，输入每行至多 256 KiB。下例先给出中心硬降的目标，随后宿主发现实际已经左移一格并涨了一行，旧硬降的回执晚到。

```sh
target/release/aotaka execute <<'JSON'
{"type":"begin","rules":"tetrio-s1","board":[0,0,0,0,0,0,0,0,0,0],"queue":["T","I"],"target":{"cells":[[3,0],[4,0],[5,0],[4,1]],"spin":"none"}}
{"type":"replan","revision":1,"rules":"tetrio-s1","board":[0,1,1,1,1,1,1,1,1,1],"queue":["T","I"],"prefix":"L"}
{"type":"ack","revision":1,"key":"H"}
{"type":"ack","revision":2,"key":"R"}
{"type":"ack","revision":3,"key":"H"}
JSON
```

预期输出按顺序为 `H`、`R`、`stale revision`、`H`、`await_lock`。后者表示按键已确认完毕，仍须由宿主核对实际落锁。程序不会向游戏发送按键，也不会替裁判推进局面。

- 仅求解时省略 `type` 或使用 `plan`，可以在活动期间查询。`board` 从左至右十列，最低位为底格，最多 40 行，满行须先消除。`queue` 含当前及至多五块公开预览，也可以只给 `piece`。目标用四格和 `spin` 指定。`enumerate=true` 列出候选，`trace=true` 给出选择路径的姿态。
- `begin` 只发下一键。`swap=true` 请求先 Hold，空 Hold 必须可见第二块。`allow_hold=false` 拒绝交换。`hold` 键回执还需包含交换后的 `piece` 与 `hold`。两季交换占一帧。重复、过期或未确认回执不能前进。
- `replan` 需同一活动块及赛季，提交当前棋盘、可见队列、从该块出生开始的实际前缀或当前姿态。旧棋盘与目标自动继承。换盘后无法准确复原前缀时给出真实姿态。版本有效的新观察会废弃旧路径，恢复失败需重新 `begin`。`cancel` 也需要当前版本。
- 对路径结果检查 `verified`、`matched`、`next_safe` 和 `stop`。仅 `verified=true` 表明路径通过本地动作重放。`matched=false` 可能已替换原目标。`next_safe=null` 表示未提供可见后继。若不能接受替换，应先 `plan` 再决定是否启动。`budget_us` 限制寻路，不提供端到端硬实时保证。两季 `complete` 还受帧、节点和快照上限约束。

## 复验记录

从上一阶段工作树的 release 程序取对照。命令在本阶段根目录执行，路径可换为同一基线的独立可执行文件。

```sh
cargo fmt --all --check
cargo clippy --workspace --offline --locked --all-targets -- -D warnings
cargo test --workspace --release --offline --locked
cargo test --release --offline --locked --test local -- --ignored
cargo test --release --offline --locked -p aotaka-jstris moves::tests:: -- --ignored
cargo test --release --offline --locked --features attack --target-dir target/offense
python3 -B docs/stage14/paths.py
PYTHONPATH=. python3 -B docs/stage14/verify.py ../stage13-plus/target/release/aotaka
python3 -B docs/stage13/verify_dag.py
```

- 工作区常规测试 630 项通过、16 项按标记忽略。另跑 3 项本地回放和对战、2 项落点差分均通过。根包 attack 配置 236 项通过、5 项忽略。Python 的 scripts、browser、tools/lab 共 186 项通过。不同构建包含重复测试，分别报告。
- Jstris 默认 Worker 及八种配置与原生进程对照通过，含定式、宽度、评价、战术、决策、PUCT、DAG 和无 PC 配置。两季验证使用本地原生程序。未连接在线对战。
- 七个默认模板固定种子 42。四个 Jstris 模板各 162 次锁定，三个两季模板各 56 次锁定。共 816 次，配置摘要、动作、结算与结果和基线一致。另跑 DAG 三种采样与多线程复核，单线程共观察 342 次决策。上述检查衡量兼容性，不估计胜率。
- Jstris 当前姿态恢复仍采用本地几何规则。TETR.IO 逐帧模型每帧一个操作。紧急重选只看当前落点和可见后继出生。末块预计算限 Jstris 同步配置席。旧版无请求编号的外部消息仍可能在新请求后迟到。这些边界在各专题中分别列明。
