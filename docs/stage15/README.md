# 第十五阶段 · 战术与兵法系统

后续新增的选项、并行 PC、全消预求解、定式逐手验路和规则修正见[第十五阶段补充](../stage15-plus/README.md)。下文记录初版范围。

本阶段为 Jstris、TETR.IO S1 和 S2 的配置席增加多手战术。Bot 同时保留若干可行路线，按每手结算调整取舍。首步得到确认后，下手核对实际观察，再决定承接、转型或重算。默认配置保持关闭。没有加入神经网络，也没有改动 TGM 规则或策略。

## 使用

[战术模板](../../config/styles/campaign.toml)继承[默认配置](../../config/default.toml)，同时开启多手计划、全消接续排序与复用、镜像定式、中盘及侧井四宽。三个对局模板均为左席使用战术模板，右席使用默认模板，单线程，只观察己方和来袭。两席有多处参数差异，适合检查执行和复盘，不能用来单独归因某个开关的强度。

| 规则 | 本地模板 | 逐手材料 |
|---|---|---|
| Jstris | [jstris-campaign.toml](../../config/matches/jstris-campaign.toml) | [实走、续接与预览](jstris.md) |
| TETR.IO S1 | [s1-campaign.toml](../../config/matches/s1-campaign.toml) | [旋消与锁定帧](tetrio.md) |
| TETR.IO S2 | [s2-campaign.toml](../../config/matches/s2-campaign.toml) | [反事实结算与 Surge](tetrio.md) |

在本工作树根目录运行。复验脚本自动创建新目录，保留对局和诊断。已有构建可以直接从第二条命令开始。

```sh
cargo build --release --locked
target/release/aotaka config --match-config config/matches/jstris-campaign.toml
target/release/aotaka config --match-config config/matches/s2-campaign.toml --set left.campaign.danger=13
python3 -B docs/stage15/verify.py
```

使用研究台时先构建 `web`，运行 `python3 -B -m tools.lab serve`。在相应游戏下选择双席配置中以 `-campaign` 结尾的模板，校验两席的配置差异后运行。在复盘中选中左席操作，可见主战术、延续或重算原因、逐手预判、局面特征和其他路线终点。右席沿用旧配置。未开启计划的记录不会补写推测内容。

## 专题索引

| 专题 | 本次交付 | 复查重点 |
|---|---|---|
| [15.1　统一接口](techniques.md) | 沿分支传递判断、计划、出手收益和局面分 | 首步与末局分开，多条分支互不借用证据 |
| [15.2　连续全消](resources.md) | PCF 最多六手的当前路线，比较重置后两行 PC 与 DPC 前缀 | 消费游标、Hold、余袋、候选上限与实际清空 |
| [15.3　定式](resources.md) | 对称供给、章节过滤、相同家族的跨袋后继和受限回退 | 图谱覆盖与实际可执行动作分开 |
| [15.4　四宽和连击](techniques.md) | 同井构筑、残块、续消、可见补块覆盖 | 井宽、侧井许可、来袭打断与转普通连击 |
| [15.5　旋消](techniques.md) | 捐赠潜力、七种构型及其镜像、铺垫后的真实消行 | 首步重放、Mini / Full、缺少 T 及规则差异 |
| [15.6　B2B 与爆发](techniques.md) | 连续净送、断链、两季边际贡献、S2 释放 | 释放、抵消、送出分开，边际贡献不可相加 |
| [15.7　挖掘和防守](techniques.md) | 清洞、错洞、盖洞、待收压力、反击与求生 | 用实际垃圾来源和到期时间复核 |
| [15.8　堆叠](techniques.md) | 井列与真实深度、9-0 / 6-3 / 7-2 等井型、I 和 T 的等待 | 无 I、封井、转旋消与井深上限 |
| [15.9　战术衔接](techniques.md) | 束宽内保留备选、目标转换、实走确认、失配重算 | 首步确认不等于后续路线获准执行 |
| 15.10　配置与验收 | [八项目对照和剩余差距](audit.md)、[对局复验](verify.py)、原生与 Worker 对齐 | 默认兼容、预算、逐手复盘、可复现性 |

## 配置字段

TOML 使用独立的 `[campaign]` 表。引擎解析后的策略快照位于 `strategy.campaign`，可编辑配置仍写 `campaign.enabled`。战术权限沿用 `[tactics]`，不会因为增加权重就打开关闭的专项。

