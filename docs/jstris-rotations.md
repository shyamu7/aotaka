# Jstris 的左旋、右旋与 180°

首选复查 5 PPS、交换供给后的 626503-1。两条路线只在 P1 第 362 手强制不同的动作，P2 同刻动作不变，此后双方根据各自看到的局面重新决策。先看当手抵消，再看十手内实际上涨。

对照中 164 个半转独占挖掘或续连机会的采用、放弃与实际效果，以及配对区间和浏览器验证，见[旋转实测](jstris-rotation-results.md)。

## 复现七步分解

在任务树根目录执行，输出文件须用新文件名。种子是回放头中的实际种子。`626503-1` 表示脚本用起始种子 626503 交换供给后的第二场。

```sh
cargo build --release --locked --bin tetrisbot --example jstris --example watch
target/release/tetrisbot --threads 1 --pps 5 lab spin-180 spin 15111065706837008964 target/flip-base.tmr
target/release/examples/jstris change spin-180 spin 362 PLH target/flip-base.tmr target/flip-without.tmr
python3 -B browser/watch.py --replay target/flip-without.tmr --compare target/flip-base.tmr --export target/flip-demo.html
```

打开 `target/flip-demo.html`，按 B，点「分解 P1」。第 362 手发生在 72.4 秒。起始盘面的 Hold 为 I，当前块为 Z。P1 的 `SADDDDDDDDDDAFCH` 依次为换出 I、左旋、软降 10 格、左旋、180°、右旋、硬降。图卡里的测试编号从原位的 1 数起。第 5 步用第 2 个测试，翻转后的四格和第 4 步完全相同，朝向已经从下变为上。第 6 步右旋用第 4 个测试踢入第 2 列。在搜索途中只按占格去重会漏掉这个解。

| 这手与后续 | A 只在当手改用 `PLH` | B 允许全套旋转 |
|---|---:|---:|
| 消到垃圾行 | 0 | 4 |
| 连续消行手数 | 0 | 4 |
| 当手攻击、抵消、净送 | 0、0、0 | 5、2、3 |
| 当手己方涨行 | 2 | 0 |
| 含当手十手净送 | 12 | 12 |
| 十手己方、对方涨行 | 2、6 | 0、5 |
| 两次匹配重采样的十手净送 | 10、11 | 9、13 |
| 终局 | 180 秒平 | 180 秒平 |

两条路线都使用相同的 180° 权限，A 仅把这一手指定为普通搜索选出的动作。测试「是否必须」时另外逐个删除输入。禁用左旋、右旋、180° 中的任何一种，都找不到当手消行，穷举包括当前块和 Hold。见[独立逐格测试](../crates/games/jstris/src/moves/tests.rs)和[真实盘面测试](../crates/games/jstris/src/arena/review/tests.rs)。

## 旋转、搜索与协议

- `A` 左旋，`C` 右旋，`F` 单次 180°。`L`、`R` 为平移，`D` 逐格软降，`H` 硬降。前缀 `P` 用当前块，`S` 用 Hold。连续两个 90° 需要合法的中间朝向，按一次 `F` 直接测试相反朝向。O 的占格不变，省略其旋转。
- 本地 y 向上。半转先试原位，失败后只沿起始朝向试一格。起始朝上、右、下、左依次偏移 `(0,1)`、`(1,0)`、`(0,-1)`、`(-1,0)`。I 的轴心补偿已在四套形状中。半转没有 90° 的第 5 次踢墙升级。软降或硬降有位移会消除末次旋转性质，零距离硬降保留。本地攻击按[裁判](../crates/games/jstris/src/rules.rs)结算。挖掘和续连适用于所有块，非 T 的转入不额外给 T 旋分。
- [首手](../crates/games/jstris/src/moves.rs)用广度优先搜索还原输入。[后续层](../crates/games/jstris/src/moves/frontier.rs)用位集保存同一朝向与列的可达高度。逐个源高度按优先级决定能否踢墙，已原位成功的高度不得再产生踢墙落点。终点按四个占格与旋消分类合并。图缓存区分旋转规则。己方全消、定式和后续层使用本次选择的输入集。对手三手全消精算按其公开权限枚举，含 Hold、后续层与离线单包上涨前后。普通三手攻击估计保持双向 90°，仍可能低估部分覆盖下的落点。
- [回放 v4](../crates/games/jstris/src/arena/clock.rs)逐席标记可用的输入。普通策略继续使用旧格式。重放只验证已记录动作。分解图由裁判逐输入产生，移动合并成直线，旋转只显示成功的姿态。显示时间只示意次序，实验固定落块时钟，没有把软降格数或连按按键折算成站内实际耗时。
- [TBP](../crates/games/jstris/src/tbp.rs)发送最终落点和旋消分类。对相应策略可从 `move_info.inputs` 查路径，使用 `F` 时检查 `requires_180` 和 `quarter_same_cells`。协议接收方控制如何执行。离线原生与 Worker 结果不能验证网页客户端实际按过哪些键。`attack` 构建的 TBP 回退到 Power 并打标。访客脚本中 180° 为可选实验，预警需要明确相位的策略保留在本地实验中。没有在网站进行对战。

