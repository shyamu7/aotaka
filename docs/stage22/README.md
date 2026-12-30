# 第 22 阶段 · 工程整合与回归

基线为 `8c77e87`。保留独立的游戏时钟、旋转、裁判、回放验证和历史搜索基线。改动集中在决策状态、跨模块配置、实验计量和统一验收。29 份整局模板由基线与本次 release 引擎分别解析，原生 JSON 输出逐字节一致。

## 行为与边界

| 场景 | 工程约定 | 回归依据 |
|---|---|---|
| Jstris 原生 TBP | [握手](../../crates/games/jstris/src/tbp.rs)接受未声明规则的请求和 jstris，明确冲突时返回 error。按[TBP MVP](https://gist.github.com/MinusKelvin/de519f7e922a1c0821c3ac55de10384c)区分可用和不可用规则。ruleset 的取值为本地扩展 | [协议用例](../../crates/games/jstris/src/tbp/tests.rs) |
| 重复观测 | [席位](../../crates/games/jstris/src/configured.rs)按可见性投影后比较局面、垃圾标记和来袭完整性。相同输入复用已发布建议，变化时撤销旧建议。interval.workers 记录扣掉对席占用后分配给本席的并发额度，不能当作活跃线程采样 | [跨手用例](../../crates/games/jstris/src/configured/tests.rs) |
| 两季外部席复盘 | 对 tbp 席执行 `s2-probe RECORD 0 4 free` 时，以本地 free 重新绑定被探测席，沿用赛季、可见性和展开上限。动作 0 须属于外部席。s1-probe 同理。配置中的本地席仍禁止替换策略 | [双季换席回归](../../tests/s2_replay.rs)、[绑定实现](../../crates/games/tetrio/src/record/settings.rs) |
| 取消和预算 | [探索请求](../../crates/engine/src/exploration.rs)统一判断工作量和时间限制。后台取消传入两季落点枚举、移动寻路和等待循环。同步搜索仍走原始时限 | [枚举](../../crates/games/tetrio/src/planner/simulation.rs)、[移动](../../crates/games/tetrio/src/physics.rs) |
| TGM 单人 | 已调用规划器且无合法落点时计一次决策，单列 no_action_us，不增加落锁或完成深度。旧回放未测量的占位仍跳过。新终局记录需用新版验证 | [记录](../../crates/games/tgm/src/trace.rs)、[回归](../../tests/tgm_trace.rs)、[批量核验](../../scripts/tgm_verify.py) |
| 配置和研究台 | Rust 区分预算、后端校验与功能告警。目录按最多 32 份模板批量解析，每次刷新重读依赖，旧引擎退回逐份解析。基于引擎能力补全 campaign 零值，29 份共 58 席均有捐献与收尾参数 | [目录测试](../../tools/lab/test_catalog.py)、[表单](../../web/src/match.ts) |
| 对手池与评分 | 检查解析后的探索规模、全消采样和战术预留等限制。基础评价、动态决策和条件评分分别摘要。缺少可比评分的局计入 scoring_unavailable_legs，显式对照不能通过 | [共享执行](../../tools/lab/arena.py)、[池内检查](../../tools/lab/pool.py)、[回归](../../tools/lab/test_pool.py) |

浏览器实测选择 jstris-adaptive，将左席捐献改为 7，右席收尾改为 9。校验预览从 2 项差异变为 4 项，两个新值的来源均为本次覆盖，对侧保持 0。

## 结构与维护成本

- [实验执行和参数约束](../../tools/lab/arena.py)由优化器与对手池共同使用。[算法接口](../../tools/lab/optimizers/contract.py)与工厂分离，保留原导入入口。Code Guard 0.3.0 默认范围的依赖环从 2 组降至 0。
- [配置绑定](../../src/config/mod.rs)保留覆盖顺序，按功能报告约束。共享战术抽出四宽通道、计划转换和连击收尾，[Jstris 决策报告](../../crates/games/jstris/src/search/configured/report.rs)集中处理选招理由和最终命令。
- 同一工具下 Bound.bind 圈复杂度从 82 降至 12，Plan.advance 从 201 降至 193，配置版 choose 从 75 降至 67。后两项仍复杂。历史 Route.step 及旧搜索基线未改。新增检查通过不代表消除全仓技术债。
- 全量静态审计按默认排除范围覆盖 302 个文件，解析错误 0。增量 full 检查覆盖 34 个文件，0 错误、7 提醒，涉及差异规模、3 个较长文件、2 个函数的认知复杂度和已移入报告模块的排名索引断言。测试文件另由实际测试覆盖。

## 性能观察

macOS arm64，Rust 1.88 release。以下各项各自独立，未评估对战胜率。目录加载与重复观测以输出一致为验收条件，取消测试要求任务实际启动、归还后线程占用为零。每组只验证一个改动。

| 负载 | 基线 | 整合后 | 口径 |
|---|---:|---:|---|
| Lab.catalog，29 个模板 | 168.86 ms | 65.34 ms | 同一引擎、同一快照转换，比较旧逐份循环与批量循环。预热一次，交替 7 轮，取中位数。范围 163.79–181.94 与 64.74–66.25 ms。每轮完整目录相等，子进程 30 → 2 |
| Jstris 3 次相同观测 | 337 → 418 → 755 | 337 → 337 → 337 | 交替 5 轮，累计已发布父节点数，动作相同。后台时序会影响具体数值 |
| S1 后台取消 | 66.65 µs | 46.63 µs | 固定取消点，p95 为 80.29 → 59.92 µs，范围 60.21–117.63 和 41.79–63.92 µs |
| S2 后台取消 | 70.44 µs | 49.71 µs | 固定取消点，p95 为 82.67 → 55.71 µs，范围 63.46–86.96 和 48.08–63.75 µs |

Jstris 使用 ponder-tbp、空板、TIJLOS、空 Hold、零连击和完整零来袭。start 后等 180 ms 再 suggest。两次同值 tm_update 后分别立即和等 180 ms 再 suggest，期间无 play。

取消测试采用临时插桩的 release 副本。空板 OIJLTS，DAG，2 个工作线程中 1 个做后台扩展。在首个落点评分回调同步，从取消到 pause 返回计时。预热一轮，再交替 5 轮，每季每版 50 个样本，均成功归还。机器负载偏高，数据只反映这个同步点的等待，不外推整手延迟。

## 复验

在仓库根目录执行以下命令。先准备 Node.js 24、Rust 1.88 和 wasm32-unknown-unknown 目标。

```sh
./dev verify
cargo test --release --offline --locked --test tgm_trace --test local -- --ignored --skip subprocess_duel
python3 -B docs/final/verify.py
PYTHONPATH=. python3 -B docs/stage21/verify.py --all-draws
```

- 工作区 745 项通过、16 项默认忽略。另验 TBP 子进程、100 局回放、换席供给和 TGM 回退。attack 专项 137 项库测试和 11 项本地集成测试通过。没有执行其余忽略的研究或大样本测试。
- Python 共 221 项通过，含实际按包发现的 84 项研究台测试。网页 31 项测试、类型检查、构建、观战及标准、配置、attack Worker 验证通过。
- 29 份配置往返通过。三规则、两种对手高度共六个局面逐一检查全部 840 种供给。每个局面均命中 420 种且没有采用该全消，条件评价与持续扩图检查通过。
- 六份历史回放通过、六份篡改副本被拒。基线与整合后的固定决策一致，六条固定轨迹的指纹均匹配冻结值。原生握手按现有三项协议扩展精确检查，未更新历史 reference.json。
