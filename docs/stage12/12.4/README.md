# 12.4　搜索、性能与时间管理

三套配置搜索现在可以先用窄束搜到目标深度，再逐轮加宽。时限到达或额度不足时，保留已经完成的结果。默认仍按原宽度搜索，旧模板无需迁移。[八个项目的 29 项能力逐项核对](coverage.md)列出 90 处上游源码入口和各项边界。

## 如何设置

在 [默认配置](../../../config/default.toml) 取消 `[search]` 及需要的字段注释，或在单独的 Bot 配置中继承默认文件。下面的数值用来复核计数，不代表最优参数。

```toml
schema_version = 1
kind = "bot"
extends = "../default.toml"

[search]
width = 6
depth = 2
initial_width = 2
max_expansions = 13
budget_us = 0
```

此例适合保存到 `config/styles/`。也可在本地研究台选择“新建实验 → 自定义双席战术与搜索 → 搜索、定式与对手设置”，分别编辑两席，校验后再运行。

| 设置 | 约束 | 生效方式 |
|---|---|---|
| `search.initial_width` | 0 到 `width` | 0 固定宽度。正值按倍增加宽，最后一轮恰好到上限，例如 2、4、6 |
| `search.max_expansions` | 0 到 4294967295 | 0 不额外限制。正值限制一次决策所有轮次合计的主束父节点数 |
| `limits.max_expansions` | 对局模板的 `[limits]` 中设置 | 非零时取席位额度与公共上限中较小的正值。对两席分别生效，不能将更低的席位额度提高 |
| `search.budget_us` | 0 到 60000000 | 0 不启用墙钟。所有轮次共用同一个软截止时间，WASM 配置仅允许 0 |

两个新增字段均可用 `--set` 覆盖。显式设 0 会撤销继承的席位设置，对局上限仍生效。零值在序列化时省略，[配置解析器](../../../src/config/mod.rs)在编辑和比较两席时补齐零值。原有模板的行为摘要与回放头保持兼容。

## 一手是怎样计费的

[公共预算](../../../crates/engine/src/turn.rs)把一个待展开的父局面计为一个名额，包含直接放与 Hold 的所有候选。先判断本层的所有父节点能否一次性获准，再派发计算。余额不足时整层不启动。已派发的层遇到软截止仍计入预扣数，未完成的结果不替换已交付动作。

以宽度 2、4、6，深度 2 为例。首轮展开根和两个父节点，花 3 个名额。后面两轮命中同一根，各花 4 和 6 个。候选充足时，总额 13 恰好完成，`exhausted=false`。额度改成 4，第一轮后只剩 1，不够下一整层，交付宽度 2、深度 2，`expansions=3`、`exhausted=true`。若实际存活父节点较少，按实际数量计。

- [Jstris](../../../crates/games/jstris/src/search/configured.rs)缓存同一手的首层候选和战术标记，后续加宽重新选取保留项。首步结算结果供评分和动作记录共用。第一层先保留能通过出生检查的普通动作，再做战术提案。深度为 1 时无需重复加宽。
- [S1 和 S2](../../../crates/games/tetrio/src/planner.rs)复用同一请求、相同可见序列下的逐帧根落点及投影。按 32 个父节点分批，按父序合并。每轮重新计算战术和评分，[最终交付](../../../crates/games/tetrio/src/configured.rs)优先较深的完整结果，同深度先保留非回退解，再比较有效宽度。复盘探针记录交付轮的路径。
- [Jstris TBP 与 Worker](../../../crates/games/jstris/src/configured.rs)重复索招时，完整公开观测与待确认解一致就复用原答复，计数仍描述生成这份答案的那次搜索。比较范围包括棋盘、Hold、可见序列、余袋、连击、旋转权限、垃圾包时序、双方时钟及允许观察的对手状态。实际落锁、重新同步、追加块、显式更新、停止或非法请求会使旧答案失效。改变观测重新搜索时会获得新的请求预算。

以上名额不包含 PCF、定式、附加战术求解、对手估计或动作寻路。限额 1 也可能枚举许多合法落点。`budget_us` 是协作式时间检查，无法保证在指定微秒内返回。保底动作、当前计算批次及调用开销都可能使实际耗时超过预算。没有引入后台线程或读取隐藏块序。

## 如何复验

从工作树根目录执行。再次录制时改用未占用的输出路径。

```sh
cargo build --release --locked
target/release/aotaka play --match-config config/matches/s2-pc.toml --seed 42 --pps 3,4 --frames 90 --set left.search.initial_width=2 --set left.search.max_expansions=4 --out target/budget-s2.json
target/release/aotaka s2-replay target/budget-s2.json
jq '.decisions[0] | {work,depth,expired,confirmation}' target/budget-s2.json
target/release/aotaka play --match-config config/matches/jstris-book.toml --seed 42 --pps 0.5,0.4 --set left.search.initial_width=2 --set left.search.max_expansions=3 --out target/budget-j.tmr
target/release/aotaka replay target/budget-j.tmr
jq '.diagnostics.left[0] | {work,depth,turn,confirmation}' target/budget-j.tmr.config.json
```

`work.width` 是交付束宽，`passes` 是尝试轮数，`root_reuses` 是复用根层的次数。`stop=max_expansions` 表示余额不足下一层，`deadline` 表示到达软时限。是否真正用时超限看 `turn.expired`，是否实际执行看 `confirmation`。J 的 `nodes` 与两季的 `expanded` 统计口径不同，跨规则不要直接比较。

## 本轮实测

- 12.3 与 12.4 的默认配置对照使用种子 42。Jstris 的 pc、book、four-wide、cc 四组均为 0.5 / 0.4 PPS，共 648 次落锁，输入、占格、旋消、时刻及结算一致。S1 PC、S2 PC、S2 response 三组均为 3 / 4 PPS、480 帧，共 168 次落锁，动作、事件及摘要一致。七组配置摘要也一致，12.3 录制可由新程序复验。
- 研究台通过浏览器实际运行并复验三局。Jstris 首层及后续父节点用完 3 个名额，S2 在 3 / 4 停止并保留宽度 2，S1 用满 13 / 13 完成宽度 6。三局均在回放页看到了对应的逐手诊断。
- 单线程 Jstris TBP 使用两版 Release 常驻进程、`config/styles/no-pc.toml`、宽度 12、深度 2、无墙钟。用 [latency.py](../../../scripts/latency.py) 的 `openers()` 生成空盘六块预览，Python `random.Random(42).sample(list(openers()), 128)` 取样，前十项另作预热。每组轮换两进程调用顺序，先发送 start 和 suggest，再重复 suggest，最后 stop。测量写入至读到完整应答行的本机往返时间。128 组的首手目标与输入全部一致。

| 请求 | 12.3 中位数 / P95（毫秒） | 12.4 中位数 / P95（毫秒） |
|---|---:|---:|
| 首次索招 | 0.2351 / 0.2880 | 0.2384 / 0.2900 |
| 观测不变，重复索招 | 0.2071 / 0.2536 | 0.0207 / 0.0279 |

重复请求能省去再次搜索。首次请求没有显示提速。此样本仅含空盘开局，不能据此推断中盘延迟、整局吞吐或胜率。

工作区 Release 测试 492 项通过、16 项默认忽略，另跑 5 项相关忽略测试。`attack` 构建 223 项通过，其中确认其不接受 Jstris 配置模式。Python 162 项、网页 17 项、TypeScript 构建、格式与 Clippy 检查通过。默认 Worker、关闭 PC、启用定式及带工作量上限的四组原生和 Worker 对照均通过。
