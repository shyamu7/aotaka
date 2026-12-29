# 检查、基准和实验

从仓库根目录运行。首次使用先执行 `cargo build --release --locked`。开发入口为 [dev](../dev)。控制台和命令行共用 [profiles/local.json](../profiles/local.json) 的短局配置，批量实验保留各游戏原有参数、种子生成方式和完整报告。

## 选择检查范围

| 场景 | 命令 | 验证内容 |
|---|---|---|
| 单个游戏 | `cargo test --release --locked --offline -p tetrisbot-jstris` | 可替换为 `tetrisbot-tetrio` 或 `tetrisbot-tgm`。跨模块行为另选下方的集成测试 |
| 单条使用路径 | `cargo test --release --locked --offline --test local` | 也可选择 `s2_replay`、`tgm_trace` 等 [集成测试](../tests/) |
| 日常检查 | `./dev check` | 格式、Clippy、workspace 非忽略测试、Python、网页测试及构建、观战页和标准 Worker |
| 整合完成 | `./dev verify` | 包含日常检查，另验原生 TBP 子进程、attack 引擎和 Worker、[固定历史与轨迹](regression/README.md)。无需预先再跑 check |
| 对照版本 | `./dev bench regression --repeat 5` | 每条固定任务的原始墙钟样本和中位数。可指定 `--baselines artifacts/baselines` 读取本机保留的三份独立构建 |
| 工作树快照 | `./dev snapshot before-refactor` | 包括已跟踪及未跟踪的非忽略源码，保存在新建的 `artifacts/stages/before-refactor/`。同名拒绝覆盖 |

[CI](../.github/workflows/ci.yml) 在 push 和 PR 时使用日常检查。手动触发可选整合回归。CI 不要求旧工作树、外部对手、手工生成的训练资料或 Steam 客户端。Node.js 24+、Python 3.10+、Rust 1.88+，并安装 `wasm32-unknown-unknown`、rustfmt 和 Clippy。

## 按需运行

下面的短任务可检查命令、落盘与复验。单对样本不能判断胜率。未指定输出路径时写入 `artifacts/benchmarks/<方向>/<UTC 时间>/`，固定轨迹报告以单个 JSON 保存。需要独立目录时传 `--out`，固定轨迹使用 `--report`。

```sh
./dev bench jstris --opponent greedy --start 42 --pairs 1 --width 8 --depth 2
./dev bench tetrio tactical:allspin surge --group 42 --pairs 1 --pps 3.25 --frames 240 --width 6 --depth 2
./dev bench tgm shirase --style ars --policy target --controls --start 42 --count 1 --width 6 --depth 2 --limit 12 --trace
./dev reports
```

- **Jstris** 使用 [bench.py](../scripts/bench.py)。交换供给与垃圾洞位，按完整配对统计。保留双方总攻击、抵消后送出、弃权和错误。旧 M2 的打印测试改由 `./dev bench jstris --opponent greedy --start 0 --pairs 100 --jobs 4 --width 12 --depth 3` 执行。需要外部对手时显式提供可信本地程序，构建来源见 [M2](../docs/m2.md)。
- **S2** 使用 [s2_bench.py](../scripts/s2_bench.py)。按组生成种子并交换座位，保留速率、预算、延迟分位数、输入和引擎指纹。帧数上限与同时出局单列。含错误的批次不作完整结果比较。
- **TGM** 使用 [tgm_bench.py](../scripts/tgm_bench.py)。区分单人等级、过段、按键预算和 SHIRANUI 双人 BO3。用 `--trace` 记录并校验每份对局。
- **输出** 在研究台刷新后，「基准对比」页从默认目录加载已完成报告。自选目录保留脚本的原文件布局。只读索引不执行报告中记录的命令，也不向网页返回对手路径。原始文件保存在本机。

| 专项命令 | 用途 |
|---|---|
| `./dev bench geometry` | Jstris 大样本逐格差分、TGM 按键和路线差分 |
| `./dev bench replays` | 100 局重放和交换供给后的完整轨迹 |
| `./dev bench openings` | 首袋、后续队列及 DPC 持有块组合 |
| `./dev bench tactics` | 六手全消与镜像搭建场景 |
| `./dev bench tgm-long` | 长局回退、Ti 分段与操作时间 |
| `./dev bench s2-movement` | [单线程与多线程移动生成](performance/s2_movement.rs)的同结果和计时对比 |
| `./dev bench latency --help` | Jstris 逐步决策耗时与浏览器测时选项 |

[玩家地形练习](../docs/tetrio-s1-players.md)依赖事先生成的 `DONATION_DRILLS`，旋消图例由 [patterns.py](../browser/patterns.py) 导出。它们只在有明确输入或需要导出时运行。不要把所有忽略测试一并当作日常测试。

## 解释结果

固定工作量下按输入、动作和实际结算比对。重放不发起新决策。计时搜索需另报预算、硬件、预热方式和耗时分布，模拟毫秒与实际墙钟分开。比较强度需统一规则、可见信息、线程与预算，报告种子、有效配对、净送出、存活和异常。调参用过的样本不能再充当独立评估。