| 字段 | 默认与范围 | 含义 |
|---|---|---|
| `enabled` | false | 启动逐边评分、备选与跨手计划 |
| `reserve` | 3，0–6 | 在既有束宽内额外保留不同战术，不能突破搜索预算 |
| `max_age` | 8，1–32 | 同一目标连续承接的手数上限 |
| `danger` | 15，4–22 | 停止蓄势的压力线 |
| `power / defense / shape` | 4 / 8 / 3，各 0–100 | 火力、防守和局面分权重 |
| `continuity / spins / wide / chain` | 5 / 4 / 4 / 3，各 0–100 | 延续、旋消、四宽和连锁权重 |

`strategy.pc_chain` 和 `strategy.book_mirror` 可分别开启，默认均为 false。前者还需 PC 权限和 `pc.allow_continuation`，后者受定式开关、名单和排除项约束。显式墙钟或父节点上限会关闭额外资源探索。只关 `campaign.enabled` 仍可能保留模板里其他独立功能。完整恢复默认行为请直接使用默认模板。

## 验证记录

[复验脚本](verify.py)用种子 42，Jstris 速度为 0.5 / 0.4 PPS，两季为 3 / 4 PPS、480 帧。常规组用模板原值，受限组只把左席改成每手展开 1 个父节点、额外战术保留 0。专项关闭组保持多手评分，但将左席 PC、定式、四宽、连击、挖掘和 T 旋全部设为 off，逐项检查主线与备选终点。三组分别验收，不比较哪组更强。

| 模板 | 全局落锁 | 左席落锁 | 承接前一手 | 左席备选累计 |
|---|---:|---:|---:|---:|
| Jstris | 162 | 90 | 66 | 219 |
| S1 | 56 | 24 | 19 | 47 |
| S2 | 56 | 24 | 16 | 50 |
| Jstris 受限 | 133 | 74 | 52 | 0 |
| S1 受限 | 56 | 24 | 18 | 0 |
| S2 受限 | 56 | 24 | 17 | 0 |
| Jstris 专项关闭 | 162 | 90 | 66 | 113 |
| S1 专项关闭 | 56 | 24 | 19 | 47 |
| S2 专项关闭 | 56 | 24 | 17 | 46 |

- 共 793 次落锁。Jstris 受限组最后一手无存活落点，按 `no_surviving_move` 兜底且没有战术记录。两季以实际落锁事件序号核对命令、帧、块、旋消、行数与释放。来袭变化后允许重算。统计包含对手与兜底落锁。
- 使用[兼容复验](../stage14/verify.py)与第十四阶段本地 Release 比较。七个旧模板共 816 次落锁的配置摘要、对局汇总和脚本检查的动作与结算一致。只覆盖这批模板、参数与种子。
- Rust 工作区 Release 常规 655 项通过，16 项标记忽略。另跑本地对局 3 项及首袋与 DPC 枚举 2 项，均通过。独立 `attack` 构建常规 241 项通过，5 项忽略。`attack` 构建不支持 Jstris 双席配置。格式检查与严格 Clippy 通过。
- [首袋与 DPC 枚举](../../crates/games/jstris/src/search/setups/tests.rs)覆盖首袋 5,040 种排列。DPC 分别检查七种保留块、两种 Hold 状态与每袋 5,040 种排列，共 70,560 种八手路线，末手均按用例完成完整 T 旋双消。第五袋按到达的盘面和 Hold 占用状态合并后检查，再按出现次数加权，未找到结束路线的比例低于用例规定的千分之一。这是原有无来袭手顺的回归，不能当作新增 PC 排序的命中率或对战成功率。
- Python 三组 131、5、51 项，前端 25 项及生产构建通过。已在本地研究台运行三套规则，检查配置预览、逐手计划与切换。默认 Worker、八组已有配置和新增多手模板通过对应检查，新增模板另核对原生与 WASM 选招、预览延迟和实际确认。
- 尚未做同预算配对胜率及延迟分布测量。构型、重放与兼容回归不支持推断强度提升。连续全消与镜像定式的资源边界见[专项说明](resources.md)。

```sh
cargo fmt --all --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
cargo test --offline --locked --release --workspace
cargo test --offline --locked --release --test local -- --ignored
cargo test --offline --locked --release -p aotaka-jstris --lib -- --ignored search::setups::tests::first_bags search::setups::tests::all_carries
cargo test --offline --locked --release --features attack --target-dir target/offense
python3 -B -m unittest discover -s scripts
python3 -B -m unittest discover -s browser
python3 -B -m unittest discover -s tools/lab -t .
npm --prefix web test
npm --prefix web run build
python3 -B browser/build.py --bot-config config/styles/campaign.toml
node browser/test-configured-worker.cjs --campaign
```
