# SHIRASE 策略对照

独立 tgm 的 SHIRASE 默认使用 Quad。显式设置 Policy::Target 或传入 `--target` 可恢复旧打法。MASTER 与 BIG 的决策保持原样。Config.adaptive 控制搜索宽深，与 Policy::Adaptive 的打法切换独立。

## 验证计划

- Quad 目标是增加四消次数及其占主游戏消行数的比例。MultiClear 目标是提高一次消两行或以上的事件占比。Adaptive 目标是在保持 S13 且完成卷轴的前提下减少主游戏帧数。均与 Target 配对，报告消行分布和决策耗时。
- 开发种子 42，留出种子 846201–846203，分别跑 ARS、SRS。单线程依次执行，当前块和三个 NEXT，默认 Controls、Config::adaptive()、每局上限 3000 手，不设墙钟截止。回放复验失败即停止。若开发样本出现顶出或未实现打法目标，最多调整两轮。留出集只评估一次，不据此调参。
- 参考 [hebo-MAI 竞速记录](https://gist.github.com/hebo-MAI/04cef2784552fb7ce084afcc58370def) 的分段取舍。500–999 优先考虑干净井上涨后的兑现，后段缩短操作路径，BIG 继续按生存目标处理。[Ti 规则表](https://tetris.wiki/Ti#Shirase) 用于区分速度档和消行升段。下列评分为本地实验假设。

## 调用与策略边界

```rust
use tgm::{Config, Policy};
let cfg = Config { policy: Policy::Quad, ..Config::adaptive() };
```

将 cfg 传给已有的 suggest。也可使用 Policy::MultiClear 或 Policy::Adaptive。序列化名称分别为 `Quad`、`MultiClear`、`Adaptive`。旧版本无法识别新枚举值。Windows 若有穷举匹配，需在调用方处理新分支。没有改命令行、引擎规则或输入接口。

- Quad 沿用 MASTER 的右井评分和留 I 奖励，单至四消分别计 −156、−116、−39、606。MultiClear 不强制井位，分别计 −70、115、240、380。两者均叠加已有路径成本与过段奖励，发生上涨时沿用 Race 的底行评价。中心四列任一列高达 13 格时恢复通常消行分，Quad 同时撤去额外留井及留 I 奖励。合法落点仍由原有搜索确定。
- Adaptive 在每次决策开始时选择目标，束搜索内保持该目标。存在空洞或列高超过 8 格时回到 Target。低平时，0–499 级右列全空且当前块、Hold 或可见预览有 I 则选 Quad，否则 MultiClear。500–999 同样判断，缺少条件时改用 SprintRace。1000–1199 选 MultiClear，1200–1299 选 Sprint。进入 BIG 后三者均沿用原生存策略。
- [算法](src/search/shirase.rs)和[评分入口](src/search.rs)只依赖已有状态及可见队列。[行为测试](tests/shirase_policies.rs)覆盖两套旋转、开局消行分布、回放往返及 MASTER / BIG 与原 Target 决策的一致性。

## 留出结果

[逐局记录](results/shirase-policies/holdout.csv)与[开发记录](results/shirase-policies/development.csv)分开。每种策略 3 个种子 × 2 套旋转，共 6 局，均为 S13 且完成 BIG。消行只计主游戏。四消行占比按四消次数乘四除以全部消行数，多消事件占比按至少两消的次数除以全部有消行的次数。耗时统计含 BIG，仅包围 suggest，表中取各局 P95 的中位数。

|策略|CLASSIC 平均帧|WORLD 平均帧|单 / 双 / 三 / 四消合计|四消行占比|多消事件占比|决策 P95 中位数（微秒）|
|---|---:|---:|---|---:|---:|---:|
|Target|10884.7|10279.0|1480 / 337 / 47 / 4|0.7%|20.8%|1313|
|Quad|9563.0|8973.0|31 / 47 / 61 / 444|85.2%|94.7%|1304|
|MultiClear|10573.7|9978.7|439 / 670 / 123 / 31|5.5%|65.2%|1345|
|Adaptive|9928.3|9250.3|276 / 206 / 76 / 308|57.4%|68.1%|1406.5|

本批 Quad 在六个配对中均比 Target 少用主游戏帧，平均减少 1313.8 帧（12.4%）。MultiClear 有一次决策达到或超过 16667 微秒。样本小且两种旋转共用种子，不能判断长期通关率或 Windows 实机延迟。没有用这批结果修改策略。

## 复验

在 tgm 下指定尚不存在的输出目录，示例程序逐局验证并保存 JSON。重复运行时更换目录和 CSV 文件名。

```sh
cargo run --release --offline --locked --example shirase_policies -- target/policy-check 846201 846202 846203 > target/policy-check.csv
```

## 选择逻辑简化后的复验

[同种子复跑记录](results/shirase-policies/recheck.csv) 共 24 局，所有 JSON 回放与首次留出评估逐字节一致，未增加独立样本数。这次 Quad 有 4 次决策耗时达到或超过 16667 微秒，其余三种策略均为 0 次。实际截止时间取决于可用输入窗口，不能将单帧耗时阈值等同于漏键或判负。
