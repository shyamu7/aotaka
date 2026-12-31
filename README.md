# Aotaka（蒼鷹・あおたか）· 多规则 Bot 研究平台

Aotaka 是用 Rust 编写的俄罗斯方块引擎，支持 Jstris、TETR.IO S1 / S2 和 TGM。各规则使用相应的时钟与裁判，共用实验入口和 TypeScript 本地研究台。所有实验在本机进行。

Aotaka 取自[苍鹰的日语古称「蒼鷹」](https://www.pref.niigata.lg.jp/sec/kankyotaisaku/1356908743397.html)。旧版实验记录保留项目当时的名称（Tetrisbot 或 Goshawk）和文件路径。

[TGM3 Ti 独立引擎](tgm/README.md) 位于 `tgm/`，支持 MASTER 和 SHIRASE 的 CLASSIC、WORLD 两套操作。它有自己的 Cargo 工作区、命令和回放格式。Windows 开发从[迁移与复验指南](tgm/WINDOWS.md)开始。[研究与实验记录](docs/tgm3/README.md)包括 R1–R20 的结论、原始测量和含 80 份回放的迁移包。

## 快速开始

从旧版升级时，请重新构建并更新外部脚本。可执行文件名为 `aotaka`，浏览器 Worker 文件名为 `aotaka.js`，自定义权重的编译环境变量为 `AOTAKA_WASM_WEIGHTS`。

需要 Rust 1.88+、Python 3.10+。网页构建和 Worker 检查需要 Node.js 24+ 与 npm。只用原生引擎时执行 `cargo build --release --locked` 即可。

```sh
./dev web
```

打开 [本地研究台](http://127.0.0.1:8765/)，点「新建实验」选择游戏、配置和种子。第一次启动会构建原生引擎、按锁文件安装网页依赖并构建页面。已有构建时用 `./dev serve`。可以在另一个终端生成回放，网页点刷新即可读取。

```sh
./dev run jstris beam 42
./dev run tetrio allspin 42
./dev run tgm shiranui 42
./dev import jstris benchmarks/regression/fixtures/jstris-v3.tmr.txt
./dev catalog
./dev reports
```

| 入口 | 用途 |
|---|---|
| [对战配置和第十一阶段说明](docs/stage11.md) · [默认文件](config/default.toml) | 设置全消、开局定式、四宽、连击、T 旋、挖掘和两席预算 |
| [配置、决策与实走确认](docs/stage12/12.2/README.md) | 沿同一手核对席位、可见信息、预算、建议与实际落锁 |
| [落点、规则与对战执行](docs/stage12/12.3/README.md) | 查看三套规则、软降路径、外部候选验真和 S1 / S2 输入恢复 |
| [搜索宽度、工作量与时限](docs/stage12/12.4/README.md) | 设置逐轮加宽、父节点上限，核对最终交付宽度和停止原因 |
| [手工评价与逐手分数](docs/stage12/12.5/README.md) | 设置地形、操作耗时、抵消、净送出和延迟四消权重，复核选中路线的分数 |
| [全消、定式与战术](docs/stage12/12.6/README.md) | 比较可执行全消解，跟踪续招、定式变式、虚拟 T 槽和连击反击 |
| [最终选招与对战决策](docs/stage12/12.7/README.md) | 配置中央生存筛选、定式优先、四宽应对与 S2 偿付救援，复盘改选原因 |
| [离线训练与实验](docs/stage12/12.8/README.md) | 导出手工特征和候选分布，恢复调参，分离晋升与留出评估，读取外部 S2 回放 |
| [对战调试与验证](docs/stage12/12.9/README.md) | 分席对照预判与实走，导出候选分数，复查外部建议与原生、WASM 一致性 |
| [第十三阶段 · 对战搜索](docs/stage13/README.md) · [共享搜索图](docs/stage13/dag.md) · [上游对照](docs/stage13/coverage.md) | 配置跨手复用、余袋多束、手工 PUCT、后台任务与预算，复核实走结果 |
| [第十四阶段 · 落点、执行与对战](docs/stage14/README.md) · [预览同步](docs/stage14/preview.md) · [对战规则](docs/stage14/battle.md) · [外部协议](docs/stage14/protocol.md) | 独立寻路、逐键确认、偏差恢复、三规则复验与外部候选检查 |
| [第十五阶段 · 战术与兵法](docs/stage15/README.md) · [多手计划](docs/stage15/techniques.md) · [连续全消和定式](docs/stage15/resources.md) · [八项目对照](docs/stage15/audit.md) | 开启战术模板，复核旋消、四宽、火力、挖掘、堆叠与跨手切换 |
| [第十五阶段补充](docs/stage15-plus/README.md) · [八项目逐项复核](docs/stage15-plus/audit.md) · [全消资源和后继](docs/stage15-plus/resources.md) | 使用六手模板，检查并行求解、断连选择、旋消潜力、井型与 S2 收尾 |
| [第十六阶段 · 评价与决策](docs/stage16/README.md) · [研究台](docs/stage16/lab.md) · [源码对照](docs/stage16/sources.md) · [验收](docs/stage16/checks.md) | 从完整路线中选择首手，复查敌情、攻防取舍、安全否决和后续改选 |
| [第二十二阶段 · 工程整合与回归](docs/stage22/README.md) | 核对跨手去重、后台取消、外部席探测、实验预算与研究台配置 |
| [第二十一阶段 · 持续搜索、十手全消和敌情条件评价](docs/stage21/README.md) | 使用三套 continuous 模板、TBP 常驻搜索和离线标注拟合，在固定局面下验证 |
| [第二十阶段 · 对战补充](docs/stage20/README.md) | 启用驻留搜索图、并行全消、后继期望、战术预测和本机定式资源 |
| [开源资源清单](third_party/README.md) | 查看 PCF、Cold Clear、可选 KasugAI 图谱、规则样例和外部对手 |
| [架构和整合记录](docs/platform.md) | 模块边界、来源选择、旧回放用途、暂停点和验证方法 |
| [本地配置](profiles/local.json) · [实验台 API](tools/lab/README.md) | 查看可运行组合，按种子记录、复验和导入 |
| [操作说明](web/README.md) | 回放、动作筛选、局面对比、实验与引擎管理 |
| [基准与研究工具](benchmarks/README.md) · [固定轨迹](benchmarks/regression/README.md) | 按需运行差分、实战、测时和历史回归 |

```sh
rustup target add wasm32-unknown-unknown
./dev check                  # 日常检查，含标准版 Worker
./dev verify                 # 整合回归，含上述检查，只执行一次
./dev bench                  # 列出按需运行的实验
```

日常只检查 Rust 可用 `cargo test --workspace --offline --locked --release`。只改一个游戏时可用 `cargo test -p aotaka-jstris --offline --locked --release`，再按影响选择根目录的集成测试。跨游戏必须指定 `--workspace`。主程序和 TBP 保留 0.13.0 标识，区分实验构建请使用记录里的引擎 SHA-256。

## Jstris 与 TETR.IO 双席配置

[对战配置与验收指南](docs/final/README.md)包含整局与风格导入导出、三套规则模板、搜索换席对照、对手池、非神经网络调参和八项目源码矩阵。

从 [config/default.toml](config/default.toml) 开始修改。举例来说，在 `[tactics]` 里写 `pc = "off"` 关闭主动全消，`opening = "prefer"` 偏好开局定式，`four_wide = "prefer"` 偏好四宽并要求保留连击。启动研究台后选择「新建实验」中的双席模板，或运行下列命令。

```sh
./dev run jstris match.jstris-cc 42
./dev run tetrio-s1 match.s1-pc 42
./dev run tetrio match.s2-pc 42
```

双席模板显式引用选手文件。旧命令保留原来的策略选择。S1 是独立的离线模型，适用边界见[配置、规则和复验](docs/stage11.md)。

## TETR.IO 联赛 S2 离线对战

构建后运行 `python3 -B browser/s2_lab.py`，打开[本机对战页](http://127.0.0.1:18766/)。两席可分别填任意正有限 PPS，填 `raw` 按动作实际耗时落块。改好速度、策略和种子，点“生成对局”。每局通过核验后可逐手检查，点“下载当前回放”可保存独立 HTML。服务仅监听本机，按 Ctrl+C 关闭。

PPS 是 60 Hz 物理时钟上的目标，重力强锁、路径长度和时限会影响实测值。默认逐手限速。任一席勾选“均速”可在落后时缩短后续等待，命令行等价写法为 `--pps avg:11.5,3.7`。也可只给一个数让双方同速。下面录制一局 2.7 对 4.25 PPS，核验后导出可逐帧查看的独立 HTML。

```sh
cargo build --release --locked
D=$(mktemp -d target/s2.XXXXXX)
target/release/aotaka --pps 2.7,4.25 s2-duel free:timing@sample tactical 198426783 1800 "$D/duel.json" --width 8 --depth 3
target/release/aotaka s2-replay "$D/duel.json"
target/release/aotaka s2-watch "$D/duel.json" "$D/duel.html"
echo "$D/duel.html"
```

回放可按左旋、右旋、180° 筛选旋消挖掘和续连。用 `target/release/aotaka s2-probe "$D/duel.json" 1 8 --routes` 检查动作序号 1 的首手和后续层有哪些落点被生成、保留和选中。新录像使用逐帧时钟 v2，旧录像按 v1 重放。

对局只使用本机引擎。详见[策略、批量换边和换招复盘](docs/tetrio-s2-vs.md)、[对照结果](docs/tetrio-s2-results.md)、[进度与批次](docs/tetrio-s2-progress.md)和[规则调查](docs/tetrio-s2-research.md)。S2 的 JSON 与下文 Jstris 的 `.tmr` 独立。

[联赛攻击表与高手 All-Spin 复盘](docs/tetrio-s2-allspin.md)给出 REN 0–16 的攻击、Gohan 等选手的搭盖与挖掘局面，以及如何离线生成同盘候选对照页。

## Steam 版 TGM3 与 TGM4 的离线 Bot

原生程序新增 [TGM 决策与校准](docs/tgm-steam.md)。支持 EXTRA 的 SHIRASE、MASTER 和本篇 MASTER、SHIRANUI。用 `target/release/aotaka tgm --help` 查看命令。模型只使用可见预览和本地局面，没有接入 Steam。下列命令录制并复验一局，重复运行时请换用新文件名。

```sh
target/release/aotaka tgm run shirase --style ars --adaptive --seed 42 --trace target/ti-42.jsonl
target/release/aotaka tgm verify target/ti-42.jsonl
target/release/aotaka tgm run ae-master --style srs --adaptive --seed 42
target/release/aotaka tgm rounds --rewind-level 1798 --finish-ice 18
python3 -B scripts/tgm_calibrate.py examples/tgm-calibration.jsonl
```

测试 [DAS、ARR 和漏键恢复](docs/tgm-steam.md#逐帧按键与操作校准)时启用 `--controls`。`stream` 按行核对观测，示例会依次给出 `Match`、`Mismatch`、`Replanned` 和 `Late`。`tgm_timing.py` 使用人工记录的 O 块逐帧横坐标拟合参数，随附数据为合成示例。

```sh
target/release/aotaka tgm stream shirase --controls < examples/tgm-stream.jsonl
python3 -B scripts/tgm_timing.py examples/tgm-timing.jsonl
target/release/aotaka tgm run ae-master --controls --adaptive --nodes 4096 --seed 42 --trace target/ae-input-42.jsonl
python3 -B scripts/tgm_probe.py target/ae-input-42.jsonl
```

## Jstris 浏览器观战

只用本机引擎就能比较两种策略。运行以下命令后打开[本地观战页](http://127.0.0.1:18765/)。也可以用 `python3 -B browser/watch.py --replay 对局.tmr` 回看已录制的比赛。有 `target/opponents/cc-tbp` 时，直接运行 `python3 -B browser/watch.py` 可观看对 Cold Clear 的同速比赛。

```sh
python3 -B browser/watch.py --lab spin tactics --pps 2.75 --p2-pps 3.025
```

在本地双人模式中可分别输入两方的策略和 PPS，点“新对局”重新计算。空格暂停，左右键逐个事件查看，拖动或切换 0.5–4 倍速只改变播放。按 `1` 或 `2` 跳到该席位下一次**零攻普通单消**，查看挖垃圾、挡涨、B2B 及随后连续消行产生的攻击与净送。回放地址末尾可加 `#p1=237` 定位到 P1 第 237 手。APP 与 APM 按实际落块数和模拟时钟计算。棋盘颜色、落点和数据来自经校验的对局，落下过程为示意动画。

按 `D` 暂停查看「消行明细」。按类型检查原始攻击、本方抵消、净送、对方抵消、对方实际涨行及仍在路上的行数。选择「孤立单消」可只复查没挖垃圾、没挡涨、断连前也没有攻击的普通零攻单消。这是回放标签，无法直接判定落点优劣。用 `Esc` 关掉明细。

比较同种子、同速度与相位的两局可用 `python3 -B browser/watch.py --replay 原局.tmr --compare 对照.tmr --export 对照.html`。导出的 HTML 在首次单方换招处暂停，按 A / B 在同一时刻切换，另可查看十手净送和终局。`--export` 写入新文件后退出。

服务仅监听本机。启动时会另存 `target/watch/index.html`，可离线回看初始局。对局生成默认等待 60 秒。高 PPS 需要算更多手，可在启动命令加 `--timeout 300`，也可用下方 CLI 录制后通过 `--replay` 载入。按 Ctrl+C 停止服务。

[深度攻防实验](docs/jstris-coach.md)在访客脚本选择「深度攻防 · 实验」，或用 TBP 的 `tm_style=coach`。可查看后台预搜、四手对手预测和多种假想局面的深度推演。实验策略尚未通过对战晋级验证。

[高 APP 实验](docs/jstris-app.md)提供可选的 `app` 策略，低压时扩展候选并优化每块攻击，危险时沿用动态攻防。可选的 `power`（反击 · 实验）在低盘面对大包垃圾时降低提前抵消的优先级。`chain`（连续旋消 · 实验）在此基础上保留 B2B 旋消路线，并尝试最多六行的全消。

## Jstris 本地对战

[Jstris 双人实验](docs/jstris-vs.md)介绍对手三手全消预警、单消效率、双 T 出手顺序及同盘换招。默认策略与权重保持原样。用 `spin` 作旋消和爆发对照，`spin-check` 复查被终层筛掉的首手，`pc-scout` 只观察对手全消，`pc-guard` 尝试保留抵消。各速度和策略的表现见[实测结果](docs/jstris-results.md)，运行条件见[实验进度](docs/jstris-progress.md)。

要看旋转如何挖掘或接连击，可运行 `python3 -B browser/watch.py --lab spin-180 tactics --pps 3.25 --p2-pps 2.75`，选择「必须 180°」或「旋转续 REN」，点「分解 P1」。[按键与对照示例](docs/jstris-rotations.md)包含一手必须同时有左旋、右旋和半转的 I 块挖掘。对手的三手全消预警也读取该席位公开的半转权限。

```sh
cargo build --release --locked --bin aotaka --example jstris
target/release/aotaka --threads 1 --pps 2.75 --p2-pps 3.025 lab spin-check spin 42 target/duo.tmr
target/release/aotaka replay target/duo.tmr
target/release/examples/jstris singles target/duo.tmr > target/singles.jsonl
python3 -B scripts/jstris_review.py singles target/singles.jsonl
```

`--pps` 默认 2，可用小数。模拟器按落块间隔 1–180,000 ms 接受约 0.005556–1,000 PPS。每席从起点累计纳秒周期，事件落到最近毫秒。`lab`、`battle`、`selfplay` 的 `--p2-pps` 可独设 P2，省略时跟随 P1。每局每席各保持固定速度。实际计算速度另计。给 `lab` 加 `--lab-ms 25` 会给双方每手相同的 25 ms 截止预算，超时改用预备的合法动作。预算需为正整数且不超过任一方周期。省略时使用策略自身的固定搜索规模。

[动态攻防实验](docs/jstris-tactics.md)提供可选的 `tactics` 策略。用 `target/release/aotaka --threads 1 --pps 2 lab tactics pc 42` 和上一版全消搜索对战。策略会比较续连、挖掘、爆发、保命和全消路线。访客脚本默认选择「动态攻防」，按每手显示来袭总行数、对手可见堆高和未来三手预测送出，短预览回退到基础搜索。

[Jstris 全消与连击实验](docs/jstris-tempo.md)增加了两个可选策略。用 `target/release/aotaka --threads 2 --pps 2 lab pc bag 42` 测试全消，或把 `pc` 换成 `tempo` 测试连击、火力和垃圾时序。访客脚本对应「全消搜索」与「全消与连击」。本地 CLI 默认策略不变。

[0.13.0 每局速度与实验搜索](docs/m14.md)介绍垃圾模拟、后台思考、选择性扩展、NNUE 和对手预测。用 `target/release/aotaka --threads 2 --pps 2 lab nova bag 42` 试跑，或在下一局将 `2` 改为 `0.5`、`5` 等数值。观战页默认策略保持原样。

[0.12.0 并行搜索与计时报告](docs/m13.md)记录了 1、2、4、8 线程对照。原生引擎默认单线程，使用 `target/release/aotaka --threads 2 timed target/opponents/cc-tbp bag 10 181000` 运行双线程计时对战，或用 `target/release/aotaka --threads 4 lab bag full 170000` 做固定搜索量对照。标准 Worker 的一次搜索为单线程，旋消实验的浏览器分区模式见[并行配置](docs/jstris-spin.md)。

[0.11.0 强力 Bot 源码对照与复盘报告](docs/m12.md)介绍袋尾推断、垃圾模拟和实验结果。可用 `target/release/aotaka lab bag full 42` 试跑，或用 `target/release/aotaka diagnose loss.tmr 96` 复盘同步对战中的 P1 败局。网页 Worker 可按请求选用 bag 或 rescue，默认行为不变。

[0.10.0 防守、计时对战和训练报告](docs/m11.md)记录了实验策略的适用条件和配对结果。构建后可用 `target/release/aotaka lab full adaptive 42` 对比两种策略。外部引擎使用 `target/release/aotaka timed target/opponents/cc-tbp full 10 42`，思考窗口单位为毫秒。实验策略仅在这两个原生命令中启用。

[0.9.0 分支复用和两步预测](docs/m10.md)记录了训练和实测结果。新权重 profiles/selfplay-177.json 仅供对照。[0.8.0 概率搜索、换洞和爆发实验](docs/m9.md)给出了两批验证结果。[0.7.0 的袋尾推断、连击与挖掘实验](docs/m8.md)记录了策略变化和配对结果。默认启用浅盘全消搜索、T 三消识别和连续 T 双消评估，见 [M6 攻击效率报告](docs/m6.md)。底层使用自博弈筛选的权重，参见 [M5 训练方法和对战结果](docs/m5.md)。使用 `target/release/aotaka --weights profiles/m3.json duel target/opponents/cc-tbp 42` 可在当前搜索中加载 M3 权重。另有强化 T 双消与连续攻击的实验版，见 [M4 对照结果](docs/m4.md)。运行 `cargo build --release --locked --features attack --target-dir target/offense`，用 `target/offense/release/aotaka` 启动进攻版。

```sh
cargo build --release --locked
target/release/aotaka solo 70000 500
target/release/aotaka duel greedy 42 beam.tmr
target/release/aotaka replay beam.tmr 115500
target/release/aotaka duel self 42
target/release/aotaka duel target/opponents/cc-tbp 42 cc.tmr
```

`duel <对手> [种子] [文件或-] [束宽] [深度]` 固定 P1 为束搜索。greedy 使用旧策略，self 启动同一程序的 TBP 子进程，其余参数值按本地可执行文件路径处理，只传入可信程序。束宽 1–256，深度 1–6，默认 24 × 6，深度 6 且能确定第七块时再扩展一层，attack 构建 24 × 5，空 Hold 时为额外预览留一个位置。传入的宽度与深度仅控制 P1。用 `-` 跳过保存。

本机已编译的两代 Cold Clear 位于 `target/opponents/cc-tbp` 和 `target/opponents/cold-clear-2`，清理构建目录后需重建。参阅 [M3 对战与耗时报告](docs/m3.md) 和[对手构建说明](docs/m2.md)。

`target/release/aotaka tbp` 以标准输入输出启动 [TBP MVP](https://github.com/tetris-bot-protocol/tbp-spec/blob/main/text/0000-mvp.md) 引擎，每行一个 JSON。支持可选 randomizer 的 seven_bag 状态及 move_info，nodes 统计本次枚举的候选总数，depth 是完成的层数。暂不支持 TBP2。若前端没有传参选项，可通过包装脚本加上 tbp 参数。

## 运行 M1 贪心对战

在项目目录执行以下命令。每次录制请使用新文件名，已有文件不会被覆盖。

```sh
cargo run --release --offline -- battle 42 example.tmr
cargo run --release --offline -- replay example.tmr 36500
```

第一条运行完整对局并保存文本记录。第二条展示 36.5 秒时最近一次结算后的双盘，并校验整局。省略时刻只校验。若时刻早于第一次落块则显示开局，超过结束时刻则显示终盘。

- `battle` 默认种子 42，只输出赛果。可选参数依次为种子、文件名、P2 首次落块的额外延迟。延迟为非负整数毫秒，须小于 P2 首次周期取整后的值。例如 `battle 7 offset.tmr 125`。
- 默认双方 2 PPS。P1 在 500 ms 首次落块，P2 在 500 ms 加相位时首次落块。180 秒仍存活判和，双方同时死亡判和。
- `winner` 表示胜者，`locks` 表示落块数，`attack` 是产生的攻击，`sent` 是抵消后送出的行数。错相可能造成双方落块次数不同。

## 阅读回放

首行记录回放版本和时钟。v1 记录种子、相位，周期固定为 500 ms。v2 记录种子、0、共同的整数毫秒周期。v3 记录种子、两个周期（毫秒，可有小数）和可选 P2 相位。启用半转时使用 `tm-local-v4 种子 P1周期 P2周期 P2相位 权限`，周期与相位的单位为毫秒。权限 1 仅允许 P1 半转，2 仅允许 P2，3 允许双方，旧版均禁用。

每个事件以毫秒时刻和双方动作开头。P 表示用当前块，S 表示先 Hold，随后 L/R 左右移、C/A 顺逆时针 90°、F 单次 180°、D 下移一格、H 硬降锁定。短横线表示本次等待。

每方依次记录块型和旋转、消行数、基础攻击、B2B 与 Combo 奖励、全消、原始攻击、抵消、送出、上涨、死亡及结算后状态。packets 的每一对数字是剩余行数与最早可上涨的绝对毫秒时刻。异速等待帧若累积超过 64 包，`packets=carry` 表示保留上一帧的完整队列，并追加对方当帧的净送（若有），到期时刻为当帧加 500 ms。cols 从左到右，每列 10 位十六进制数，最低位是底格。末行是赛果。

校验从初始种子重新发块，按已录动作逐格检查路径和结算，不再次调用 Bot 选招。每步比对事件与棋盘，报错时给出首个不一致的时间。它验证动作和结果的一致性，不承担文件防篡改认证。

## 本地规则

公开参考为 [Jstris 攻击表](https://jstris.jezevec10.com/about)、[垃圾与延迟说明](https://jstris.jezevec10.com/guide)及 [SRS 旋转资料](https://news.tetris.wiki/SRS)。下列实现含本地约定，未与站内逐帧校准。

| 环节 | 实验约定 |
|---|---|
| 发块与出生 | 10 列 40 行，底部 y=0，出生锚点 (4,20)。当前块加 5 预览，每轮至多一次 Hold。下一块出生受阻或垃圾挤出 40 行判负。 |
| 几何 | 支持双向 90° 踢墙与软降。`spin-180` 系列另开[单次 180° 与挖掘、续连复查](docs/jstris-rotations.md)。O 省去旋转。T 最后一次动作是旋转、三角占用时判旋，正面两角或 90° 第 5 次踢墙测试成功判 Full，否则 Mini。硬降有位移会清除旋转判定。 |
| 攻击 | 普通 1–4 消发 0/1/2/4。完整 T 旋 1–3 消发 2/4/6，Mini 单消 0、双消 1。四消和带消行的旋转延续 B2B，再次触发加 1。无消行保留 B2B，普通 1–3 消中断。 |
| 连击与全消 | 第一次连续消行从索引 0 查表，奖励为 0/0/1/1/1/2/2/3/3/4/4/4/5，末项封顶。不消行重置连击。全消固定发 10，覆盖其他奖励。 |
| 垃圾 | 先抵消最旧的包，未到期也可抵消。消行暂停上涨。未消行时插入全部已满 500 ms 的包，每包一个随机洞位。双方同刻先各自结算，再互发新包。 |
| 未校准项 | 站内 180° 动作执行（已核对公开回放器的静态踢墙表）、Mini 与第 5 次踢墙的计分差异、逐帧重力与锁定延迟、真实输入耗时、封顶与不可消行加压、精确洞位分布、全消叠加和同刻互攻细节。 |

## Jstris 模块与测试

- [落点搜索](crates/games/jstris/src/moves.rs)按列构建碰撞掩码，广度优先搜索可达位置，按占用格和旋转类型去重。首层保留可重放的最短动作路径，后续各层用[位并行枚举](crates/games/jstris/src/moves/frontier.rs)同时传播同一朝向和横坐标的所有可达高度。
- [发块](crates/games/jstris/src/supply.rs)将方块、洞位随机流分离。[贪心策略](crates/games/jstris/src/bot.rs)只评估当步，考虑高度、空洞、起伏、攻击和 B2B。该基线保持不变。
- [规则](crates/games/jstris/src/rules.rs)对每次实际锁定做逐格、位板双重结算。[对战调度](crates/games/jstris/src/arena.rs)负责时钟、双方交互与重放。

按需运行 `./dev bench geometry` 验证落点差分，`./dev bench replays` 验证 100 局回放及交换供给。参考搜索独立执行逐格碰撞、逐行下移和访问状态跟踪，但共享块形、踢墙表与 T 旋转分类。差分通过不能证明这些共用定义与 Jstris 完全一致。

[搜索模块](crates/games/jstris/src/search.rs)逐层保留评分最高的不同局面，合并相同的棋盘、暂存、队列游标、连击、B2B 和待收量。旋消搜索还区分模拟上涨高度。每次获取新预览再规划。完整 T 槽在副本上试填，实际攻击仍要求合法旋转。动态攻防等策略可使用公开对手视野预测攻击，普通贪心和基础束搜索保持独立。

[TBP 服务端](crates/games/jstris/src/tbp.rs)支持启动、建议、实际动作、队列补充与重置。[外部对手机制](crates/games/jstris/src/opponent.rs)逐个检查建议的块型、四格坐标和旋转判定，遇到垃圾插入时用 stop/start 重新发送真实棋盘。空列表或全部建议无效时记录 P2 弃权，超时和进程故障单独报错。回放可验证弃权前状态与弃权时刻，不能从动作日志独立证明对手为何弃权。

TBP 子进程互通由 `./dev verify` 验证。以下命令需要本机的 Cold Clear。每局保存回放并重新校验，评测目录须为空或尚不存在。

```sh
./dev bench jstris --start 20000 --pairs 10 --jobs 2 --out artifacts/cc-check
./dev bench latency --engine target/release/aotaka artifacts/cc-check/*.tmr
```

## Jstris 访客观战

[综合实战 · 并行满档（实验）](docs/adaptive-max/README.md)在标准访客观战菜单中提供 `adaptive_max`，组合多手计划、公开敌情与分区搜索，保留原有默认策略。

在 Chrome 内可临时加载独立 WASM Worker。构建需要 Rust 的 wasm32-unknown-unknown 目标和 Python 3。

```sh
rustup target add wasm32-unknown-unknown
python3 browser/build.py
```

使用 `python3 browser/build.py --attack` 可将进攻版单独生成到 `target/browser-attack/`。默认生成的 `target/browser/aotaka.js` 是自包含的 TBP Worker。`target/browser/guest.js` 是包含该 Worker 的临时网页适配器。它依赖 Jstris v1.40.1 客户端内部接口，非官方插件，页面升级可能失效。

1. 以未登录访客打开 [机器人模式](https://jstris.jezevec10.com/play/bot)，等地址变为 `?play=10`，点 Cancel。
2. 在 Chrome 开发者工具 Sources → Snippets 中运行自行构建且已检查的 guest.js。再点 Bot select，随后 Cancel。
3. 先选择策略和对手，填入“我方 PPS”（默认 2）。“对手 PPS”留空时跟随我方，也可分别填 3.25 和 2.75 等小数。点击“加载双方 Bot”，等待握手完成后点击“开始观战”。显示的是目标速度，实际速度受计算和客户端调度影响。适配器只对当前访客标签页有效，刷新即清除。不要将临时配置通过 Apply 保存到常用设置。访客侧缺少可靠的对手相位，依赖精确到达时刻的策略留在本地实验。
4. 新局调用后立即将本地房间的 saveResults 置为 false。该标志不能保证网站无网络日志。只用于访客 Bot 观战，不进入公开匹配。

## 许可证

Aotaka 自有代码采用 [MIT 许可证](LICENSE)。第三方代码和数据保留各自的[许可和来源](third_party/README.md)，其中 Cold Clear 的定式源文件采用 MPL-2.0。
