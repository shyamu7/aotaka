# 第十三阶段 · 三套对战规则的可选搜索

Jstris、TETR.IO S1 和 S2 的双席配置共用探索器。原有束搜索仍是默认值，也是最终出招的依据。探索器可提出一个首手，规则侧从主搜索中找到相同输入和完整后续路线，再检查安全、战术和决策约束。只在通过检查并实际改选时标 `applied=true`。本阶段没有引入神经网络。

[13.11–13.15 补充与实测](dag.md) · [默认配置](../../config/default.toml) · [可选风格](../../config/styles/exploration.toml) · [八个项目逐项对照](coverage.md) · [对局复验脚本](verify.py)

## 使用

在工作树根目录执行。以下命令只改本次左席，右席沿用模板。第二次运行需换输出文件名。

```sh
cargo build --release --locked
target/release/aotaka config --match-config config/matches/s2-pc.toml --set left.exploration.algorithm=multi
target/release/aotaka play --match-config config/matches/s2-pc.toml --set left.exploration.algorithm=multi --seed 42 --frames 240 --out target/s2-multi-42.json
target/release/aotaka s2-replay target/s2-multi-42.json
```

也可将下列配置放进单独的 bot 文件，按 [范例](../../config/styles/exploration.toml) 继承默认文件，再将对局模板中的 `bot` 指向该文件。研究台的双席模板提供“探索算法与跨手缓存”分组，后台开关仅在原生 TBP 配置中提供。

```toml
[exploration]
algorithm = "auto"
width = 6
horizon = 8
branches = 3
expansions = 32
simulations = 64
capacity = 4096
share = 30
adaptive = true
background = false
```

| 选项 | 实际行为 | 使用边界 |
|---|---|---|
| `beam` | 原有主束搜索 | 默认，不启动探索器 |
| `graph` | 按可见块做束搜索，复用已确认子图 | 没有可见续块时保留完整层 |
| `multi` | 按余袋构造可能块序，多束同层归票 | 余袋未知只用可见队列，短预算可能到不了推测层 |
| `puct` | 排名先验、虚拟访问、批量展开、沿路径回传 | 只看可见队列，模拟数为上限 |
| `dag` | 多父节点回传、叶节点采样、已确认子图与分数复用 | 显式启用，见[配置和预算](dag.md) |
| `auto` | 每手按压力、预算和袋状态从 graph、multi 和 puct 中选一种 | 不同时运行三种算法，决策报告含实际选择 |

## 13.1–13.3　状态、换根和缓存

- [共享接口](../../crates/engine/src/exploration.rs)把单步结果与路径统计分开。每次展开只收到当前块及可见的下一块。缓存键含两块和规则侧提供的完整单步状态字节。完整预览后缀、余袋用于跨手核对，路线累计分、束宽、PUCT 访问和多束票数每次重算。
- [Jstris](../../crates/games/jstris/src/search/configured/exploration.rs)记录列、Hold、连击、B2B、垃圾标记、累计上升、节拍和按顺序到期的垃圾包，同时包含旋转、评价权重与所用战术开关。对未知垃圾洞位保留原来的近似。实际涨行导致预测不一致时重新开始。
- [两季](../../crates/games/tetrio/src/planner/exploration.rs)记录赛季、判定假设、帧、场地、队列、连击、已揭示洞位、操作和投影参数。对手的推演垃圾不带入下一手视图。不同帧或不同输入成本的落点不能只凭棋盘相同合并。
- 主机确认真实动作后，在新请求检查后继状态、已知队列前缀、新揭示块与余袋。未知袋只允许仍未知，不能用来推测块。缺少确认、未命中或状态不一致时丢弃旧图。命中时从新根沿当前预览保留可达的已展开行，舍弃不匹配尾部。
- [状态表](../../crates/engine/src/exploration/graph.rs)按哈希分 16 片，命中必须完整相等。批内可并发读，按父序确定准入，再分片并行写入。容量按已缓存边数计算，一行至少计 1。整行放不下就跳过缓存，仍可参与本次计算。容量 0 禁用持久表，批内合并仍生效。`memory_kib` 约束跨手缓存估算，0 同样禁用跨手缓存。容量不限制整进程内存。

## 13.4–13.5　后台、取消和预算

仅原生 Jstris TBP 允许 `background=true`。运行 `target/release/aotaka tbp --bot-config config/styles/exploration.toml --set exploration.background=true`。原生双席对局、两季及 WASM 走同步路径。

[后台线程](../../crates/engine/src/exploration/background.rs)每席只保留最新待处理请求。新请求、取消或停止会使旧代号失效。线程只在完整计算结束且代号仍匹配时发布结果。建议时再次比较观测，未完成或陈旧时走前台主搜索，不等待旧结果。后台就绪时前台耗时单列，避免用前台时间计算后台吞吐率。已取消任务花掉的 CPU 时间不计入已交付建议。

