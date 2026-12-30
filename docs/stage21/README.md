# 第二十一阶段 · 三项搜索能力与联合验证

本阶段只使用本地配置、协议消息、固定局面和合法按键复放。没有使用对战成绩选权重。贪心基线、普通配置和 TGM 规则保持原样。

| 专题 | 新增行为 | 主要边界 |
| --- | --- | --- |
| [21.1 持续搜索](search.md) | 发布动作后交给常驻线程继续展开，确认后推进图，补入新预览 | 达到上限等待。动作失配、局面变化或条件键变化时放弃不相容的结果 |
| [21.2 十手四行全消](pc.md) | 利用余袋枚举或采样，按公开前缀选择共同动作，再比较保留块、DPC 和后继全消 | 每个补全有铺砌及见证上限。条件建议只参与首手排序，不能当作已保证的全消 |
| [21.3 敌情条件评价](conditioning.md) | 引入 Nana 两组条件权重，在主搜索、图展开和回传中使用。支持[离线标注拟合](fit.md) | 两季缺少公开的敌方 Hold 和预览，相关项置零。没有观测时使用基础评价 |
| 21.4 联合验证 | 统一 TOML、配置导出、研究台控制与诊断、三规则单局面回归 | 仅验证功能、可见信息、工程边界与可复现性 |

## 使用

原有开关见 [默认文件](../../config/default.toml)。要同时启用三项能力，用 [continuous 风格](../../config/styles/continuous.toml) 和三份本地模板。左席启用新功能，右席保留 campaign-deep。双方信息公开，线程上限分别为 [Jstris](../../config/matches/jstris-continuous.toml) 2、[S1](../../config/matches/s1-continuous.toml) 4、[S2](../../config/matches/s2-continuous.toml) 4。单席原生 Jstris TBP 使用 [ponder-tbp](../../config/styles/ponder-tbp.toml)。原生后台线程不可用于 WASM。

```sh
cargo build --release --offline --locked
target/release/aotaka config --match-config config/matches/jstris-continuous.toml
target/release/aotaka config --match-config config/matches/s2-continuous.toml \
  --set left.strategy.pc_samples=5040 --set left.decision.condition_term1=12
target/release/aotaka config --bot-config config/styles/ponder-tbp.toml --host tbp
```

研究台选“双席 · s1-continuous”等模板可校验并预览。探索设置中区分当手后台并行与落子间扩图。全消设置可设补全数。决策设置可调总强度、两个条件方向和攻击、地形回传偏移。各项随固定配置导出。没有敌情权限时 API 去除条件明细。

## 工程复验

[验证程序](verify.py)把实际 CLI 解析的模板传给三个规则的决策入口，独立检查每项诊断。每次运行在 `target/continuous-*` 创建新目录，包含冻结配置、局面输出和用人工测试标签生成的候选配置。测试产物不会自动成为默认配置。

```sh
cargo fmt --all --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
cargo test --offline --locked --release -p aotaka-engine --lib
cargo test --offline --locked --release -p aotaka-jstris -p aotaka-tetrio --lib -- conditional_ ponder_ ten_lock continuous_public_position
python3 -B docs/final/verify.py
PYTHONPATH=. python3 -B docs/stage21/verify.py
PYTHONPATH=. python3 -B docs/stage21/verify.py --all-draws
python3 -B -m unittest tools.lab.test_condition tools.lab.test_matches tools.lab.test_optimize
npm --prefix web test
npm --prefix web run build
```

### 组合结果

固定空场、空 Hold、可见 ILOSZT、余袋 J。公开对手局面分别为前九列高 4 或高 12，末列留空。三规则每种模式合计六次独立决策。较高敌方堆叠改变了两项条件系数。所有局面均启动了空闲线程扩图，PC 线程也在当手探索前启动。逐行复算的条件评分一致，未超出声明的图内存估算和展开限制。

| 规则 | 每次可复算候选行 | 模板采样命中 | 全量供给命中 | 两种模式的最终取舍 |
| --- | ---: | ---: | ---: | --- |
| Jstris | 3 | 15 / 16 | 420 / 840 | 保留常规决策 |
| S1 | 6 | 15 / 16 | 420 / 840 | 保留常规决策 |
| S2 | 6 | 15 / 16 | 420 / 840 | 保留常规决策 |

这些数字是该次搜索返回的首手建议在受限见证中的覆盖数。不同采样量可能选出不同建议。少量供给会遗漏不利后缀，也会改变同一公开前缀下的选项。需要判断覆盖时使用 `--all-draws`。全部供给仍受每个补全最多 1,024 组铺砌和 24 条见证的限制。

另有两组独立检查。全消专项配置下，三套决策器都选过十手建议首手。直接逐手执行规划器建议时，三套规则均在第十手首次清空、消四行、用 Hold 三次并保留 I。联合模板保留了拒绝条件建议的能力。以上各项没有验证胜率、稳定收益或真实在线调度延迟。

### 检查记录

- Rust release 引擎库 104 项，两个游戏库专项 13 项通过。另跑 27 项 TBP 和 5 项配置测试通过，其中 TBP 包含上述专项中的一项。adaptive Worker 握手、出招与补块检查通过。工作区全目标严格 Clippy、格式、原生构建、attack 和 wasm32 编译检查通过。
- 29 份对局模板导出回读通过。前一工作树的 26 份原模板经两版二进制分别解析，摘要一致。
- Python 25 项、前端 30 项及 TypeScript 类型检查和打包通过。浏览器实际预览了三套模板，在 S1 把补全上限改为 24 并核对覆盖来源，没有点击运行实验。
- 固定来源重新提取的 Nana 166 个参数与编入的权重文件逐字节相同。单独检查 Python 和 TypeScript 增量时，以上一工作树为基线，包含测试在内的 11 个文件通过 code-guard。
