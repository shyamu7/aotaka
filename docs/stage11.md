# 第十一阶段 · 可配置的离线对战

## 先跑一局

编辑 [config/default.toml](../config/default.toml) 控制默认打法。需要保留多套打法时，新建 [styles](../config/styles) 中的选手文件，继承默认值，再由 [matches](../config/matches) 中的对局文件选择双方。修改文件后刷新研究台目录，新的实验使用新配置，已经录制的对局仍显示录制时的值。

```toml
[tactics]
pc = "auto"
opening = "auto"
four_wide = "off"
combo = "auto"
tspin = "auto"
dig = "auto"
```

- 关闭主动全消用 `pc = "off"`。普通搜索仍能自然清空，实际攻击由裁判结算。
- 关闭开局库用 `opening = "off"`。允许独立的全消求解时，PCF 仍可能提出候选。
- 想试中间四宽，把 `four_wide` 改为 `"prefer"`，并保持 `combo` 开启。靠边和中盘另由 `[four_wide]` 控制。
- 想直接试 Cold Clear 的图谱，使用 `match.jstris-cc`。右席优先考虑 [cold-clear.toml](../config/styles/cold-clear.toml) 中的家族。两席都由本地引擎控制。与原版引擎作为对手的区别见下文。

从工作树根目录运行 `./dev web`，打开 [本地研究台](http://127.0.0.1:8765/)，选「新建实验」。选双席模板后，左右席位可分别修改。展开「搜索、定式与对手设置」查看已装入的定式库，并从下拉框追加定式。修改后点「校验并预览」，确认差异和来源，再点「运行实验」。本次覆盖只用于这局，不写回 TOML。项目使用 Rust 1.88+、Python 3.10+，网页构建需要 Node.js 24+。

只用原生引擎时，先构建，随后可直接检查或运行配置。每次请给回放一个新文件名。

```sh
cargo build --release --locked
bot=target/release/aotaka
"$bot" config --match-config config/matches/jstris-pc.toml
"$bot" play --match-config config/matches/jstris-cc.toml \
  --seed 42 --out target/book-42.tmr
"$bot" replay target/book-42.tmr

"$bot" play --match-config config/matches/s1-pc.toml \
  --set left.tactics.opening=prefer --set 'left.opening.allowed=["cc-mko"]' \
  --frames 1200 --seed 42 --out target/season-one-42.json
"$bot" s1-replay target/season-one-42.json
"$bot" s1-watch target/season-one-42.json target/season-one-42.html

"$bot" play --match-config config/matches/s2-response.toml \
  --set right.search.width=8 --seed 42 --out target/season-two-42.json
"$bot" s2-replay target/season-two-42.json
```

`play` 直接写指定文件和同名追加 `.config.json` 的记录。希望网页自动出现结果时，使用 `./dev run` 或网页启动。下表是随附的七个模板。

| 研究台游戏 | 配置标识 | 默认比较内容 |
|---|---|---|
| `jstris` | `match.jstris-pc` | 右席关闭主动全消 |
| `jstris` | `match.jstris-cc` | 右席偏好八个 Cold Clear 家族 |
| `jstris` | `match.jstris-book` | 右席偏好本地 `book_tsd` 和 `tki` |
| `jstris` | `match.jstris-four-wide` | 右席允许建立和续接中间四宽，包括中盘 |
| `tetrio-s1` | `match.s1-pc` | 本地 S1 裁判，右席关闭主动全消 |
| `tetrio` | `match.s2-pc` | 本地 S2 裁判，右席关闭主动全消 |
| `tetrio` | `match.s2-response` | 右席使用公开敌情、节奏应对和抽样洞位，三项同时变化 |

`tetrio` 是原有研究台的 S2 标识，对局文件中用 `tetrio-s2`。旧的 `battle`、`duel greedy`、`s2-duel` 和未指定配置的 TBP 等命令保持原行为，不自动发现默认文件。`attack` 构建保留原入口，新的 Jstris 配置模式使用标准构建。

## 配置怎样生效

[原生解析器](../src/config/mod.rs) 先选规则与基底，依次应用父文件、子文件、席位 `override` 和命令行 `--set`。最后按对局上限收紧资源。单席用 `--set tactics.pc=off`，双席必须带 `left.` 或 `right.`。同一个命令行字段重复、未知键、非法枚举、类型错误、越界、循环引用和不支持的规则组合都会报错。文件路径相对于声明它的文件，引用必须留在配置根目录中。单文件上限 256 KiB，继承链最多 16 层。配置文件不能指定外部程序。

| 字段 | 行为 |
|---|---|
| `schema_version`、`kind` | 版本 1，选手用 `bot`，对局用 `match` |
| `base`、`extends` | 根选手可指定 `base`，默认 `native`。Jstris 显式模式只用 native。TETR.IO 可从受支持的旧样式展开默认值。继承文件只指定一个父文件 |
| `game` | `rules` 为 `jstris`、`tetrio-s1` 或 `tetrio-s2`。`context` 为 `standard` 或 `offline`。`visibility` 为 `own`、`meter` 或 `both`，分别允许本方、加上来袭、再加双方公开信息 |
| `left.bot`、`right.bot` | 各自的选手文件。对局内可用 `[right.override.tactics]` 等覆盖对应席位 |
| `tactics.*` | `off` 取消专项，`auto` 参与正常搜索，`prefer` 可保留候选并在同分时优先，`force` 在同等安全条件下优先满足战术。每席最多一项 force，只能本地 offline 使用。没找到安全路线时保留普通动作 |
| `pc.*` | `allow_opening`、`allow_midgame`、`allow_continuation` 分别控制开局、中盘、已清空后的续接。实际落锁与来袭推进阶段。携带一枚进入下一袋的连续全消窗口最多 15 手，涨行会中断 |
| `opening.allowed` | 按顺序限制家族。省略时采用引擎默认顺序。显式空表需要同时关闭开局。用 `config` 的 `capabilities.openings` 查看该构建可用名称 |
| `four_wide.*` | `allow_center`、`allow_side`、`allow_midgame` 指定通道与阶段。启用时必须有可用通道并允许连击 |
| `search.*` | `width` 1–256、`depth` 1–6。默认 Jstris 为 12 × 3，两季为 6 × 2。`budget_us` 取 0–60,000,000，0 表示按规模搜索。正值是软时限，单次落点枚举、保底动作和交付仍会产生耗时 |
| `limits.*` | `workers` 为 Jstris 1、两季 1–8。`budget_us` 为对局硬性配置上限，两席的实际搜索参数分别写入快照 |
| `opponent.*` | `enabled` 需要 `both`。仅 S2 支持 `response = "timing"` 或 `"cadence"`，默认 `"off"` |
| `forecast.*` | 仅 S2，`holes` 选 `frame`、`sample` 或 `median`，`revealed_first` 控制同包已公开洞位的使用。关闭已知洞位优先只适用于 frame |
| `evaluation.weights` | Jstris 的本地权重 JSON。沿用原有字段和范围，快照保存生效值与摘要 |

`config` 输出两席实际值、配置层、字段来源、资源标识、警告、差异和摘要。`--expect-config` 可固定预览摘要。网页还核对引擎文件摘要。对局编号、种子、PPS、外部对手和时间上限需要与配置摘要一起记录。配置摘要本身不能唯一标识整局。

## 出招与资源复用

- Rust 负责 [选手策略](../crates/engine/src/policy.rs)、[PCF 和定式查询](../crates/engine/src/resources.rs)、规则、出招与重放。文件读取留在宿主层。保留现有 Cargo 工作区，新增模块集中在 `engine`、对应的 `games` 包和 `src/config`。
- [Jstris](../crates/games/jstris/src/search/configured.rs) 用本机可达按键生成根动作，保留普通选择，再加入专项路线。几何相同的不同旋消结果独立比较。计时用一层普通搜索作最低保底，深层超时只保留已完成层。实际落锁或 TBP `play` 才推进计划，重复 `suggest` 不推进。
- [TETR.IO](../crates/games/tetrio/src/planner/control.rs) 按实际输入帧验证首手。候选保留时保住普通头名，区分战术证据、PCF 首步提示和最终选中路线。多条续线即使首手相同，也不能混用分数、压力和收益。
- PCF 使用 [Cold Clear 固定的求解器](../third_party/README.md)。只在允许主动全消、盘面非空且高至多六行、无已知来袭、搜索没有墙钟时限时，尝试搜索深度内最多四块的硬降路线。只提供当前块、可见预览和 Hold。逐格还原中途消行后的坐标，并用现有的取块逻辑重建 Hold 和队列进度。
- Jstris 找到可用的 PCF 解后，直接用它保留后续路线。未取得可用解时才调用原有的限深全消求解器。TETR.IO 两季逐步核对同一条路线的实际输入、格子和上涨情况。搜索可以改选另一手。诊断中的 `pc_hint.locks` 是求解器建议的长度，`selected` 只表示采用了首手。两季还记录 `matched`，表示搜索中曾匹配的最长连续步数。只有裁判结算能确认全消。
- Cold Clear 图谱和可选 KasugAI 图谱给出目标格。实际选择会受来袭、PC 权限、Hold、余袋、名单和安全性约束。四宽使用井壁、井底残格与实际清行，Jstris 有建井和延续状态，TETR.IO 使用建井评分与清行证据。没有将摆出形状记作已兑现连击，也未承诺任意供给都能打完。
- [TypeScript 研究台](../web/src/match.ts) 负责选择、预览、差异和复盘。[Python 宿主](../tools/lab/matches.py) 负责受限参数、启动、复验、归档和样本导出。三处共用 Rust 解析结果。

### 两季的边界

[S1](../crates/games/tetrio/src/s1.rs) 是本地参考模型，采用 60 Hz、固定 0.02 G、30 帧锁延迟和 SRS+ 输入路径。旋消仅计 T，独立处理 B2B、连击和全消加 10。非消行接受现有待收，当前采用同洞上涨。双方同时落锁时先各自结算再互发，不使用 S2 的 Surge、开局强化抵消和同帧对冲。没有宣称与线上服务器完全一致。

S2 沿用本地结算。外部八个样例里有两处重要差异。一个全消样例用 10 行，本地 S2 用 5 行。另一个 T 旋单消的静态姿态可判定，本机默认出生路径无法到达。参见[逐项核对](../crates/games/tetrio/tests/fixtures/sold/README.md)。

### 协议与外部对手

```sh
target/release/aotaka config --bot-config config/default.toml --host tbp
target/release/aotaka tbp --bot-config config/default.toml
python3 -B browser/build.py --bot-config config/styles/no-pc.toml \
  --set search.depth=2 --set search.budget_us=0
node browser/test-configured-worker.cjs

python3 -B browser/build.py --bot-config config/styles/cold-clear.toml
node browser/test-configured-worker.cjs --book
```

TBP 从标准输入读取逐行 JSON。配置版 Worker 和快照写入 `target/browser-configured/`，下次构建会更新该目录。Worker 固定编译时配置，不接受旧宿主临时改选策略，墙钟预算必须为 0。更换 TOML 或定式库后需要重新构建。上面的 Worker 测试使用随附的原始配置和 Node.js 24。

TBP 接入时，`rules` 需声明七袋，`start` 中的 `randomizer.bag_state` 给出可见队列之后的余袋。比如本次用 `SLTZJO` 和余袋 `["I"]`，原生引擎与 Worker 都选了 `cc-mko`。省略余袋时，两端都跳过了依赖这项条件的定式。重同步后的空场也可能是一次全消的结果，没有可靠手数时不按新开局处理。

外部对手仅由命令行明确指定可信本地 TBP 可执行文件绝对路径。`RIVAL` 指向该程序。程序按当前工作目录启动，若上游从工作目录读写配置，请在独立目录运行，并给 Aotaka 和配置文件使用绝对路径。

```sh
target/release/aotaka duel --bot-config config/default.toml \
  --rival "$RIVAL" --rival-window-ms 100 --seed 64 --pps 0.1 \
  --out target/external-64.tmr
target/release/aotaka replay target/external-64.tmr
```

本地 Jstris 对手模式只给双方自己的公开棋盘、Hold、可见队列与可推断袋状态。`--rival-window-ms` 取 1–5000，指定同步后最早何时向对手索招。缺省为重建后 30 毫秒、续手 3 毫秒。它和模拟 PPS 相互独立，不能作为对手的 CPU 时间上限。记录附程序摘要、握手名、重同步次数和等待设置，不会依据回放自动启动程序。

### 复验、重新搜索和样本

在研究台的「动作序列」中，可以按「采用定式」「PCF 首手」「全消」筛选。仅在有对应记录时出现。选择「采用定式」会定位到第一条匹配记录或当前位置之后的下一条。决策分析会标出具体家族，例如 `cc-mko`。展开可查看曾提出的建议及入选理由。

```sh
./dev run jstris match.jstris-cc 42
./dev run tetrio-s1 match.s1-pc 42
./dev run tetrio match.s2-pc 42
./dev list
./dev samples "$RUN_ID" --out target/training-rows.jsonl
```

`RUN_ID` 取自运行结果，可一次传多个编号。只导出经过裁判重建且有完整快照的双席对局。任一席配置为 force 则整局排除。`observation` 不含种子与隐藏队列，动作、偏好、结算和终局分别存放。`preference.opening` 表示最终采用的定式，`pc_first_move` 表示首步采用求解器建议，实际是否全消读 `settlement.pc`。诊断是来源注释，不能通过物理重放证明当初为什么这样选择。参见[样本约定](../tools/lab/README.md)。

两季分别使用 `s1-replay` / `s2-replay`、`s1-watch` / `s2-watch`。回放只执行记录的动作。`s1-probe` / `s2-probe` 会在指定位置重新搜索，`s1-fork` / `s2-fork` 生成换招分支。资源摘要不一致时仍能看原局，需重新搜索时须装入原库。已保存的回放及其配置记录不会被同名覆盖。

## 验证范围

- `./dev check` 通过构建、格式、Clippy、Rust 工作区 466 项、Python 161 项、前端 15 项和 Worker 检查。另测 `attack` 构建 400 项和可选 TD 图谱构建 233 项。不同构建复用了部分测试，不累加。常规检查跳过 16 项，另行选跑其中 11 项对战相关回归。未运行依赖外部数据的 `donation_drills` 和四项 TGM 扩展测试。
- 七个模板以种子 42 分别运行并复验。对比快照、生效席位、回放 SHA-256 和规则。检查错误赛季、损坏动作、预览失效、资源不匹配和已存在文件。浏览器实测配置、启动、逐步查看、定位和两季离线回放。
- 在 `jstris-cc` 中，P2 第一手用了 `cc-mko`。三个 PC 模板和这个模板共导出 1,600 条落锁样本，两席各 800 条，逐手核对定式、PCF 首手和实际全消字段。种子 42 的七局都未选用 PCF 首手。另用一至四手的低盘输入检查 PCF。前两例采用建议，后两例主搜索改选。关闭主动 PC 后四例均不再调用专项路线，一手自然全消仍按 Jstris 预测 10 行。
- 在独立的可选构建中，三套规则都用种子 42、离线 `force` 和名单 `["ka-bakery-td"]`，左席前六手均采用该家族。用标准版重放三局得到相同结果。缺少相同图谱时，S1 重新搜索会中止并提示资源不匹配。
- 通过本地 Jstris 裁判分别连接 Cold Clear、Cold Clear 2、clys、KasugAI、Nana。短局使用种子 64、0.1 模拟 PPS、100 毫秒对手等待。每边 18 次落锁到达模拟时限，复验均通过。KasugAI 在较短的默认等待下曾返回空候选，按弃权记录。Nana 使用适配本机的外部副本，含 ARM64 编译适配、关闭绑核和预览为空时的读取保护。
- 这些检查覆盖功能、资源接入与回放一致性。未做等算力胜率统计、公开匹配、在线规则认证或模型训练。