预算分配先取 `exploration.expansions`。非零 `search.max_expansions` 再限制探索占比，向下取整，至少保留一个主束父节点。相同批内相同键只预扣一次，跨批缓存命中照常占一个父节点，使固定工作量不随缓存冷热而改变。非零时间预算在原生路径按比例分配，协作式检查不保证硬实时。

`adaptive` 在危险时将探索占比和展开上限约减半，束宽从可承受的 1 或 2 开始倍增，优先保留较深的已完成层。`auto` 在有压力或可用展开数不超过宽度时选图搜索，否则在余袋可推断、深度覆盖预览且分支数大于 1 时选多束，其余选 PUCT。压力来自 Jstris 的来袭或中部堆高，两季使用峰值加可见来袭。阈值尚未按对战收益调优。

## 13.6–13.8　未知块、投票和树搜索

[多束](../../crates/engine/src/exploration/frontier.rs)用独立固定随机流从可见队列之后的余袋无放回抽取，袋空重置。最多尝试分支上限的四倍，剔除重复样本。首手始终仅使用真实可见块。空 Hold 可额外消耗一块，不能凭推测补出合法首手。比较整层时保留每个首手、游标和状态的最高分路线，得分为累计收益加末端地形。每条非空束的最佳首手获一票，同票先比出现该首手的束数，再比总分和稳定首手顺序。

默认八手深度让六块预览之后仍有两手可探索。多束按可共用的前缀与剩余预算收窄初始宽度。`branches` 是生成的队列数，`sampled` 表示交付层确有路线消耗了推测块。两者需要分开看。

[PUCT](../../crates/engine/src/exploration/puct.rs)对保留的合法动作按即时收益与地形排序，用归一化的倒数排名作为先验。选择时将平均回报与先验探索项相加，批内未返回的路径暂计虚拟损失。每批最多四条路径，按顺序回传。普通分数用 `x / (1000 + |x|)` 压缩，确定无后继的死亡分支为 −1。按首手访问量选出建议，同访问量比较累计值。两季可用原生多线程，Jstris 及 WASM 单线程。并行只覆盖展开。

## 13.9　最终选招与复盘

[Jstris](../../crates/games/jstris/src/search/configured.rs)要求相同安全等级和战术证据，再交给既有决策器。[两季](../../crates/games/tetrio/src/planner/control.rs)只允许改选普通路线，检查精确输入、风险、抵消和已命中的战术，不覆盖受保护的应对策略。未通过、无建议、超时或没有完整路线时沿用原有主搜索及保底路径。

Jstris 看 `.tmr.config.json` 的 `diagnostics.left[].exploration` 或 TBP 的 `move_info.exploration`。两季看 `decisions[].policy.exploration`。`compatible` 表示后继状态吻合，`rerooted` 表示保留了可用子图，`hits` 含本手重复查询。`work.expansions` 含探索用量，`work.exploration_expansions` 单列探索部分。开启探索后 `interval.unit` 为 `search_parents`。研究台可逐手查看建议、是否改选和停止原因。

## 13.10　复验与遗漏（补充前快照）

复跑 `python3 -B docs/stage13/verify.py`。固定种子 42，使用三套规则的 `-pc` 模板，左席分别开启四种模式。探索宽 3、深 7、总父节点上限 120，探索上限 32。仅 auto 开自适应。Jstris 双方 0.5 和 0.4 PPS，两季 3 和 4 PPS、240 帧。每局另存回放并用对应裁判复验。结果为功能检查，不能据此推断胜率或延迟收益。

| 左席配置 | 决策 | 实际改选 | 沿用子图 | 使用推测块 |
|---|---:|---:|---:|---:|
| graph | 114 | 33 | 89 | 0 |
| multi | 114 | 31 | 76 | 114 |
| puct | 73 | 27 | 45 | 0 |
| auto | 114 | 31 | 76 | 103 |
| 合计 | 415 | 122 | 286 | 217 |

- 默认模式另对照第十二阶段的七个模板，Jstris 648 次锁定输入一致，两季 168 次锁定对应的动作与事件一致。配置摘要和对局摘要一致。
- Rust 工作区 release 测试 584 通过、16 默认忽略。另跑 3 项 local 和 2 项大样本落点，均通过。attack 构建根包测试 229 通过。格式检查、工作区 Clippy 严格模式通过。
- Python 脚本、浏览器和研究台共 186 项通过。前端 23 项及构建通过。默认 Worker 与七种配置 Worker 验证通过，含原生与 WASM 的 PUCT 输出比对。原生 TBP 子进程核对过期结果、连续更新、重复建议和停止。研究台实跑三套规则并查看改选记录。
- [逐项对照](coverage.md)覆盖 12.4 的 29 项以及 6 项相关接口和预算。29 项中 5 项落实、16 项部分、8 项缺失。主要差异集中在上游专用采样、完整共享图回传、按节点归属调度、独立全消求解调度和连续全消索引。
