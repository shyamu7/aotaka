# Aotaka 对战配置、训练与验收

[第二十阶段补充](../stage20/README.md)列出驻留搜索、定式资源、连续全消和战术的新开关及实测范围。

只覆盖本地 Jstris、TETR.IO S1 和 S2。沿用现有 Rust 裁判和决策器、Python 离线实验、TypeScript 研究台。默认风格和贪心基线保持原样，自适应、搜索探索和外部对手都需显式选择。

| 需要做什么 | 先看这里 | 入口 |
| --- | --- | --- |
| 跨手扩图、十手 PC 与敌情权重 | [第二十一阶段 · 联合验证](../stage21/README.md) | `./dev condition`、`config/styles/continuous.toml` |
| 改 PC、定式、4W、搜索和决策，保存单席或整局 | [第十七阶段 · 配置](config.md) | [公共风格](../../config/default.toml)、`./dev web` |
| 对手池、敏感性、手工权重优化、独立留出 | [第十八阶段 · 训练](training.md) | `./dev pool`、`./dev optimize`、`./dev promote` |
| 查八个项目的来源、复用内容和差距 | [第十九阶段 · 源码矩阵](matrix.md) | `python3 -B docs/final/check_matrix.py` |
| 比较搜索、追溯战术和开销 | [合并验收实测](acceptance.md) | `./dev assess`、`./dev reports` |

## 三份可复现的对战入口

先在仓库根目录执行 `cargo build --release --locked`。这三份模板都显式开启双方观测，P1 采用自适应决策，P2 使用多手战术风格。S2 的 P1 额外开启偿付、顶出筛选。它们适合作为复查入口，未晋升为默认强度配置。

```sh
./dev run jstris match.jstris-adaptive 42
./dev run tetrio-s1 match.s1-adaptive 42
./dev run tetrio match.s2-adaptive 42
```

研究台中选择「新建实验」→ 对应游戏和双席模板 → 「校验并预览」。可以下载完整对局和两个独立风格。下载的对局文件放进 `config/matches/` 后刷新，风格文件由模板引用。`config/default.toml` 的 `four_wide = "off"` 会被 `styles/campaign.toml` 显式覆盖为 `"auto"`，后者也是上述三个模板的父风格。修改后用预览检查最终值。

## 搜索对照与定位

```sh
./dev assess --games jstris s1 s2 --algorithms beam graph multi puct dag auto \
  --seed 17300 --pairs 2 --j-pps 0.5 --pps 3 --frames 480 --max-expansions 64
./dev reports
python3 -B docs/final/verify.py
```

- 默认输出到 `artifacts/benchmarks/assessment/时间戳/`，研究台「基准对比」按游戏读取。可指定未创建的 `--out` 目录。`--match-config` 搭配单个 `--games`，要求双方搜索预算与对手观测权限一致。固定工作量模式禁用墙钟截断，禁用强制战术。
- `summary.json` 按算法分组，`games.jsonl` 每行含候选席位、种子、相对回放路径、配置摘要、两席统计、最后六手和进程用量。目录里的 `left` / `right` 指候选所在席位。用 `python3 -B docs/final/verify.py 报告目录` 复核当前引擎、模板往返、种子配对和文件摘要。需要重判时分别执行 `target/release/aotaka replay 文件.tmr`、`s1-replay 文件.json` 或 `s2-replay 文件.json`。
- `--max-p95-us` 限候选手延迟，`--max-rss-mib` 限双席进程峰值。超限发布含 `alarms` 的报告并返回非零状态。进程超过 `--timeout` 秒或校验出错时只保留失败标记和已写明细。进程采样使用 macOS/Linux 的 `wait4`。
- PC 按选中的求解器提示或已选计划的 `pc_at` 起算，同一路线反复出现只计一次，在承诺手数内以实际全消判成功。四宽按多手计划首次指定通道且未消行起算，保持通道后实际消行记一次兑现，切道、离开计划、涨行和断连代价分别记录。该指标不代表完整 4W 连击成功率。两类计划都把局末未定项单列。失败标签记录同时发生的事件，不作因果判断。
