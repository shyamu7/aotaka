# Tetrisbot · 本地 1v1 对战实验

0.13.0 实验版。支持束搜索、贪心基线与外部 TBP 引擎，双方独立 7-bag。Rust 1.88+，协议使用 serde_json。首次构建请用 `cargo build --release --locked` 下载依赖，之后可以离线运行。

## 浏览器观战

本机已有 `target/opponents/cc-tbp` 时，运行 `python3 browser/watch.py`，打开 [本地观战页](http://127.0.0.1:18765/)。首次载入自动播放一局。在“下局 PPS”输入双方速度，点“新对局”调用本机两个引擎重新计算。默认 2 PPS，每局固定，底部倍速只改变回放速度。空格暂停或播放，左右键逐块查看，支持拖动与 0.5–4 倍速。棋盘颜色、落点和数据来自经校验的对局，落下过程为示意动画。APP 与 APM 按模拟时间计算。

服务仅监听本机。启动时会另存 `target/watch/index.html`，可离线打开回看初始局。离线版不能生成新对局。按 Ctrl+C 停止本地服务。

[深度攻防实验](docs/jstris-coach.md)在访客脚本选择「深度攻防 · 实验」，或用 TBP 的 `tm_style=coach`。可查看后台预搜、四手对手预测和多种假想局面的深度推演。实验策略尚未通过对战晋级验证。

[高 APP 实验](docs/jstris-app.md)提供可选的 `app` 策略，低压时扩展候选并优化每块攻击，危险时沿用动态攻防。可选的 `power`（反击 · 实验）在低盘面对大包垃圾时降低提前抵消的优先级。`chain`（连续旋消 · 实验）在此基础上保留 B2B 旋消路线，并尝试最多六行的全消。

## 运行本地对战

[动态攻防实验](docs/jstris-tactics.md)提供可选的 `tactics` 策略。用 `target/release/tetrisbot --threads 1 --pps 2 lab tactics pc 42` 和上一版全消搜索对战。策略会比较续连、挖掘、爆发、保命和全消路线。访客脚本默认选择「动态攻防」，按每手显示来袭总行数、对手可见堆高和未来三手预测送出，短预览回退到基础搜索。

[Jstris 全消与连击实验](docs/jstris-tempo.md)增加了两个可选策略。用 `target/release/tetrisbot --threads 2 --pps 2 lab pc bag 42` 测试全消，或把 `pc` 换成 `tempo` 测试连击、火力和垃圾时序。访客脚本对应「全消搜索」与「全消与连击」。本地 CLI 默认策略不变。

[0.13.0 每局速度与实验搜索](docs/m14.md)介绍垃圾模拟、后台思考、选择性扩展、NNUE 和对手预测。用 `target/release/tetrisbot --threads 2 --pps 2 lab nova bag 42` 试跑，或在下一局将 `2` 改为 `0.5`、`5` 等数值。观战页默认策略保持原样。

[0.12.0 并行搜索与计时报告](docs/m13.md)记录了 1、2、4、8 线程对照。原生引擎默认单线程，使用 `target/release/tetrisbot --threads 2 timed target/opponents/cc-tbp bag 10 181000` 运行双线程计时对战，或用 `target/release/tetrisbot --threads 4 lab bag full 170000` 做固定搜索量对照。浏览器 Worker 仍使用单线程。

[0.11.0 强力 Bot 源码对照与复盘报告](docs/m12.md)介绍袋尾推断、垃圾模拟和实验结果。可用 `target/release/tetrisbot lab bag full 42` 试跑，或用 `target/release/tetrisbot diagnose loss.tmr 96` 复盘同步对战中的 P1 败局。网页 Worker 可按请求选用 bag 或 rescue，默认行为不变。

[0.10.0 防守、计时对战和训练报告](docs/m11.md)记录了实验策略的适用条件和配对结果。构建后可用 `target/release/tetrisbot lab full adaptive 42` 对比两种策略。外部引擎使用 `target/release/tetrisbot timed target/opponents/cc-tbp full 10 42`，思考窗口单位为毫秒。实验策略仅在这两个原生命令中启用。

[0.9.0 分支复用和两步预测](docs/m10.md)记录了训练和实测结果。新权重 profiles/selfplay-177.json 仅供对照。[0.8.0 概率搜索、换洞和爆发实验](docs/m9.md)给出了两批验证结果。[0.7.0 的袋尾推断、连击与挖掘实验](docs/m8.md)记录了策略变化和配对结果。默认启用浅盘全消搜索、T 三消识别和连续 T 双消评估，见 [M6 攻击效率报告](docs/m6.md)。底层使用自博弈筛选的权重，参见 [M5 训练方法和对战结果](docs/m5.md)。使用 `target/release/tetrisbot --weights profiles/m3.json duel target/opponents/cc-tbp 42` 可在当前搜索中加载 M3 权重。另有强化 T 双消与连续攻击的实验版，见 [M4 对照结果](docs/m4.md)。运行 `cargo build --release --locked --features attack --target-dir target/offense`，用 `target/offense/release/tetrisbot` 启动进攻版。

```sh
cargo build --release --locked
target/release/tetrisbot solo 70000 500
target/release/tetrisbot duel greedy 42 beam.tmr
target/release/tetrisbot replay beam.tmr 115500
target/release/tetrisbot duel self 42
target/release/tetrisbot duel target/opponents/cc-tbp 42 cc.tmr
```

`duel <对手> [种子] [文件或-] [束宽] [深度]` 固定 P1 为束搜索。greedy 使用旧策略，self 启动同一程序的 TBP 子进程，其余参数值按本地可执行文件路径处理，只传入可信程序。束宽 1–256，深度 1–6，默认 24 × 6，深度 6 且能确定第七块时再扩展一层，attack 构建 24 × 5，空 Hold 时为额外预览留一个位置。传入的宽度与深度仅控制 P1。用 `-` 跳过保存。

本机已编译的两代 Cold Clear 位于 `target/opponents/cc-tbp` 和 `target/opponents/cold-clear-2`，清理构建目录后需重建。参阅 [M3 对战与耗时报告](docs/m3.md) 和[对手构建说明](docs/m2.md)。

`target/release/tetrisbot tbp` 以标准输入输出启动 [TBP MVP](https://github.com/tetris-bot-protocol/tbp-spec/blob/main/text/0000-mvp.md) 引擎，每行一个 JSON。支持可选 randomizer 的 seven_bag 状态及 move_info，nodes 统计本次枚举的候选总数，depth 是完成的层数。暂不支持 TBP2。若前端没有传参选项，可通过包装脚本加上 tbp 参数。

## 运行 M1 贪心对战

在项目目录执行以下命令。每次录制请使用新文件名，已有文件不会被覆盖。

```sh
cargo run --release --offline -- battle 42 example.tmr
cargo run --release --offline -- replay example.tmr 36500
```

第一条运行完整对局并保存文本记录。第二条展示 36.5 秒时最近一次结算后的双盘，并校验整局。省略时刻只校验。若时刻早于第一次落块则显示开局，超过结束时刻则显示终盘。

- `battle` 默认种子 42，只输出赛果。可选参数依次为种子、文件名、P2 首次落块的额外延迟（0–499 ms）。例如 `battle 7 offset.tmr 125`。
- 两边都是 2 PPS。P1 在 500 ms 首次落块，P2 在 500 ms 加相位时首次落块。时间是模拟值。180 秒仍存活判和，双方同时死亡判和。
- `winner` 表示胜者，`locks` 表示落块数，`attack` 是产生的攻击，`sent` 是抵消后送出的行数。错相可能造成双方落块次数不同。

## 阅读回放

首行是规则与记录版本、种子、相位。每个事件以毫秒时刻和双方动作开头。P 表示用当前块，S 表示先 Hold，随后 L/R 左右移、C/A 顺逆时针 90°、D 下移一格、H 硬降锁定。短横线表示本次等待。

每方依次记录块型和旋转、消行数、基础攻击、B2B 与 Combo 奖励、全消、原始攻击、抵消、送出、上涨、死亡及结算后状态。packets 的每一对数字是剩余行数与最早可上涨的绝对毫秒时刻。cols 从左到右，每列 10 位十六进制数，最低位是底格。末行是赛果。

校验从初始种子重新发块，按已录动作逐格检查路径和结算，不再次调用 Bot 选招。每步比对事件与棋盘，报错时给出首个不一致的时间。它验证动作和结果的一致性，不承担文件防篡改认证。

## 本地规则 tm-local-v1

公开参考为 [Jstris 攻击表](https://jstris.jezevec10.com/about)、[垃圾与延迟说明](https://jstris.jezevec10.com/guide)及 [SRS 旋转资料](https://news.tetris.wiki/SRS)。下列实现含本地约定，未与站内逐帧校准。

| 环节 | 实验约定 |
|---|---|
| 发块与出生 | 10 列 40 行，底部 y=0，出生锚点 (4,20)。当前块加 5 预览，每轮至多一次 Hold。下一块出生受阻或垃圾挤出 40 行判负。 |
| 几何 | 支持双向 90° 踢墙与软降。O 省去旋转。T 最后一次动作是旋转、三角占用时判旋，正面两角或第 5 次踢墙测试成功判 Full，否则 Mini。硬降有位移会清除旋转判定。 |
| 攻击 | 普通 1–4 消发 0/1/2/4。完整 T 旋 1–3 消发 2/4/6，Mini 单消 0、双消 1。四消和带消行的旋转延续 B2B，再次触发加 1。无消行保留 B2B，普通 1–3 消中断。 |
| 连击与全消 | 第一次连续消行从索引 0 查表，奖励为 0/0/1/1/1/2/2/3/3/4/4/4/5，末项封顶。不消行重置连击。全消固定发 10，覆盖其他奖励。 |
| 垃圾 | 先抵消最旧的包，未到期也可抵消。消行暂停上涨。未消行时插入全部已满 500 ms 的包，每包一个随机洞位。双方同刻先各自结算，再互发新包。 |
| 未校准项 | 180°、逐帧重力与锁定延迟、真实输入耗时、封顶与不可消行加压、精确洞位分布、全消叠加和同刻互攻细节。 |

## 模块与测试

- [落点搜索](src/moves.rs)按列构建碰撞掩码，广度优先搜索可达位置，按占用格和旋转类型去重。首层保留可重放的最短动作路径，后续各层用[位并行枚举](src/moves/frontier.rs)同时传播同一朝向和横坐标的所有可达高度。
- [发块](src/supply.rs)将方块、洞位随机流分离。[贪心策略](src/bot.rs)只评估当步，考虑高度、空洞、起伏、攻击和 B2B。该基线保持不变。
- [规则](src/rules.rs)对每次实际锁定做逐格、位板双重结算。[对战调度](src/arena.rs)负责时钟、双方交互与重放。

```sh
python3 -B -m unittest discover -s scripts
cargo fmt --check
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline --release -- --include-ignored --nocapture
```

完整测试包含两组各 10,000 个局面的落点差分，一组使用随机垃圾，一组按 7-bag 和 Hold 从空盘生成，并对 100 场本地对战重新校验。参考搜索独立执行逐格碰撞、逐行下移和访问状态跟踪，但共享块形、踢墙表与 T 旋转分类。差分通过不能证明这些共用定义与 Jstris 完全一致。

[搜索模块](src/search.rs)逐层保留评分最高的不同局面，合并相同的棋盘、暂存、队列游标、连击、B2B 和待收量。首步确定后，每次获取新预览再规划。评分区分四消井、T 槽、普通空洞和高堆风险，奖励连续高效攻击。完整 T 槽在副本上试填，实际攻击仍要求合法旋转。当前未做对手预测。

[TBP 服务端](src/tbp.rs)支持启动、建议、实际动作、队列补充与重置。[外部对手机制](src/opponent.rs)逐个检查建议的块型、四格坐标和旋转判定，遇到垃圾插入时用 stop/start 重新发送真实棋盘。空列表或全部建议无效时记录 P2 弃权，超时和进程故障单独报错。回放可验证弃权前状态与弃权时刻，不能从动作日志独立证明对手为何弃权。

完整测试还包含 100 对交换供给的束搜索对战和 TBP 子进程互通。另可运行以下脚本与本机的 Cold Clear 比赛。每局保存回放并重新校验，评测目录须为空或尚不存在。

```sh
python3 scripts/bench.py --start 20000 --pairs 10 --jobs 2 --out target/cc-check
python3 scripts/latency.py --engine target/release/tetrisbot target/cc-check/*.tmr
```

## Jstris 访客观战

在 Chrome 内可临时加载独立 WASM Worker。构建需要 Rust 的 wasm32-unknown-unknown 目标和 Python 3。

```sh
rustup target add wasm32-unknown-unknown
python3 browser/build.py
```

使用 `python3 browser/build.py --attack` 可将进攻版单独生成到 `target/browser-attack/`。默认生成的 `target/browser/tetrisbot.js` 是自包含的 TBP Worker。`target/browser/guest.js` 是包含该 Worker 的临时网页适配器。它依赖 Jstris v1.40.1 客户端内部接口，非官方插件，页面升级可能失效。

1. 以未登录访客打开 [机器人模式](https://jstris.jezevec10.com/play/bot)，等地址变为 `?play=10`，点 Cancel。
2. 在 Chrome 开发者工具 Sources → Snippets 中运行自行构建且已检查的 guest.js。再点 Bot select，随后 Cancel。
3. 先选择策略和双方速度（默认 2 PPS），点击右下角“加载 Tetrisbot 和 ColdClear”，等待握手完成后点击“开始观战”。适配器只对当前访客标签页有效，刷新即清除。不要将临时配置通过 Apply 保存到常用设置。
4. 新局调用后立即将本地房间的 saveResults 置为 false。该标志不能保证网站无网络日志。只用于访客 Bot 观战，不进入公开匹配。