| P1 参数 | 当手允许的动作和取舍 |
|---|---|
| `spin` | 左、右 90°，原旋消与爆发对照 |
| `spin-180` | 每次搜索都允许单次半转，无额外按键奖励 |
| `spin-180-gate` | 分别对当前块和 Hold 可用块，判断半转是否扩大落点集合。任一增大时本次整棵搜索使用 `spin-180`，否则用 `spin`。可以选择不消行。这个条件可能错过提早铺路的机会 |
| `spin-180-dig` | 在 `spin-180` 上将底部连续单孔行从最多两段扩至全部段。只用判断前可见几何，可能将自建井当作垃圾 |
| `spin-180-cover` | 在 `spin-180` 上检查全消来袭时的出生风险。高盘选择零攻单消且可能挡不住时，用同一宽度和旋转权限另查一条能在全消后抵消更多的路线。保留原截止时间。预测不进入裁判的真实垃圾队列 |

规则证据和适用范围如下。

- Jstris [用户模式的旋转指令](https://github.com/jezevec10/jstris-guide/blob/4ff736eb77bd9af8a4bd39c5814f416ac053a087/usermode.md#L1661-L1668)区分 −1、1、2，另见[旋消模式](https://github.com/jezevec10/jstris-guide/blob/4ff736eb77bd9af8a4bd39c5814f416ac053a087/usermode.md#L1974-L1984)与[攻击表](https://github.com/jezevec10/jstris-guide/blob/4ff736eb77bd9af8a4bd39c5814f416ac053a087/guide.md#L156-L172)。按键指令不能单独证明完整踢墙表。
- 两次半转测试参考 [alpha-tetris](https://github.com/hojmax/alpha-tetris/blob/d3198682efac69bb9d8e3f144c4605cb7d0afb61/tetris_core/src/game/kicks.rs#L69-L98)、[tetris-io 对照说明](https://github.com/bojackduy/tetris-io/blob/ea006d97719091ce6d0727bd93755782b2874b2c/docs/JSTRIS_PARITY.md#L299-L308)及其[实现](https://github.com/bojackduy/tetris-io/blob/ea006d97719091ce6d0727bd93755782b2874b2c/src/domain/rules.rs#L463-L490)，并与 [solution-finder 的 Jstris 表](https://github.com/knewjade/solution-finder/blob/0e7c935a5399159a3d9c42fb8721e3c6842ae17d/kicks/jstris180.properties#L73-L106)交叉核对。第三方[旋消分类](https://github.com/hojmax/alpha-tetris/blob/d3198682efac69bb9d8e3f144c4605cb7d0afb61/tetris_core/src/game/tspin.rs#L44-L73)和[Mini 的攻击定义](https://github.com/bojackduy/tetris-io/blob/ea006d97719091ce6d0727bd93755782b2874b2c/src/domain/rules.rs#L1864-L1875)与仓库既有模型存在差异。本轮对照保持 90° 第 5 测试升级、Mini 与 B2B 计算一致，尚无逐帧站内校准。
- 2026-12-29 直接复核 [Jstris 公开回放器](https://s.jezevec10.com/js/replayer.js?id=660e256050b5a801c998) 的 `getBlockSets`。本次返回内容 SHA-256 为 `49b8660e56333d094aadc792d9a9463e3243ca4e4ed82b33c7c1c35abac6619c`，与上面第三方记录的旧摘要不同。按 I、T、J、L、S、Z 四个朝向展开左旋、右旋、半转的测试序列，逐项核对 72 组、288 个偏移及顺序，全部与本地一致。O 的半转只有原位，未纳入前述统计。仅检查公开数值表，没有执行外部程序。表相同不能证明客户端逐帧走到同一个位置，也不能证明旋消计分一致。
- [zxcl 的全消生成器](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/movegen.rs#L197-L226)对 I 的半转只试原位，其他五种旋转块用两项。其[对照对象](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/movegen.rs#L9-L12)是四行全消图。第 362 手用回放器的表和本地出生、碰撞约定，独立逐格枚举 I 与 Z。允许第二次测试时只有 I 竖放第 2 列可消四行，仅撤去 I 的第二次半转测试就没有任何消行。删除任一旋转方向也都没有消行。四行全消图的限制不能照搬到挖掘。
- [Cobra Movegen 的基准配置](https://github.com/Kixenon/cobra-movegen/blob/acf7e2507b4b950301655c8b1db7c73b20017ba3/apps/bench.cpp#L26-L39)默认 SRS 且关闭 180°，[生成器](https://github.com/Kixenon/cobra-movegen/blob/acf7e2507b4b950301655c8b1db7c73b20017ba3/src/col/movegen.hpp)按配置增加半转。项目按每席权限控制。按当手新增落点再开半转是本次的实验假设。
- [Blockfish 的挖掘目标](https://github.com/blockfish/blockfish/blob/739953f9331b7648f269fc52cff5aae330108ccd/blockfish-engine/src/ai/b_star.rs#L237-L265)和[输入路径恢复](https://github.com/blockfish/blockfish/blob/739953f9331b7648f269fc52cff5aae330108ccd/blockfish-engine/src/ai/analysis.rs#L239-L260)提示要分开检查挖到垃圾与执行动作。挖掘竞速没有本实验的对方压力。[Cold Clear 的首手选择](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L150-L172)按中央列高度与已知来袭选接得住的候选，否则保留高爆发后备。这里扩展到可能出现的全消包，使用公开可见的下一个方块检测出生碰撞，仍容许对手放弃全消。
- [TBP 标准落点](https://github.com/tetris-bot-protocol/tbp-spec/blob/31a589f4d1b53e4ce24c9fcc052865407d849457/text/0000-mvp.md#L141-L176)与[公开客户端](https://s.jezevec10.com/js/bot.js?v=1.40.1)只支持对外部可见字段作出结论。路径和单键必要性为本地扩展。

## 同一盘面怎样查缺少了哪种旋转

```sh
target/release/examples/jstris rotations target/flip-base.tmr > target/flip-keys.jsonl
python3 -B scripts/jstris_review.py rotations target/flip-keys.jsonl
target/release/examples/jstris fork spin-180 spin spin 10 2 362 target/flip-base.tmr > target/flip-362.jsonl
python3 -B scripts/jstris_review.py rank target/flip-362.jsonl
python3 -B scripts/jstris_digs.py --watch target/release/examples/watch target/flip-base.tmr
```

`rotations` 逐手比较两套输入，从同一盘面同时检查当前块和 Hold，空 Hold 可用下一块。`totals.extra` 表示多了至少一种终点。`required` 表示实际采用的结果在双向 90° 集合里不存在。`only_dig`、`only_ren` 表示即使换块换位，仅靠 90° 也无法当手挖掘或续连。`critical` 只列已成功挖掘或续连的落块，分别删除 A、C、F 后保留所有其他输入，若无任意同类可行结果，记录缺不了的键。`ACF` 表示三种操作单独去掉任意一种都会失败。成功挖掘只要求清掉任一带垃圾格的行，成功续连只要求前一手有消行且当手继续消。格子来源只在回放验证中读取。

汇总时分开传入不同策略的文件。按双方周期、相位、权限、席位分组。同组重复种子会被拒绝。历史诊断若没有 `critical`，仅并入基本计数，`audited_locks` 给出有逐键标签的覆盖手数。`examples` 按必要键数、挖掘和净送列出三个复查入口。组合标签有重叠，不能把三种旋向的必要次数直接相加。

从只用左右旋的原局反向查漏时，运行以下命令。`flip` 为新消行中按当手原始攻击、消行数降序，再按输入长度、字典序升序选出的一个。`flip-2` 等为同一局面的其他可选手，不重复计样本。`spin-180` 给出放开后自然选择的结果。若只改路径且前缀、占格与判定相同，归为同一决定。

```sh
target/release/tetrisbot --threads 1 --pps 5 lab spin spin 610500 target/quarter-base.tmr
target/release/examples/jstris fork spin spin flips 10 2 auto target/quarter-base.tmr > target/quarter-flips.jsonl
python3 -B scripts/jstris_review.py rank target/quarter-flips.jsonl
```

也可输入原本已能使用半转的录像。此时 `original` 是 spin-180 原选，`spin` 是仅当手改用双向 90°，`flip` 和 `flip-2` 等是按上述次序列出的新消行。所有分支从第二手恢复到原来的策略。目标可以是一次原来有能力却放弃的挖掘或续连。策略权限必须与回放头一致，原局动作和未改动的对手招式也要复算一致。

```sh
target/release/tetrisbot --threads 1 --pps 5 lab spin-180 tactics 627500 target/flip-missed.tmr
target/release/examples/jstris fork spin-180 tactics flips 10 4 360 target/flip-missed.tmr > target/flip-missed.jsonl
python3 -B scripts/jstris_review.py rank target/flip-missed.jsonl
```

## 对手能否用半转全消

用相同回放只改变观察者认识的旋转规则。对局验证始终按原来两席的权限和录制动作执行。两次输出分开统计，防止把同一手计入两次。

```sh
target/release/tetrisbot --threads 1 --pps 3.25 lab spin-180 tactics 627340 target/flip-scout.tmr
target/release/examples/jstris alert-90 target/flip-scout.tmr > target/flip-scout-90.jsonl
target/release/examples/jstris alert target/flip-scout.tmr > target/flip-scout-180.jsonl
python3 -B scripts/jstris_review.py alerts target/flip-scout-90.jsonl
python3 -B scripts/jstris_review.py alerts target/flip-scout-180.jsonl
```

看 P1 锁定第 12、13、14 手之后的三个窗口。这里第 15 手只有一次全消。第 12 手以后尚未收到下一手的 5 行新包，早期可行解的净送值可能不同于最终送出量。三手预警与切换防守的条件见[双人实验](jstris-vs.md#全消预警和应对)。

## 挖掘与续连的用量

`D` 表示 `target/experiments/turns`。D/duel 每种 P1 64 局，P2 用 spin，固定单线程、相同权重。2、5、3.25 同速与 1.65 对 2.15 每组 8 对。对 D/directions 的逐键复查，P1 spin-180 共 32,698 手，挖到垃圾 5,808 手，进入连击状态 12,365 手，接上 6,348 手。

| 旋转 | 路径含此键 | 实际挖掘 | 挖掘必须用 | 实际续连 | 续连必须用 |
|---|---:|---:|---:|---:|---:|
| 左旋 A | 9,905 | 2,752 | 33 | 2,507 | 30 |
| 右旋 C | 10,448 | 2,883 | 27 | 2,673 | 30 |
| 180° F | 2,945 | 325 | 17 | 620 | 37 |

- 场上有 688 手增添了落点，234 手新增可消行的落点。Bot 真正采用了 263 手 90° 得不到的结果，其中 90 手有消行，全部含软降，21 手挖到垃圾，48 手续连。若要求任何当手消行都必须用 F，有 100 次机会、58 次采用。独占挖掘 26 次、采用 17 次，独占续连 44 次、采用 37 次。
- 只用左右旋的开发组另有 160 局 73,395 手。分别去掉 A 和 C，75 和 73 手将完全无法当手挖掘，76 和 82 手将完全无法续连。补上 F 可扩大 698 手的落点，270 手可增加消行选择，其中 19 手必须靠 F 才能挖掘或续连。放开后自然选中 F 仅 3 手，另 1 手改用不同的普通落点。
- 可以对照 `D/bands/626-spin-180.json`。按可见几何只认底部前两段单孔行，命中 3,966 手真实挖掘、另有 2,079 手误判。扩大到所有连续单孔行后命中 5,808 手，但误判升至 4,172 手。误判来自玩家自己堆成的井。这是检测召回和误判的代价，是否值得采用还要看整局。

## 只改变第一手的影响

保持同刻 P2 的动作，后续每个决策点双方重搜。下表全为允许或强制 F 的一侧减只用双向 90° 选招的一侧。均以含当手十次 P1 落块为上限，若提前结束取实际发生值。涨行差指对方真实上涨减己方真实上涨。「新供给」在同一决策点保留可见块、Hold 和已知来袭后另采两条后续，先在同一个局面内平均。最后一列同局按时间只取不重叠的十手窗口，再对每处三条供给取均值。

| 来源与干预 | 局面 | 原供给净送增/减/平 | 原供给净送差 | 原供给涨行差变化 | 新供给净送差 | 不重叠局面数与净送差 |
|---|---:|---:|---:|---:|---:|---:|
| 开发组，有新增消行就允许 F 自选 | 270 | 3/7/260 | −0.08 | −0.06 | −0.02 | 201 / −0.04 |
| 同组，强行使用首选新增消行 | 270 | 39/208/23 | −4.04 | −3.84 | −4.52 | 201 / −4.52 |
| 同组，限 19 个独占挖掘或续连机会，强打 | 19 | 2/15/2 | −3.00 | −1.47 | −2.74 | 18 / −2.81 |
| 实战已采用独占消行，再收回当手 F | 90 | 59/17/14 | +2.50 | +1.59 | +2.78 | 87 / +2.73 |
| 其中实际续连 | 48 | 33/8/7 | +3.25 | +1.75 | +3.16 | 46 / +3.33 |
| 其中实际挖掘 | 21 | 15/2/4 | +2.48 | +0.90 | +3.14 | 19 / +2.77 |
| 两策略首次选择不同结果 | 63 | 14/32/17 | −0.98 | −0.44 | −1.20 | 63 / −1.13 |

D/probes、D/used、D/diverged 的 270、90、63 处已用更严格的同刻对手动作和旋转权限重算。该表是局面诊断，选择偏差很大。已采用的 90 手有 2 个原局十手生存窗口截尾，剩余有一手由死亡转为存活，一手相反。首分歧的 63 手中有 61 手根本没有新增终点，输入长度与后续搜索也会改变首手。因此另做了按当手可达性开关的实验。

### 两手零攻单消，为什么处理相反

- 1.65 对 2.15，626165-1 第 97 手。手上有 2 行将在 317 ms 后到期。换出 J 以 `SLLLDDDDDDDDDDRFH` 续连，当手没有挖掘也没有攻击。原局十手己方上涨由 13 降至 8，净送由 0 增至 3。拿掉这一手翻转，第 106 手死亡，保留则打满 180 秒。
- 2 PPS，626202-1 第 339 手。换出 L 以 `SLLLADDDDFH` 续连，当手没有挖掘也没有攻击。第 340 手发出 2 行，对方第 341 手全消抵消 2 行后发 8。第 342 手未消行，涨 8 行后无法出生。改用 `PRRRAH` 断连，随后第 342 到 345 手能够连续消行，把来袭的 10 行抵掉 5 行，最终打平。对手全消前已经看得到危险。此例用于设计出生检查，不能再算独立验证。

以上两个例子使用 `D/branches` 中各自的完整换招重演。另有同一场 626204-0 第 160 手，原局十手净送从 1 增到 10，但双方都多涨 5 行。第 75 手翻转续连的净送则从 8 变为 5。观看时可按 A、B 切换，按 D 比较不同消行的攻击去向。

### 自动决定是否放弃一次续连

```sh
target/release/tetrisbot --threads 1 --pps 2 lab spin-180 spin 15111065706837009177 target/cover-base.tmr
target/release/tetrisbot --threads 1 --pps 2 lab spin-180-cover spin 15111065706837009177 target/cover-check.tmr
python3 -B browser/watch.py --replay target/cover-base.tmr --compare target/cover-check.tmr --export target/cover-demo.html
```

这两局都从第 1 手自动选招。第 339 手原搜索在第 3 层后丢掉了 `PRRRAH`，复查保留了这条路线。两条六手路线都能打出 3 行。搜索字段 `net` 只扣掉已知挂包，此时己方挂包为零。按预测全消来袭计算，防守抵消 `cover_cancel` 从 1 增到 3，预期送出 `net - cover_cancel` 从 2 降到 0。这里用短期输出换取生存。双方后来会重选，实际送出和上涨以回放为准。

1. [触发](../crates/games/jstris/src/search/threat.rs)要求知道对手下一次落块的相位。三手内一条合法全消路线与常规预测都只发同一包，时刻和净量一致，至少 4 行，预计六手内到期。己方没有挂包，中央四列最高点加该包要超过 20。
2. [路线检查](../crates/games/jstris/src/search/tactics.rs)要求原选择是普通零攻单消，未预判当手挖掘，且不在两手内全消。首次预测上涨后的下一块初始出生会碰撞，或到搜索末尾仍有包且全量推高后中心超过 20。不会猜下一洞的位置。这里只检查该次上涨紧接着的初始出生，后续再换 Hold 或再落一块仍可能碰撞。
3. [复查](../crates/games/jstris/src/search/live.rs)要求原路线搜索完整，不在分片搜索中。重搜时压低首手零攻单消。只有另一条路线也及时搜完、首手不再是零攻单消、扣除已知挂包后的可用攻击不减、预计上涨不增、首次预测上涨后的下一块未发现出生碰撞、全消后的预计抵消严格更多才改选。额外节点和耗时计入本手。无时钟、超时或缺乏更好路线时保留原选。TBP 请求缺少己方完整垃圾表时，回退到 spin-180，并在诊断中标注 unknown_meter。

开发途中试过按出生碰撞减分以及奖励延迟抵消，两轮都没有及时救下第 339 手。前两版与上述同名，复现时区分 `D/cover`、`D/cover2` 和最终的 `D/cover3`。试验记录见[进度](jstris-progress.md)。
