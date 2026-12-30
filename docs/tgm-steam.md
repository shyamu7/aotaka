# Steam 版 TGM3 与 TGM4 的离线 Bot

目标是让 Bot 根据可见局面给出逐帧可检查的操作，比较同一批发块下不同策略的结果。程序接受手工记录，也能从种子生成本地实验。所有帧数、段位和胜率均为模型结果，尚未与 Windows Steam 实机逐帧校准。

## 先跑一局

从仓库根目录运行，使用 Rust 1.88+。批量评测需要 Python 3.10+，仅用标准库。录制文件必须是新路径。

```sh
cargo build --release --locked
bot=target/release/aotaka
"$bot" tgm --help
"$bot" tgm run shirase --style ars --adaptive --seed 42 --trace target/ti-42.jsonl
"$bot" tgm verify target/ti-42.jsonl
"$bot" tgm verify - < target/ti-42.jsonl
"$bot" tgm run ti-master --style srs --adaptive --state examples/tgm-ti-exam.json --seed 42
"$bot" tgm run ae-master --style ars --adaptive --seed 42
"$bot" tgm rounds --rewind-level 1798 --finish-ice 18
"$bot" tgm run ae-master --practice --level 1300 --medals 0,50,0,28 --style srs --adaptive
"$bot" tgm versus --style srs --seed 42 --width 8 --depth 3 --trace target/vs-42.jsonl
"$bot" tgm verify target/vs-42.jsonl
```

单人命令输出一行 JSON。`start` 的 `Fresh` 表示从空场 0 级开始，`Practice` 表示本篇练习，`Scenario` 表示给定进度或盘面。`--limit` 只限制本轮新增落块数，默认 3000。若输出仍为 `Playing`、`Big`、`Fading`、`Invisible` 或 `Encore`，实验在途中停止。`grade` 是按现状计算的等级，确认达成目标还要看以下字段。

| 参数与入口 | 操作类型 | 主要判断 |
|---|---|---|
| `shirase` · EXTRA 的 Ti SHIRASE | `ars` = CLASSIC，`srs` = WORLD | `sections` 记录 500 和 1000 两个限时点。`Torikan` 为超时，`S13` 与 `roll_survived` 分开看 |
| `ti-master` · EXTRA 的 Ti MASTER | CLASSIC / WORLD | `position.ti` 的内部等级、COOL 数、片尾分和考试条件。`roll_kind=Invisible` 且生还也未必有 GM |
| `ae-master` · 本篇 MASTER | `ars` = TGM，`srs` = STANDARD | `sections` 中的 2600 是第一次到达。`position.phase=Rounds` 表示在返场期限内再次到达 |
| `versus` · 本篇 SHIRANUI | TGM / STANDARD，可用 `--opponent-style` 指定另一侧 | 两场 BO3 互换供给，`winner` 的 0、1、null 分别为左方胜、右方胜、平局。默认左方 `target`，右方 `safe` |

Ti 默认 CLASSIC，本篇默认 STANDARD。`--legacy`、`--diagonals`、`--no-hold` 仅用于本篇。`--previews` 不含当前块，Ti 取 0–3，本篇取 0–6，默认各取上限。单人 `--state` 是局面的 JSON 补丁。程序按默认局面、文件、标准输入中的 `position`、显式命令行选项的次序应用值。`--level` 只指定来块等级，早期的用时、勋章或 COOL 不会自动补齐。

### 只问一手

下面的 SHIRASE 局面在 99 级，仅有当前 O 和下一块 I。Bot 在入场时交换空 Hold，第一帧顺时针旋转 I 并向下锁定，填满四行。第二条命令用同一局面复验动作，还会显示每帧坐标。

```sh
printf '%s\n' '{"position":{"level":99,"board":[15,15,15,15,15,0,15,15,15,15]},"visible":[{"piece":"O"},{"piece":"I"}]}' \
  | target/release/aotaka tgm suggest shirase --style ars
printf '%s\n' '{"position":{"level":99,"board":[15,15,15,15,15,0,15,15,15,15]},"visible":[{"piece":"O"},{"piece":"I"}],"action":{"hold":true,"path":{"entry":{"x":0,"irs":0},"inputs":[{"x":0,"turn":1,"drop":"Down"}]}}}' \
  | target/release/aotaka tgm judge shirase --style ars --frames
```

`suggest` 输出 `action`、预期 `event` 和搜索统计。`judge` 接受原输入加 `action`，输出新的 `position` 和实际 `event`，此例消四行、清空盘面，下个来块等级为 106。两个命令也接受 `ti-master`、`ae-master` 和 `shiranui`。`suggest` 返回 null 表示阶段结束、入场之前就到期或候选生成器找不到合法锁定。非法数据会以非零状态退出并在 stderr 说明原因。

- `board` 是从左到右十个整数，每列的最低位对应底格。`visible` 从当前块开始，`piece` 取 I、O、T、S、Z、J、L。`turn` 是相对该操作类型出生朝向顺时针旋转的次数，默认为 0。Cyclone 只允许当前块、NEXT 1 和 Hold 带已知非零朝向。
- `frames` 是上一锁的主时钟，`entry` 是到下一次出生的等待帧数，`charge` 记录方向与蓄力帧数。`action.hold` 默认含义为先在入场时交换（IHS），再按 `path.entry.irs` 预旋（IRS）。空 Hold 消耗两枚可见块。没有下一块时不会猜测。`entry.x` 为整个等待期按住的方向。
- `path.inputs` 每项一帧，`x` 是 −1、0、1，`turn` 是有符号的顺时针四分之一圈数。Ti 允许 ±1，本篇还允许 ±2。`drop` 取 `None`、`Up`、`Down`。ARS 向上瞬降、向下触地锁定，SRS 向上硬降、向下软降。本篇 TGM 操作另有 `ExtraUp` 硬降和 `ExtraDown` 软降。CLASSIC 的 `Up` 瞬降后还需一帧或多帧才能锁定。
- 观察到 Cyclone 出生预旋后才换块时，`judge` 可设置 `hold=true` 和 `pre_hold_irs`，替换块的 `path.entry` 须为零。本地约定交换另占一帧，保留原块实际朝向，不给第二次入场等待。规划器主要搜索 IHS 路径。斜向输入开启时，横向加上下键只执行垂直动作并保留横向蓄力。
- `event.lock.cells` 是锁定前四个单元的坐标，以左下角为原点。大块时每个坐标表示 2×2 单元的左下角。`lock.active` 包含最后一帧，`event.expired=true` 表示提议的动作晚于阶段截止，无实际落块、消行或队列消费。

### 核对预搜结果

先用 `suggest` 在入场等待期的原局面上选出 `action`。保存这两项，再补上实际观察到的 `observed_spawn`，运行以下命令。示例中原块 O 已换成 I，观测的是预旋和出生重力之后、第一帧活动输入之前的姿态。

```sh
target/release/aotaka tgm confirm shirase < examples/tgm-spawn.json
```

默认的 `confirm` 使用逐格判定重放同一条路径。它比较连续帧号、块型、明确标注的朝向和无序四格坐标。`Match` 才会带回 `inputs`，不再次执行等待、预旋和换块。先旋转后 Hold 时比较替换块的第一帧。过时为 `Expired`，姿态有差异为 `Mismatch`，没有观测或漏记朝向为 `Unknown`。这三种情况都返回 `inputs=null`。`expected` 提供用于核对的姿态。匹配只证明这一帧符合预期，未验证蓄力等看不见的状态。有完整按键历史时，使用 [`--controls` 和 `recover`](#逐帧按键与操作校准) 重建活动块并只取下一帧。

## 两种校验各管什么

**手工标注校准。** [标注样例](../examples/tgm-calibration.jsonl)是合成的独立局面。用于对照实机时，请另存文件，固定游戏 Build、入口、操作类型、开关、可见 NEXT 数、起始等级和计时基准。优先记录 MASTER 的 0–300、SHIRASE 的 0–500，在相同盘面依次测出生预输入、翻越台阶、反向横移、消行后等待和空 Hold。分别标注游戏内帧数与录制时间，避免把慢速运行或漏帧当作规则偏差。

```sh
python3 -B scripts/tgm_calibrate.py examples/tgm-calibration.jsonl
python3 -B scripts/tgm_calibrate.py examples/tgm-ae-master-opening.jsonl
python3 -B scripts/tgm_calibrate.py examples/tgm-shirase-opening.jsonl
```

两个开局文件分别覆盖本篇 MASTER 的 TGM 操作和 EXTRA SHIRASE 的 CLASSIC 操作。每个文件包含 9 条可判样本和 1 条未知输入。它们是按模型手算的独立局面，包括无等待出生、蓄力、走下台阶后回推、反向横移、同帧移动和旋转、两种 Hold、停级和过关。第一行 `capture` 是可选的整批设置，`source=synthetic` 标明合成数据，Build 仅标记目标版本。制作实机记录时另存一个空文件，只保留头部并按实际情况填写 `source=manual`、`build`、模式、操作类型、起始等级、V-Sync（未知可用 null）和预览上限。本篇还要填写三个输入开关。工具按头部补齐行内缺失的操作类型和开关，拒绝冲突设置、超出上限的预览和混用模式。报告原样返回头部，不能独立鉴定样本来源。

每条样本一行 JSON，必填 `mode`、`position`、`visible`、`action` 和 `expected`，可加 `id`。其中 `mode` 用命令行小写名。输入未记录时写 `"action":null`，只检查基本格式并计入 `unknown`，不推测操作。`expected` 至少填一个实测字段。

| 可填字段 | 表示的观测 |
|---|---|
| `cells`、`lock_frame` | 消行前的四个坐标，顺序不限。锁定时刻使用连续时钟，Ti 片尾为主时钟加片尾时钟，本篇返场的主时钟已包含返场用时 |
| `board`、`level`、`phase`、`hold`、`entry` | 结算后的盘面、等级、阶段、暂存和下一次入场延迟。Hold 可为 null 或块型对象，未记录朝向时省略 `turn` |
| `lines`、`consumed`、`raised`、`pikii`、`thawed`、`partial`、`shaved`、`attack` | 本手消行数、用掉的队列长度、是否复制底行、计奖的冻结行数、解冻行数、含冰消行数、是否削底、原始攻击 |
| `frames` | 按帧号递增的观测列表。每项带 `frame` 及 `cells`、`block` 中至少一项，可以跳帧。例如 `[{"frame":47,"cells":[[5,0],[5,1],[6,0],[6,1]]}]` |

`judge --frames` 从入场等待结束、完成出生重力后的姿态开始，之后每个输入一帧，最后一帧仍是消行前的姿态。先预旋后 Hold 会先记录原块，再记录替换块。阶段截止后不再给出坐标。校准脚本只比较有标注的帧，`poses` 单列姿态样本数与差异数。同一条记录内多帧错误只计一次记录差异，`fields.frames` 给出最早的错误帧。

输出包含首个有差异的行号、标识、期望值和实际值。时间误差为模拟帧减标注帧，正数表示模拟晚。退出码 0 表示所有可判样本一致，1 表示有差异，2 表示格式或引擎判定错误，3 表示全部未知。一次只校验一条的输入可以通过 `-` 从 stdin 传入。缺少准确时间时省略该字段。到期未落锁时，落点和锁定帧为 null，不计入时间均值。

**无动作决策。** 规划器确认无合法落点时，单人报告包含 `no_action_us`，计入 decisions 和延迟分位数，不计入 locks 或 depths。新记录用 `search.measured_no_action` 区分真实的零微秒和旧版占位。新版仍可核验旧回放，含该标记的新回放请用新版核验。

**种子回放。** [单人记录器](../crates/games/tgm/src/trace.rs)的 `tgm-trace-v1` 是本项目的 JSONL 格式。头部保存初始局面、种子、配置和上限。每步保存可见队列、逐帧操作、事件、搜索统计、回退来源及结算盘面，末尾记录汇总和校验和。`verify` 从种子重建供给，逐格重放已录动作并比对第一处差异。它不重新选招，不复测耗时。校验和只检查意外改动。旧有 `.tmr` 与 Steam 客户端回放都使用各自的格式。

[对战记录器](../crates/games/tgm/src/shiranui/replay.rs)使用 `tgm-versus-v1`。一份文件保存交换供给前后的两场 BO3。每次决策保存座位、可见队列、动作与锁定时刻，同帧结算后比对双方盘面、等级、来袭和收发量。结束时尚未锁定的计划也会验证，不计入已落块数。两种格式都可用 `tgm verify -` 从管道读取，按完整首行的版本分流。每条记录含换行最多 4 MiB，缺尾、截断和附加内容都会报错。

### 搜索预算和失败处理

[候选生成](../crates/games/tgm/src/motion/routes.rs)在每个深度使用同一个逐帧移动模型。先判断出生与预旋，再落到当前重力允许的位置。活动帧按旋转、横移、下降、锁定的顺序执行。横向自动重复（DAS）区分新按键和蓄力连移。常规搜索每块最多扩展 512 个状态、14 帧，保留姿态、方向、蓄力、接地和刷新余量。启用 `--controls` 时，低重力 Ti CLASSIC 另留 128 个状态完成连移、快速下落和松键。低重力 SHIRANUI 的 SRS T 另尝试软降到接地后旋转。长等待、复杂中途 Hold 和所有可行路径的穷举都不在搜索保证内。

[逐格复验](../crates/games/tgm/src/motion.rs)不使用候选生成的碰撞掩码。它和候选生成共享帧规则。两者一致说明加速实现与逐格判定一致，不能单独证明帧规则符合实机。Ti 不可见片尾使用已知初始盘面和已确认的锁定逐步累积。实测时如果有未确认操作，应停止沿用这个盘面，重新给出可信的局面。当前没有从不确定观测恢复多个可能盘面的功能。

[束搜索](../crates/games/tgm/src/search.rs)只接收局面和可见块，不接收供给器、回放未来、对手决策或垃圾洞位。空 Hold 预留一个可见块，保持各条路径比较相同落块数。默认束宽 8、深度 3。`--adaptive` 默认上限 12 × 5，低风险时最多 8 × 3，大块片尾、中央堆高加来袭达到 13 格、后期有结冰或距离冻结不足 56 帧时允许加深。显式指定宽度和深度始终是上限，实际深度也受预览限制。

`--nodes` 以展开的候选落点数为单位，`--budget-us` 以微秒为单位，两者默认 0 表示不设限。先找完整一手作为保底，再按层扩展。到达预算时放弃本层未完成的候选，保留最后完成的整层。首层、单次候选枚举、排序和最终复验可能让墙钟超过预算。`truncated` 记录因预算放弃的搜索，`depths[0]` 到 `depths[6]` 统计实际完成一到七层的次数。`--samples` 仅用于 `run`，附带每次决策的微秒样本。

## 规则依据、假设和复核重点

测试目标为 [Steam App 3328480](https://store.steampowered.com/app/3328480/)。调研时锁定 [2.6.0.0 Preview Update](https://steamcommunity.com/app/3328480/discussions/0/591824723217789304/) 与 [Build 27666943](https://steamdb.info/patchnotes/27666943/)。开发者提示 EXTRA 仍可能减速。Ti 指 [EXTRA 中移植的 TGM3](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#Extra_Mode)，本篇 NORMAL 3.1 另有规则。程序不连接客户端，不读取进程内存，也不发送按键。外部自动操作需另行核实许可，参阅 [Steam 订户协议第 4 节](https://store.steampowered.com/subscriber_agreement/#4) 和 [ARIKA 许可](https://store.steampowered.com/eula/3328480_eula_0)。

### 共用判定

[官方手册](https://arika.co.jp/product/tgm4_hp/TGM4_Manual_st_en.pdf#page=5)可确认本篇的设置与模式。以下细节来自社区表和参考实现，模型统一使用每秒 60 帧。核准目标版本之前，所有单帧边界都按实验约定理解。

| 环节 | 当前规则和待核对项 |
|---|---|
| [旋转](../crates/games/tgm/src/motion/rotation.rs) | Ti CLASSIC 使用中心列限制、I 墙踢和 I/T 地踢。WORLD 为 I 单独选择踢墙表。本篇 STANDARD 用标准 SRS，本篇 TGM 在 ARS 基础上放宽地踢。活动期 180° 按两个 90° 依次判定，出生预旋直接测目标姿态。参考 [ARS](https://tetris.wiki/Arika_Rotation_System)、[Arika SRS](https://tetris.wiki/SRS#Arika_SRS)、[Cambridge 的 Ti 表](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/rulesets/arika_ti.lua#L37-L81) |
| [计时](../crates/games/tgm/src/timing.rs) | CLASSIC 下降后重置，WORLD 模型横移 10 次或旋转 8 次达到上限。本篇 MASTER 按 0 / 900 / 1200 级使用 16 与 4、8 与 2、仅下降重置。Legacy 加两帧 DAS 并允许连移刷新。具体计数起点与出生首帧重力需要录像复核。[Ti WORLD 参考实现](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/rulesets/standard_ti.lua#L218-L253) · [本篇设置](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#Universal_Changes) |
| 顶部 | Ti 保留 21 行，先裁剪上方格子再消行，大块可能只留下半行。本篇保留 22 行，模型先结算消除和削底，仍溢出时判负。出生受阻、顶部偏移和越界锁定的裁决尤其需要实测。[Ti 缓冲区](https://tetris.wiki/TGM3#Buffer_zone) · [Ti 特例](https://tetris.wiki/List_of_TGM_series_bugs#Terror-Instinct) · [本篇出生](https://tetris.wiki/Tgm4#Buffer_zone) |
| [供给](../crates/games/tgm/src/supply.rs) | 本地独立随机流负责块型和 Cyclone 朝向。本篇 STANDARD 和双方 SHIRANUI 用七袋，首块排除 S/Z/O。Ti 用 35 格池、四块历史、最多六抽。首块只改历史，重抽失败也替换池位。稀有反例条件有分歧，未模拟。本篇 TGM 的 IRM 暂用只替换接受池位的近似。未声称复现游戏种子。[随机规则](https://tetris.wiki/TGM_randomizer) · [原作研究](https://tetrisconcept.net/threads/randomizer-theory.512/page-7#post-50049) · [Cambridge 对照](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/randomizers/history_6rolls_35bag.lua) |

### EXTRA 的两个目标

[SHIRASE](https://tetris.wiki/TGM3#Shirase) 从 20G 开始。CLASSIC 的 500 / 1000 限时按 148 / 296 秒，WORLD 按 183 / 366 秒。模型允许在截止帧锁定。500–999 级的上涨计数随落块增加，按消行数减少，到阈值复制底行。每完成一段计一级，扣除 REGRET，未得段位显示 `-`。1300 级切换为 2×2 单元的大块。目标策略在本段允许等待至自然锁定，尽量减少片尾需要应对的块数，竞速用时在 1300 停表。[HBM 的原作实战笔记](https://gist.github.com/hebo-MAI/04cef2784552fb7ce084afcc58370def)也将到达成绩和片尾生还分列。

[Ti MASTER 评级](../crates/games/tgm/src/ti.rs)分别记录等级、速度、内部等级、COOL / REGRET 和片尾得分。目标策略控制前几段的节奏，以免上次到达 x70 过快挤压下一段的时间。锁定消行直接跨越 x70 时取锁定帧，下一块自然升级跨越时加上入场等待。内部积分倍率取本次消行增加后的等级，排除下一块自然增加的一级。原作资料与参考实现的时点有分歧，重点核对 68 / 69 和 249 / 499 / 749。500 级超过 7 分钟时普通局停止，升段尝试例外。主时钟达 15 分钟后，下一次决策采用 SHIRASE 600 速度。[Ti 评级和计时](https://tetris.wiki/TGM3#Master) · [积分倍率](https://tetris.wiki/Grade_Recognition_System) · [NullpoMino 对照](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/game/subsystem/mode/GradeMania3Mode.java#L1186-L1264)

模型把两种 Ti 片尾时长设为 [3238 帧](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/game/subsystem/mode/GradeMania3Mode.java#L148)，单独记在 `position.roll`。MASTER 在 999 级、内部等级至少 27、9 个 COOL 且 `enrolled=true` 时进入不可见片尾，否则进入渐隐片尾。默认模拟有账户、未获 MM、未安排考试。`roll_points` 单位是百分之一级。完整 GM 表现要求内部等级 31、9 个 COOL、不可见片尾生还且片尾分至少 600。首次实际判为 GM 还需要已具备 MM 资格并正在考 GM。[示例局面](../examples/tgm-ti-exam.json)显式设置这些条件。`TiGrade::exam_target` 只由最近七局计算候选，不模拟抽中考试或读写任何真实账户。[原作考试说明](https://tetris.wiki/TGM3#Grade_Recognition_System)

### 本篇 MASTER 的时间和冻结

[官方手册第 8 页](https://arika.co.jp/product/tgm4_hp/TGM4_Manual_st_en.pdf#page=8)确认高速开局、300 级后的冻结区域和勋章。更细的时点、计数和轮转方式按[日文分段记录](https://wikiwiki.jp/tgm-series/TGM4/MASTER)和[英文社区表](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#Master)建立实验模型，见 [ae.rs](../crates/games/tgm/src/ae.rs)。

| 等级 | 判定和验证目标 |
|---|---|
| 300–399、500–599、700–999 | 底部十行填满就计分、发 Pikii 勋章，`ae.paid` 标记已计分行，保留占位且只计一次。跨百级压缩这些行，700 后的下一段仍会重新冻结 |
| 1000 起 | Cyclone 下只使用当前块、NEXT 1 和 Hold 的已知转向。预览里更远的块在模拟时暂取正常出生方向，下次观测再更新。[社区的朝向记录](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#Cyclone_(1000+))尚不足以确定随机分布 |
| 1300 起 | 之前锁定的格子不计时。新格子按每手的冻结截止帧分组，`ae.pending` 中 `cells` 以 `10*y+x` 编码，255 表示已消失。消除后重新映射剩余格子。到期时先冻结再判消。混有冻结格的满行只清除未冻格，整行不下落。正常满行压缩，四消或完整 T 三消后另削去新的最底行 |
| 2600 | 普通局在 435 秒内到达，尝试 END GAME。保留勋章，取回退 3900 帧时或之前最近的锁定局面和 Hold，清空冻结状态，换独立块序。返场在 3900 帧内再次到达算 `Rounds`。途中各 x99 可以自然升级，2599 仍需消行。起始局面缺少回退历史则停在 `Rewind`。练习只记录到达，不给段位，不进入返场 |

[开发者问答](https://steamcommunity.com/app/3328480/discussions/0/603038271247912624/#c807952395547989956)和[社区的终局记录](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#End_game)用于区分两次到达。`grade` 保留 MASTER、GM 或 GM Rounds 等结果。成功返场后，程序用首次冻结格数 `ae.finish_ice` 和回退等级 `ae.rewind_level` 另给出 [Rounds 称号估算](#rounds-称号估算)。回退时刻落在两次锁定之间的裁决、同帧边界、勋章生效次序和加成公式仍需同版本实测。

设全消、四消、STANDARD 完整 T 双消或三消、Pikii 的累计数分别为 A、Q、T、P。模型按本次落块前的数量计算，所有除法向下取整。每次消行额外增加 `A/6 + Q/10 + T/16 + P/28` 级，冻结延迟为 `2 + (5*A)/2 + Q + T + 3*P` 帧。例子 `--medals 0,50,0,28` 对应 136 帧，P 增至 50 后为 202 帧，两者每次消行的额外等级都是 6。

目标策略在 1280 级前重视勋章，随后压低盘面、尽早消掉最老的一批格子。已经有至少 38 格冰时，改为给 I 留单列、给 O 留双列、给 J/L/T 留三列，参考 [Greentea 的实战记录](https://note.com/suitougreentea/n/n1553470bca3d)和 [Mikii 策略对比](https://github.com/eandis/mikiiguide/blob/23444269d4275dd217a087de2a43a30649c2a5f4/strategies.html#L37-L148)。这几个切换点是本地启发式参数。每次收到新局面时才选定目标，整个搜索树沿用同一套评分。

首达 2600 过快可能令返场更难。底行有大量冰格时能反复利用同一缺口得分，回退时这些格子会解冻。普通局 1770 级后，如果冻结窗口至少 180 帧且按每剩余一级 8 帧估算仍有 300 帧余量，平堆策略允许无冰时等待 2 帧，底行有至少 7 个冰格且堆高不超过 6 时等待 5 帧。若路径复验失败、旋消或落点改变，或额外等待会跨越冻结时刻，就缩短或放弃等待。临近截止、练习和返场不加这个等待。

### 本篇 SHIRANUI

[官方手册第 9 页](https://arika.co.jp/product/tgm4_hp/TGM4_Manual_st_en.pdf#page=9)和[开发者对 CPU 档位的说明](https://steamcommunity.com/app/3328480/discussions/0/806848596440871803/)确认分级对手。[本地实验](../crates/games/tgm/src/shiranui.rs)使用本项目的两种策略对打，未模拟官方各档 CPU，也没有特殊展示规则。常规数值参考 [SHIRANUI 社区表](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#Shiranui)。

- 一轮最多 7200 帧，先判断顶出，再看谁先到 999，超时比等级。同级按平局处理。两胜提前结束，否则打满三轮，按胜局数判结果。每轮每人独立供给，第二场 BO3 互换块序及对应垃圾流。若其中一场 2–0，只有前两轮能逐轮配对。总胜率以 BO3 为单位。
- 普通消一至三行分别送 0、1、2。STANDARD 四消送 4，TGM 四消送 5。完整 T 旋消每行计 2，TGM 三消不计该加成。连续特殊消除（B2B）中，四消或 STANDARD 旋消另加 1。全消固定 10，覆盖其余奖励。连击从 0 起，依次加 `0,0,1,1,2,2,3,3,4,4,4,5`，最高 5。Mini 的连续判定仍需复核。
- 重力暂设为 4/256 G，入场 7 帧、DAS 9 帧，消行额外 30 帧。900 级前锁定 30 帧，随后 17 帧。每次锁定按 1 加消行数升级，不停在 x99。默认双方都用七袋。发块、重力和升级细节属于待校准假设。
- 模型按到达顺序抵消，未到上涨帧的包也可抵消。同帧先结算双方旧包，再交换新攻击。非消行时才升到期的行，每包单独抽洞。`--delay-frames` 是附加延时，默认 0。`raw = sent + cancelled`，对手 `sent` 等于我方 `cancelled + raised + pending`。策略只知道自己的来袭总量，在高堆时优先抵消和消行。单手 `judge shiranui` 只更新可见量，实际包和洞位由 `versus` 结算。

低重力下，本篇 TGM 操作会同时考虑 [EXTRA 硬降](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#Universal_Changes) 和瞬降后滑动。对战的风险判断参考 [Cold Clear 的备选落点](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L150-L172)和[危险度评分](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L247-L254)。本地 TGM 操作在最高列加来袭达到 10 时提前转入防守，降低净送出的权重并增加对高堆的惩罚，直到下一次决策才重选目标。两种操作类型在中间四列加来袭达到 13 时都会优先抵消。

## 对照过的实现

公开项目各自的发块、重力、锁定或控制条件不同。下面的版本固定到源码提交，只比较方法，没有把它们的比赛成绩换算为 Steam 胜率。

| 参考实现 | 借鉴和本地验证 | 尚缺的证据 |
|---|---|---|
| [Cold Clear 1 的落点搜索](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/libtetris/src/moves.rs#L57-L105) | [默认 ZeroG](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/lib.rs#L72-L84)，可选 TwentyG。这里在出生和每帧移动后结算重力，用高墙、低谷和大块用例比较路径 | 仍需在相同出生高度、旋转和计时条件下对照 |
| [ir5 的 20G AI](https://github.com/ir5/tetris20g-ai/blob/30a1f204a703192ba0014380c3ad647a607b3b2d/tetris20g_ai/src/enumeration.rs#L5-L113) | 广搜跟踪姿态和锁定余量，[两手决策](https://github.com/ir5/tetris20g-ai/blob/30a1f204a703192ba0014380c3ad647a607b3b2d/tetris20g_ai/src/agent.rs#L33-L54)。本项目在每层都搜索有计时的路线，可用 `--depth 2` 控制深度 | [作者实验](https://ir5.hatenablog.com/entry/20171105/1509865348)的可见信息、随机规则不同，不能据此断定本项目的存活水平 |
| [PoochyBot](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/net/tetrisconcept/poochy/nullpomino/ai/PoochyBot.java#L142-L202) | 可在入场延迟期间预搜，路径受阻[重新选招](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/net/tetrisconcept/poochy/nullpomino/ai/PoochyBot.java#L261-L303)。[Slick 默认设置](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/gui/slick/StateInGame.java#L195-L204)未开启预搜。这里显式给出入场按键并复验 | 当前是锁定到锁定的独立决策。出生后检测偏差、恢复盘面和重算剩余路径需要连续观测 |
| [DeathBot](https://github.com/DemoninCG/deathBot/blob/826dd04c362ac2622c867a3bdacef5671786a8d0/deathbot_sim/src/pathfind.rs#L43-L103) | 区分悬挑与预旋起点，[作者实验记录](https://github.com/DemoninCG/deathBot/blob/826dd04c362ac2622c867a3bdacef5671786a8d0/deathbot_sim/TRAINING_ARCHIVE.md#L40-L51)讨论深度混用的偏差。这里给最后完整层保留答案，预算测试对比一层保底路径 | 帧判定各有边界，需同一批实机逐帧标注才能比较覆盖率 |

[2.5 的开发者说明](https://steamcommunity.com/app/3328480/discussions/0/591824446489136134/#c591824446489158922)和 [2.6 的更新说明](https://steamcommunity.com/app/3328480/discussions/0/591824723217789304/)提示输入和运行速度随版本、设置变化。公开的 [TGM4 Replay Manager](https://github.com/asayake-b5/tgm4-replay-manager/blob/d933e976b6993a6707dd01194c189d956d0c1f02/src/replay.rs#L138-L225)解析整局元数据，[tgm4-sequencer](https://github.com/PetitPrince/tgm4-sequencer/blob/045c3498099a481123897c84facb2b6d8ba63092/main.py#L247-L278)识别块序，[tgm4timer](https://github.com/syagamisrash/tgm4timer/blob/ca94be6ac0125d39f0a8161935a42ddad69e569d/README.md#L20-L65)记录分段。已核对的这些入口无法单独给出某手实际用了哪些按键和在哪一帧锁定。尚无可投入校准的同版本完整标注，不能从视频显示延迟倒推按键时刻。

## 离线评测与复现

### 同供给的单人结果

2026-12-29，Apple M1、Rust 1.88.0 release。每个引擎单线程，同批开两个进程。`target` 按模式调整决策，`safe` 使用相同物理和可见信息，只根据盘面与消行保命。每种操作各取 24 个种子（40000–40023），各策略从空场、0 级起步，启用 Hold，关闭本篇 Legacy 和斜向开关。Ti 可见后 3 块，本篇 6 块。自适应束宽和深度上限为 12 × 5，每手最多 4096 个候选，未设墙钟时限。这批与调参时用的 12000 段种子分开。

| 模式 | 完成标准 | target | safe |
|---|---|---:|---:|
| SHIRASE | 通过 500 和 1000 两道限时 | 48/48 | 48/48 |
| SHIRASE | 1300、S13 且大块片尾生还 | 48/48 | 48/48 |
| Ti MASTER | 到达 999 | 48/48 | 48/48 |
| Ti MASTER | 9 个 COOL | 48/48 | 38/48 |
| Ti MASTER | 不可见片尾生还 | 48/48 | 7/48 |
| Ti MASTER | 满足完整 GM 表现条件 | 48/48 | 0/48 |
| 本篇 MASTER | 2600 并进入返场 | 48/48 | 44/48 |
| 本篇 MASTER | 再次到达 2600，GM Rounds | 48/48 | 35/48 |

- SHIRASE 的完成率同为满分。比较首达 1300 的游戏内时间，CLASSIC 的 `target` 在 20/24 对更快，平均快 141.7 帧。WORLD 在 23/24 对更快，平均快 101.5 帧。大块片尾另计。
- Ti MASTER 的 `target` 在默认资格下 48 局均显示 MM。改用明确设置 MM 资格与 GM 考试的局面重跑，48 局均判 GM。去除资格、考试字段和机器计时后，46,330 次决策的可见队列、输入、结算和局面逐项相同。考试组用于核对判级，不增加独立样本数。
- 本篇 MASTER 的 `safe` 中，TGM 操作 21/24、STANDARD 14/24 在返场内完成。`target` 在双方均首达的 44 对中均更快。首次抵达平均用时为 TGM 操作 12,241.54 帧、STANDARD 14,174.79 帧。返场消耗 2,922–3,570 帧，未超出 3,900 帧。

### 两个影响结果的边界

1. 本篇 MASTER 在 1299 级有等级停点。如果模拟进入 1300 的子节点才开始计整盘成本，搜索就可能主动堵住能消行的缺口。开发样本 STANDARD 12002 曾有连续 35 手不消行。同理，37 格冰变成 38 格冰时，若在树中途切换评分，冻结一格反而能换来更高分。现在评分目标由根局面决定，[过段测试](../tests/tgm_search.rs)检查单层消行和多层四消，[评分测试](../crates/games/tgm/src/search.rs)检查同盘多冻一格的代价。
2. 跨过 1300 后还要预留返场余量。对开发组 STANDARD 12000–12011，固定评分后 12 局均首达、9 局返场成功，加上可复验的等待后为 12 局成功。平均首次到达从 13,906.08 帧增至 14,141.42 帧，代价约 3.92 秒。这组只用于解释取舍。

另从 1300 级空场起练，固定勋章 `0,50,0,28`，起始冻结延迟 136 帧。42000–42011 的两种操作共 24 局，23 局到达 2600，STANDARD 42003 在 1999 顶出。同一失败样本只将深度上限调至 6 便能通过。为避免只看这一局，又在 46000–46015 上分别跑深度 5 和 6，两组均为 32/32。深度 6 用了 15,556,352 个候选，深度 5 用了 12,516,083 个，故保留默认上限 5。练习不计入普通局成绩。

### SHIRANUI 的配对对战

对战单独用 50000–50023，每种操作 24 对、48 场 BO3，固定 8 × 3、每手 4096 个候选、后 6 块可见，延迟附加值 0，单轮 7200 帧。每对调换供给。以下统计均按本项目的 `target` 对 `safe` 计算，没有接入官方 CPU。

| 操作 | BO3 胜负 | 小局胜负 | 原始攻击（双方） | 抵消后送出（双方） | 结束时仍存活的小局（双方） |
|---|---:|---:|---:|---:|---:|
| TGM | 46–2 | 94–12 | 14,555 / 11,639 | 12,624 / 9,504 | 96 / 82，共 106 局 |
| STANDARD | 47–1 | 95–8 | 14,219 / 10,689 | 12,617 / 8,625 | 95 / 95，共 103 局 |

为分清路径和策略的影响，固定上面 48 场 TGM 操作的种子、供给方向、参数和判定，用另外两份开发时保留的程序做对照。

| 开启的改动 | 程序 SHA-256 前 12 位 | BO3 胜负 | 相比上一行转胜 / 转负 | target 小局存活 |
|---|---|---:|---:|---:|
| 低重力先瞬降再锁定 | `96637ce90fe0` | 26–22 | — | 69/121 |
| 再允许空中直接硬降 | `7cd0be6ae62e` | 43–5 | 19 / 2 | 90/110 |
| 再加入提前防守 | `e58fc2c515d8` | 46–2 | 5 / 2 | 96/106 |

增加直接硬降路径后，双方都可使用更短的锁定路径。这里比较的是两种策略在同一个候选生成器下的相对表现，不能把 17 场的差异归给单方升级。提前防守只影响 `target`，最后两行有 41 场均获胜。BO3 提前结束会改变小局分母。只据这批配对结果不能保证对更强对手也有效。旧程序只用于本地对照，当前源码默认包含两项改动。

### 决策用时

以下单位为微秒。按每次完整决策汇总取第 50、95 和 99 百分位，含路径生成、搜索和复验，排除进程启动与文件读写。表中按 `target`、`safe` 分列。主评测未发生节点预算截断。机器上还有其他并行任务，尤其是尾部延迟会受系统调度影响。

| 模式、操作 | target 次数 | p50 / p95 / p99 | safe 次数 | p50 / p95 / p99 |
|---|---:|---:|---:|---:|
| SHIRASE CLASSIC | 25,385 | 775 / 6,913 / 19,903 | 29,291 | 742 / 6,949 / 19,295 |
| SHIRASE WORLD | 25,453 | 1,249 / 12,430 / 23,676 | 29,525 | 1,233 / 12,720 / 24,539 |
| Ti MASTER CLASSIC | 22,812 | 993 / 11,552 / 24,144 | 24,301 | 1,115 / 11,522 / 24,159 |
| Ti MASTER WORLD | 23,518 | 1,339 / 13,017 / 25,301 | 24,862 | 1,310 / 13,611 / 25,624 |
| 本篇 MASTER TGM | 31,897 | 1,356 / 12,867 / 23,041 | 46,269 | 1,339 / 13,012 / 24,314 |
| 本篇 MASTER STANDARD | 30,624 | 2,373 / 18,719 / 29,910 | 42,719 | 3,022 / 21,054 / 33,604 |
| SHIRANUI TGM | 32,460 | 5,847 / 31,139 / 44,538 | 27,336 | 5,706 / 30,337 / 43,363 |
| SHIRANUI STANDARD | 37,102 | 963 / 12,219 / 25,608 | 29,703 | 951 / 11,798 / 25,294 |

单独测了 `--budget-us 8000`。每组 `target` 使用 45000–45003、每局前 500 手、单进程，其余单人参数不变。每行各测 2000 手无墙钟限时和 2000 手有限时。超时率按实际耗时严格大于 8000 微秒计算。截断率指退回前一完整搜索层的决策比例。两者可能不同，`--budget-us` 无实时保证。

| 模式、操作 | 无墙钟限时 p95 | 8 ms 下 p50 / p95 / p99 | 超时率 | 截断率 |
|---|---:|---:|---:|---:|
| SHIRASE CLASSIC | 2,409 | 740 / 2,488 / 10,544 | 1.85% | 1.85% |
| SHIRASE WORLD | 8,318 | 1,176 / 6,851 / 14,418 | 4.30% | 4.30% |
| 本篇 MASTER TGM | 10,718 | 1,312 / 8,086 / 10,916 | 7.30% | 7.25% |
| 本篇 MASTER STANDARD | 13,806 | 2,017 / 8,725 / 14,082 | 12.80% | 12.80% |

再测低开销的两手搜索。55000–55007，每种操作、每种策略各 8 局，固定 4 × 2、4096 个候选、8 ms 软限时。只截取到本篇 MASTER 首达 300、SHIRASE 通过 500 为止的决策，包含跨线的最后一手。两种策略合计 64 局都过了各自检查点，18,255 次决策没有超过 8 ms。`target` 的具体用时如下。

| 模式、操作 | 检查点 | 决策次数 | p50 / p95 / p99（微秒） |
|---|---:|---:|---:|
| 本篇 MASTER TGM | 8/8 | 1,596 | 347 / 754 / 1,208 |
| 本篇 MASTER STANDARD | 8/8 | 1,576 | 545 / 670 / 1,467 |
| SHIRASE CLASSIC | 8/8 | 2,884 | 203 / 295 / 575 |
| SHIRASE WORLD | 8/8 | 2,897 | 326 / 400 / 758 |

若统计到实验设定的落块上限（本篇 300 块，SHIRASE 500 块），两种策略合计 25,546 次决策中有 8 次超过 8 ms。本篇 STANDARD 的 `target` 在 55003 达到 368 级后顶出。该种子用自适应搜索、4096 个候选且不设墙钟时限重跑，达成 GM Rounds。只看开局不足以判断后期存活。

### 批量运行

在仓库根目录先构建 release。下列命令使用 POSIX shell。每组输出目录必须全新或为空。`--jobs 2` 会并行启动两个引擎进程，独立于每个引擎内的单线程决策。`--trace` 保存并复验每份回放。完整主评测的回放约占 1 GiB，可以先将每组的 `--count` 缩为 1。

```sh
base=$(mktemp -d target/tgm-trials.XXXXXX)
for mode in ae-master ti-master shirase; do
  python3 -B scripts/tgm_bench.py "$mode" --start 40000 --count 24 \
    --jobs 2 --adaptive --nodes 4096 --trace --out "$base/$mode"
done
python3 -B scripts/tgm_bench.py ti-master --start 40000 --count 24 \
  --state examples/tgm-ti-exam.json --policy target --adaptive --nodes 4096 \
  --trace --jobs 2 --out "$base/ti-exam"
python3 -B scripts/tgm_bench.py ae-master --start 42000 --count 12 \
  --practice --level 1300 --medals 0,50,0,28 --policy target --adaptive \
  --nodes 4096 --trace --jobs 2 --out "$base/ice"
python3 -B scripts/tgm_bench.py shiranui --start 50000 --count 24 \
  --width 8 --depth 3 --nodes 4096 --trace --jobs 2 --out "$base/shiranui"
python3 -B scripts/tgm_verify.py "$base/ae-master" "$base/ti-master" \
  "$base/shirase" "$base/ti-exam" "$base/ice" "$base/shiranui"
```

每组 `run.json` 保存参数和程序 SHA-256。`games.jsonl` 逐局记录结果，`summary.json` 汇总。独立复验只运行由本地命令指定的可信引擎，不启动档案中记录的程序。它还会核对配置、双方供给、汇总、决策样本和延迟统计。用 `--engine` 明确指定其他可信程序时，输出中的校验器指纹可以与录制程序不同。

主评测共 408 份回放、537,658 次决策，其中单人普通局 288 份，考试 48 份，练习 24 份，对战 48 份（每份两场 BO3）。单人和对战录制程序的 SHA-256 前 12 位分别为 `96637ce90fe0` 和 `e58fc2c515d8`，该轮复验程序为 `9f45ee6c89eb`。对战策略调整只涉及 SHIRANUI。该轮复验程序还重新选择了 12 份样本的全部动作，各取两种操作的单人普通局及考试 40000、练习 42003、对战 50000，去除耗时和校验和后 13,485 次决策均与原记录一致。另有独立的短冻结深度比较、两手开局、墙钟预算和开发实验，未计入这 408 份。

```sh
for depth in 5 6; do
  python3 -B scripts/tgm_bench.py ae-master --start 46000 --count 16 --jobs 1 \
    --practice --level 1300 --medals 0,50,0,28 --policy target --adaptive \
    --width 12 --depth "$depth" --nodes 4096 --trace --out "$base/depth-$depth"
done
for mode in ae-master shirase; do
  limit=300
  if [ "$mode" = shirase ]; then limit=500; fi
  python3 -B scripts/tgm_bench.py "$mode" --start 55000 --count 8 --jobs 1 \
    --limit "$limit" --width 4 --depth 2 --nodes 4096 --budget-us 8000 \
    --trace --out "$base/short-$mode"
  for us in 0 8000; do
    python3 -B scripts/tgm_bench.py "$mode" --start 45000 --count 4 --jobs 1 \
      --limit 500 --policy target --adaptive --nodes 4096 --budget-us "$us" \
      --trace --out "$base/$mode-$us"
  done
done
```

### Windows 复验

在 Windows x64 上可以用原生 Rust 工具链构建。命令行示例中的 `target/release/aotaka` 改为 `.\target\release\aotaka.exe`。单独解压的便携包中使用 `.\aotaka.exe`，Python 工具加上 `--engine .\aotaka.exe`。程序自行写入回放，避免用旧版 PowerShell 重定向 JSONL 时改变编码。

本轮用 [Rust x86_64-pc-windows-gnullvm](https://doc.rust-lang.org/rustc/platform-support/windows-gnullvm.html) 与 [LLVM-MinGW UCRT 20261215](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215) 在 macOS 交叉构建，在隔离的 [Wine 11](https://github.com/Gcenx/macOS_Wine_builds/releases/tag/11.0_1) 中运行。两套程序对 28 条有输入的合成判例给出相同的逐帧结果，另有 3 条输入未知。四个模式的两种操作类型均做了短局交叉复验。种子 42 的 SHIRASE CLASSIC、Ti MASTER WORLD 考试、本篇 MASTER 两种操作和 SHIRANUI STANDARD 还跑了完整流程，五份回放均由两套程序复验。此结果未覆盖 Windows 原生调度、实际 Steam 版本或控制器。

## Rounds 称号估算

**低于 1300 是按基础档直接获得 King of Rounds 的条件。** 冻结格够少时，回退等级更高也可能拿到 King。这里的前提是本篇 MASTER 普通局在 7 分 15 秒内首达 2600，并在回退后 65 秒内再次到达 2600。`tgm rounds` 只计算已成功返场的称号，不检查这两段计时。用 `tgm run` 或 `tgm verify` 检查整局。

设 `x` 为返场开始时显示的等级，`n` 为**第一次**到达 2600 时尚未解冻的单元格数。只数已经结冰的格子，按格计数。不能拿返场终点的冰格数、累计 Pikii 勋章、冰行数或四格块数量代替。根据 [TetrisWiki 的基础档表](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#End_game)、[25 个冰格加 5 档的修订示例](https://tetris.wiki/api.php?action=compare&fromrev=26501&torev=26506&format=json)和[计数时点的更正](https://tetris.wiki/api.php?action=compare&fromrev=26506&torev=26507&format=json)，先按 `x` 查基础档，再上调 `max(0, 30 − n)` 档，最高为 King of Rounds。下表每往下一行升一档，最后一列只对成功返场有效。

| 回退等级 x | 基础称号（省略 GRAND-MASTER!） | 拿到 King 允许的最多冰格 |
|---:|---|---:|
| 1960–2599 | Rounds | 16 |
| 1940–1959 | Rounds-One | 17 |
| 1920–1939 | Rounds-Two | 18 |
| 1900–1919 | Rounds-Three | 19 |
| 1850–1899 | Rounds-Four | 20 |
| 1800–1849 | Rounds-Five | 21 |
| 1750–1799 | Rounds-Six | 22 |
| 1700–1749 | Rounds-Seven | 23 |
| 1650–1699 | Rounds-Eight | 24 |
| 1600–1649 | Rounds-Nine | 25 |
| 1550–1599 | Rounds-Ten | 26 |
| 1480–1549 | Rounds Sir Tristan | 27 |
| 1370–1479 | Rounds Sir Gawain | 28 |
| 1300–1369 | Rounds Sir Lancelot | 29 |
| 0–1299 | King of Rounds | 不限 |

### 公开录像对照

下面两局均为 Greentea 的 TGM Rule。逐画面读取回退后的 LEVEL 和最终称号，冻结格由人工逐排数出。链接分别定位到首次 2600、返场和结算。两段录像均未显示可核对的客户端版本号。

| 录像日期 | 首次到达时的冻结格 | 回退等级 | 基础档 | 实际结算 |
|---|---|---:|---|---|
| 2026-05-29 | [底部两排各 9 格，共 18 格](https://www.youtube.com/watch?v=lh47HwuEbt4&t=385s) | [1798](https://www.youtube.com/watch?v=lh47HwuEbt4&t=408s) | Rounds-Six | [King of Rounds](https://www.youtube.com/watch?v=lh47HwuEbt4&t=479s) |
| 2025-10-10 | [六排各 9 格，至少 54 格](https://www.youtube.com/watch?v=St4hTVtUceo&t=367s) | [1796](https://www.youtube.com/watch?v=St4hTVtUceo&t=390s) | Rounds-Six | [Rounds-Six](https://www.youtube.com/watch?v=St4hTVtUceo&t=458s) |

两局在同一基础档却获得不同称号。第一局已封顶，第二局达到无加成的冰格数量，故都不能独立验证每少一格升一档。[日文玩家记录](https://wikiwiki.jp/tgm-series/TGM4/MASTER)中的称号门槛与发块顺序也有待确认的说法。这里采用英文社区的分档和返场换序假设。[Steam 开发者讨论](https://steamcommunity.com/app/3328480/discussions/0/603038271247912624/#c807952395547989956)没有给出可核验的完整公式。后续优先寻找同版本中少于 30 格、加成后仍未封顶的录像，尤其是 1750–1799 级、22 和 23 格的对照。

```sh
target/release/aotaka tgm rounds --rewind-level 1798 --finish-ice 18
target/release/aotaka tgm rounds --rewind-level 1796 --finish-ice 54
target/release/aotaka tgm rounds --rewind-level 1798
```

第一条输出中的 `base` 是 Rounds-Six，`ice_bonus` 是 12，`applied_bonus` 是封顶实际需要的 8 档，`estimated` 是 King of Rounds。第二条用可见冰格下界即可确定无奖励。第三条没有冰格观测，保留基础档，冻结格、奖励和最终估算均返回 null。输入等级限 0–2599，格数限 0–220。

[结算实现](../crates/games/tgm/src/ae.rs)只在本篇 MASTER 成功返场时派生 `rounds_estimate`。[CLI](../src/tgm_cli.rs) 的 `run`、`verify` 和完成返场的 `judge` 都会返回它。`grade` 仍为 GM Rounds，`tgm-trace-v1` 继续保存原始观测和结算，不写入估算。搜索评分和出招逻辑未使用这张表。`start=Scenario` 也可复核给定局面的最后一手，但批量统计的 `rounds_estimates` 只计 `Fresh`。字段 `cleared` 是成功返场数，`base_king` 为基础档即 King，`bonus_only_king` 为依赖加成获得 King，`estimated_king` 为估算总数，`unknown` 是成功返场中无法给出最终估算的局数，`zero_ice` 只数成功返场且首次到达时没有冻结格的局。

### 本篇 MASTER 的整局复验

2026-12-29 再测。沿用上文的空场 0 级、后 6 块可见、Hold 开、默认输入开关，使用自适应 12 × 5、每手最多 4096 个候选。两种策略同种子、同操作、同预算，各用两个进程批量运行，单局单线程。每个表格单元使用该组全部起局作分母，包含未能完成返场的局。两种操作共享种子编号，统计的是局数。

| 种子与策略 | 成功返场 | 基础档 King | 靠加成获得 King | 合计估算 King | 首次零冰且成功返场 |
|---|---:|---:|---:|---:|---:|
| 40000–40023 · target | 48/48 | 1/48 | 47/48 | 48/48 | 43/48 |
| 40000–40023 · safe | 35/48 | 0/48 | 34/48 | 34/48 | 30/48 |
| 60000–60031 · target | 64/64 | 0/64 | 64/64 | 64/64 | 56/64 |
| 60000–60031 · safe | 51/64 | 0/64 | 50/64 | 50/64 | 45/64 |

- 第一批只用新程序复验原来的 v1 回放。以种子 40012 为例，TGM 操作的 `target` 回到 1286、首次有 27 格冰，不依赖加成。STANDARD 回到 1776、首次只有 1 格冰，从 Rounds-Six 升到 King。STANDARD 的 `safe` 在 40015 回到 2125、首次有 73 格冰，返场成功仍只有 Rounds。
- 第二批没有据结果改策略。`target` 两种操作各 32/32 达到估算 King，首达用时 11899–14979 帧，返场用时 3259–3554 帧，最少剩余 346 帧。按上表逐局核对，最接近冰格上限的是 STANDARD 60025，回退 1831 级，允许 21 格，首次有 9 格。这个余量假定等级和其他条件保持不变。`safe` 的 TGM 操作为 30/32，STANDARD 为 20/32，另有一局 STANDARD 60008 返场成功但首次有 54 格冰，仍为 Rounds。
- 新程序 `77c71a595b79` 校验了主评测的全部 408 份旧回放，计 537,658 次决策。旧程序 `9f45ee6c89eb` 反向读取了第二批 128 份新回放，计 203,091 次决策。两版的原有结果字段逐项相同，新程序为其中 115 次成功返场给出额外估算。旧批次的结果文件保持原样。若新批次已经保存称号，`scripts/tgm_verify.py` 会比对其内容。

### 软限时对整局的影响

从第二批中取 60000–60015，仅跑 `target`，每种操作各 16 局，单进程，调整每手墙钟预算。两组都复用了已有开局。在每组中，超时指实测耗时严格超过预算，截断指搜索未完成计划中的层数。模拟游戏时钟只累计动作和等待帧，不计计算耗时。

| 预算 | 操作 | 估算 King | 决策数 | p50 / p95 / p99（微秒） | 超时 / 截断次数 | 返场用时（帧） |
|---|---|---:|---:|---:|---:|---:|
| 8 ms | TGM | 16/16 | 21,195 | 1133 / 3245 / 3995 | 15 / 15 | 3259–3554 |
| 8 ms | STANDARD | 16/16 | 20,404 | 1833 / 5190 / 6386 | 31 / 31 | 3282–3823 |
| 16 ms | TGM | 16/16 | 21,174 | 1139 / 3243 / 3942 | 1 / 1 | 3259–3554 |
| 16 ms | STANDARD | 16/16 | 20,392 | 1832 / 5005 / 6168 | 3 / 3 | 3282–3527 |

8 ms 组最紧的一局只剩 77 帧。两组都有单次决策超过一帧（60 Hz），实际接收按键前还需要观测与调度时间。墙钟预算会使同一局在不同负载下选招不同。这里的成功率只适用于离线模型，不能据此推断 Steam 客户端上的执行成功率。

```sh
dest=$(mktemp -d target/tgm-rounds-check.XXXXXX)
python3 -B scripts/tgm_bench.py ae-master --start 60000 --count 32 --style both \
  --jobs 2 --adaptive --nodes 4096 --trace --out "$dest/fresh"
for us in 8000 16000; do
  python3 -B scripts/tgm_bench.py ae-master --start 60000 --count 16 --style both \
    --jobs 1 --policy target --adaptive --nodes 4096 --budget-us "$us" \
    --trace --out "$dest/budget-$us"
done
python3 -B scripts/tgm_verify.py "$dest/fresh" "$dest/budget-8000" "$dest/budget-16000"
```

## 逐帧按键与操作校准

`--controls` 让首步和后续各层都在按键限制内选路。手工局面也可设置 `position.controls`。不带该字段且不带开关的旧记录继续使用原判定。回放仍用原来的行格式，启用按键限制的记录需使用支持该字段的引擎。没有键盘驱动、窗口捕获或客户端连接。实机测试前仍需确认版本、操作设置和授权。

```sh
bot=target/release/aotaka
"$bot" tgm suggest shirase --controls --lead 2 --single-turn <<'JSON'
{"visible":[{"piece":"O"},{"piece":"I"}],"position":{"style":"Ars","level":300,"entry":6}}
JSON
"$bot" tgm confirm shirase --controls < examples/tgm-confirm.json
"$bot" tgm recover shirase --controls < examples/tgm-recover.json
"$bot" tgm stream shirase --controls < examples/tgm-stream.jsonl
python3 -B scripts/tgm_calibrate.py examples/tgm-controls.jsonl
python3 -B scripts/tgm_timing.py examples/tgm-timing.jsonl
```

### 把按住和新按分开

| 参数 | 本地约定 | 需要实测的差异 |
|---|---|---|
| `--das N` | 按下即横移一格，首次采样计入 DAS。冷启动的 DAS 4、ARR 2 在活动帧 1、4、6、8 尝试横移。DAS 1 从首帧起按 ARR 重复 | 省略时用模式、等级、操作类型及 Legacy 选择时序。显式值替换最终 DAS，跨段也固定，只适合该设置的对照 |
| `--arr N` | 蓄满后每 N 帧再尝试移动一格。默认 1。撞墙仍保持重复相位 | 0 帧瞬移和一帧移动多格均未建模 |
| `--lead N` | 入场等待（ARE）开始时先用 N 帧松开所有按键，可在此期间计算。默认 1。剩余等待帧才可预输入 | 消行动画能否全程蓄力、锁定帧按住能否带到下一块、重新按方向的采样点均待核对 |
| `--single-turn` | 每个方向只用一个旋转键，连转需有松键帧，禁用同方向双键半转。Ti 始终用此子集 | 本篇默认假设两个同方向按键独立，可交替触发。控制器映射或键盘冲突可能破坏该假设 |

三个帧数参数都取 1–32。游戏更新帧与录屏刷新、键盘自动重复要分别记录。[Steam 2.6.0.0 预览公告](https://steamcommunity.com/app/3328480/discussions/0/591824723217789304/)指出 EXTRA 可能减速，关闭 V-Sync 时控制数值偶有偏差。实测应固定 V-Sync，切换后另建一批。

- `schedule` 给出每帧完整按下集合 `down`。上一帧有而这一帧没有的键要松开，连续出现表示保持。`[]` 是已知的全部松开，漏记一帧必须保留为未知。计时从上次锁定后的第一帧开始，最后一帧 ARE 对应出生观测，下一帧才是活动输入 1。实际开始前、停止时、失焦时和每局结束都应确保按键已释放。
- `Left`、`Right` 反向前留一次横向松开。向下后切向上、向上后再按上或下也留松开帧。`Cw1/Cw2`、`Ccw1/Ccw2` 指顺时针和逆时针操作，`Hold` 换块，`Extra` 修饰本篇 TGM 落键。`Up` 代表游戏内向上落块操作。[官方手册第 2 页](https://www.arika.co.jp/product/tgm4_hp/TGM4_Manual_st_en.pdf#page=2)本篇默认键位中，方向键 ↑ 可用于旋转，向上落块可用空格。务必按所选操作类型和实际键位映射。没有证据表明 EXTRA 与本篇的多键采样完全一致。
- [动作生成](../crates/games/tgm/src/motion/routes.rs)要求预旋（IRS）或预换（IHS）至少还有两次可采样机会，横向预蓄力至少还有 `max(DAS,3)` 帧。这样整组预输入晚一帧仍可在出生前蓄至 DAS−1，活动帧保持同向即触发连移。没有 ARE 时按中立起步，不使用未知蓄力。手工 `judge` 也允许较短的横向预蓄力，用于测量临界时序。按键模式不接受出生后再 Hold 的 `pre_hold_irs`，也没有搜索任意斜向组合。`--diagonals` 是合并开关，尚未细分[上下两个方向的设置](https://steamcommunity.com/app/3328480/discussions/0/516332888607765713/?ctp=1&l=japanese)。
- 参考 [Cambridge 的蓄力和连移](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/gamemode.lua#L586-L645)、[旋转边沿](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/rulesets/ruleset.lua#L53-L104)、[Cold Clear 的控制器](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/battle/src/controller.rs#L83-L117)及 [PoochyBot 的按键检查](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/net/tetrisconcept/poochy/nullpomino/ai/PoochyBot.java#L629-L704)与[重算入口](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/net/tetrisconcept/poochy/nullpomino/ai/PoochyBot.java#L276-L303)。这些实现提供了检查思路，Steam 的具体时序需另测。

### 连续观测与重算

`suggest --controls` 给出候选 `action` 和 `schedule`。`judge --frames --controls` 还会输出出生到锁定的逐帧姿态。未能在阶段截止前锁定的提议没有可执行日程。`position` 固定为上一块锁定后的局面，`visible` 固定为当时可见的队列，包括换块前的当前块。用当前帧临时补一份新队列会改变 Hold 和预览的含义。

1. [出生核对样例](../examples/tgm-confirm.json)从第 40 帧锁定开始。`observed_buttons` 必须是从第 41 帧起游戏实际采样的连续按键，`observed_spawn` 记录第 46 帧出生姿态。活动中使用 `observed_frame` 替换它，提供明确的帧号、块型、朝向及四格坐标。仅有发送意图、缺帧或看不清朝向时，不应假设历史正确。
2. `confirm --controls` 只在按键历史与当前姿态都吻合时返回 `Match` 和一帧 `next`。已锁定为 `Locked`，缺少证据为 `Unknown`，不一致为 `Mismatch`，过期为 `Expired`。后四种结果都没有下一帧指令。
3. [重算样例](../examples/tgm-recover.json)中第 47 帧应向右，但实际仍是中立。去掉旧 `action`，给 `recover` 完整按键历史和 `observed_frame`。[恢复逻辑](../crates/games/tgm/src/controls.rs)从历史重建已花费帧数、横移相位、旋转、重力余数、接地与刷新次数，固定已经发生的换块和操作，只从当前状态重新搜索。`Replanned` 返回可继续核对的完整 `action` 和第 48 帧 `next`，不要重发已执行的前缀。`NoRoute` 表示在本次搜索范围内没有后续路径。
4. 整组预输入晚到时，`path.entry.late` 表示本块额外的中立等待帧，不改变下一块的 `lead`。只接受连续中立后的一组稳定按键。断续按住、不同步起按、缺失采样、不可表示的绑定或重建姿态与画面不一致时停止。没有多盘面推断或隐形片尾的视觉恢复机制。

[常驻接口](../src/tgm_cli.rs)用 `tgm stream <模式>` 启动，默认启用按键约束，启动参数只接收按键和搜索选项。每行一个独立 JSON，最多 4 MiB。`id` 为无符号整数，`op` 为 `suggest`、`judge`、`confirm` 或 `recover`，`data` 为对应单手命令的完整输入，包括操作类型等局面设置。`judge` 默认返回逐帧姿态。每条请求后立即刷新输出，不保留上一条的计划或姿态。局面内给出的按键设置须与启动时一致。

[四条请求示例](../examples/tgm-stream.jsonl)依次为出生匹配、漏键导致不匹配、按实际历史重算和时间用尽。依次返回第 47 帧 `Right`、空、第 48 帧 `Down`、空。无效行返回 `error` 与 `result=null`，下一行仍可处理。请求超长则结束进程。

`window_us` 可填从本行读完起还剩的微秒数。搜索使用它与 `--budget-us` 中较紧的时限。程序在输出前检查 `elapsed_us`，时间用尽时只返回 `Late`，不放行动作。省略时不会自动假设帧率或剩余时间。计时不含管道排队、输出编码、传输和设备延迟。接收端还要核对请求编号及实际帧号，错过 `next.frame` 则丢弃并重新取样。只应在 `result.status` 为 `Match` 或 `Replanned` 且目标帧仍可赶上时使用 `next`。

### 用人工样本校准

[时序文件](../examples/tgm-timing.jsonl)的三次合成试验得到 `das=8,arr=1`，含 20 个可见帧和一个缺失帧。这个结果只能说明样例和本地模型相符。固定一次测量的 Build、模式、操作类型、等级与速度段、设备、V-Sync、Legacy 等条件，另建 `source=manual` 的文件。Ti MASTER 还要保持 COOL 加速状态一致。不同条件分文件保存。

1. 选普通 O 块，水平通路留空，避免旋转、换块或锁定。`start_x` 取按键开始前 O 的左列（0–8），`direction` 为 −1 或 1。冷启动先松开，再持续单方向按住。`precharge=0` 表示首个按键在活动帧，正值表示出生前已连续采到的同向帧数。首个 `x` 是第一帧活动更新后的左列。
2. 连续记录到至少两次重复移动，留意抵墙后观测会失去分辨力。能确认缺了几次更新时，用对应数量的 `null` 补位。帧数未知时丢弃该试次。换向、撞墙再移出、不同消行等待和按键同时触发应分开测试。
3. [`tgm_timing.py`](../scripts/tgm_timing.py)用独立算式比较全部 1,024 对候选参数。`Unique` 退出 0，`Contradiction` 退出 1 并标出首次冲突，格式错误退出 2，`Ambiguous` 退出 3。只有唯一解才输出参数。左右分别重测，并用未参与拟合的样本验证。若冷启动与预蓄力无法同时拟合，应回查计时模型和遗漏帧。
4. [`tgm_calibrate.py`](../scripts/tgm_calibrate.py)继续比对轨迹、锁定和结算。[按键样例](../examples/tgm-controls.jsonl)还核对 `expected.schedule` 的每一个按键帧。空数组表示中立时使用 `down:[]`。未知操作用 `action:null`，只统计为未知。`tgm_probe.py` 另用带 `--controls` 的单人回放做延迟试验，不用实机数据也能复查程序行为。

### 按键模式的整局结果

2026-12-29，Apple M1，Rust 1.88.0 release。所有结果均为离线模型。按键约束加入后，旧档只用于回归。当前引擎复验了 `tgm-eval-v2` 六组和 `tgm-rounds` 三组的 600 份无按键约束回放、815,118 次决策。控制组的回放由 `f754e815e2c0` 录制，加入 `late` 与常驻接口的 `9bc516a73385` 按录制动作复验。这里的短标识为本地二进制 SHA-256 前 12 位。

**开发组暴露的失败路径**

- Ti MASTER CLASSIC 71006 在 65 级四消跨过 70，首段分割只用了 1,753 帧。下一段在 170 级的锁定已用 1,888 帧，超过前段加 120 的 1,873 帧上限。模拟考试只得到 MM。启用按键模式后，首段目标比原先多留 120 帧，分散到前面的落块，实际等待仍须重放验证。回归用例见 [`controls_leave_slack_for_the_second_ti_cool_after_an_early_quad`](../tests/tgm_cli.rs)。相对时限采用 [Ti 社区资料](https://tetris.wiki/TGM3#Master)，EXTRA 的精确采样点待校准。
- 72000–72015 的 CLASSIC 初版 5 局在 118–196 级顶出。72009 在 82 级有一个手工可行的动作。I 块预旋后保持左移 5 帧、瞬降、松键、向下，第 8 帧可以填入最左侧的井。常规队列已满，15 种落点均漏掉它。见 [最左井测试](../tests/tgm_controls.rs)与[队列保留条件](../crates/games/tgm/src/motion/routes.rs)。低重力时把队列加到 1,024 或只给连移、瞬降和松键多留 128 个位置，16 局均通过前 170 块，各局 P95 的算术平均分别为 10.54 和 6.78 毫秒。保留后者。修正后 71000–71007 及 72000–72015 两种操作共 48 局均获模拟考试 GM。这些样本参与了选型。
- TGM4 MASTER 的 71000–71007 使用 `--controls --adaptive --nodes 4096 --budget-us 8000`，两种操作共 15/16 完成返场。STANDARD 71000 在 899 级顶出。同一组不设墙钟时限时完成 16/16。限时受负载影响，未证明单次截断直接造成了失败。

**独立整局组**

单人用 73000–73015，每种操作各 16 局。每局单线程，两局并行，`target`、空场 0 级、默认分段 DAS、ARR 1、预留 1 帧，启用 Hold，Legacy 和斜向关闭。Ti 可见后 3 块，本篇 6 块。单人自适应上限 12 × 5，每手 4,096 个候选，无墙钟时限。Ti MASTER 载入 [MM 资格与 GM 考试](../examples/tgm-ti-exam.json)。两种操作共享种子编号。

| 模式 | 操作 | 成绩 | 决策 P95（毫秒） | 仅计算 / 再加 8 毫秒后预计错过首次按键 |
|---|---|---|---:|---:|
| SHIRASE | CLASSIC | 16/16 S13 且大块片尾生还 | 2.874 | 1 / 2 |
| SHIRASE | WORLD | 16/16 S13 且大块片尾生还 | 4.403 | 4 / 8 |
| Ti MASTER | CLASSIC | 16/16 模拟考试 GM | 5.067 | 3 / 10 |
| Ti MASTER | WORLD | 16/16 模拟考试 GM | 4.681 | 7 / 13 |
| 本篇 MASTER | TGM | 16/16 返场，16 次估算 King | 9.601 | 27 / 65 |
| 本篇 MASTER | STANDARD | 16/16 返场，15 次估算 King | 15.555 | 69 / 150 |

31 次估算 King 均依赖冰格加成。STANDARD 73000 回退到 1728，首次 2600 时有 25 格冰，升 5 档只到 Sir Gawain。这里用的是[社区估算方法](#rounds-称号估算)，没有客户端授予称号的证据。分段用时、返场生还、冰格与称号应分开检查。

SHIRANUI 用 73000–73007，每种操作各 8 对、16 场 BO3，交换供给，固定 8 × 3、4,096 候选，默认 7,200 帧、垃圾附加延迟 0。TGM 操作的 `target` 对 `safe` 为 12 胜 4 负，净送 2,568 对 1,953，双方各生还 25/40 小局。STANDARD 为 16 胜 0 负，净送 4,042 对 2,771，双方各生还 32/34 小局。两边都用相同的按键约束。这里的净送指自身攻击抵消来袭后的送出量。小样本及不同种子无法说明加按键约束对胜率的净影响。

### 按键复验与首次采样期限

- 随机高堆、悬挑和大块等 8,400 组输入局面，带按键约束的 165,210 条路径在索引与逐格两种碰撞检查中一致。其中 43,082 条包含预旋或预蓄力，整组预输入晚 1 帧后锁定相同，含 12,056 条横向预蓄力路径。两者共用帧解释器，只能核对加速与重放的一致性。
- 对上面的 96 份单人回放，通过常驻进程逐手核对 106,045 次决策。其中 16 次因片尾到时没有可执行日程，其余合计 1,544,122 帧。62,178 次含入场按键，其中 23,974 次含横向预蓄力。每次单独让入场按键晚一帧，仍给相同出生观测，`confirm` 均拒绝沿用旧日程。补入 `entry.late=1` 再核对，所有逐帧姿态、事件和结算均不变。不涵盖活动期丢键、同时按下的键分批送达或漏看一帧。`recover` 另外用可核对的实收历史做了[定向测试](../tests/tgm_cli.rs)。
- 以上压力测试的 168,207 次 `confirm` 请求包括原输入与故意扰动。按本篇 MASTER、Ti MASTER、SHIRASE 分别统计，管道请求到解码的 P95 为 181、187、178 微秒，分别有 2、1、7 次超过 1/60 秒。手工复现可用 [`tgm_probe.py`](../scripts/tgm_probe.py) 输入启用了按键限制的单人回放，每个文件单独统计。它先验回放，再逐帧检查按键和上述推迟试验。单文件百分位不能直接平均为整批百分位。
- [`tgm_verify.py`](../scripts/tgm_verify.py) 的 `first_press` 假设上块锁定后马上开始计算，以 60 Hz 下第一个非空按键样本的时刻作为截止。若入场预输入，默认首帧松键，第二帧才开始按住。若无预输入，计入 ARE 与活动期起始的中立帧。`compute_late` 只算决策，`with_lag_late` 再加 `--input-lag-us` 指定的假设开销。排除过期和没有按键的计划。对战按各自锁定时钟计算，包括结束时已选定但未执行的动作。不能从这两个数字推出实机丢键率。

### 限时与预留帧数

本篇 MASTER 74000–74007，每种操作各 8 局，沿用独立整局组的配置，只变更预留帧数与墙钟预算。每列合并两种操作。估算错过首次按键的附加开销统一为 8 毫秒。同一批种子复用四次。

| 预留 | 搜索软限时 | 完成返场 | 估算 King | 决策数 | 仅计算超出首按期限 | 计入附加开销后超出 |
|---:|---:|---:|---:|---:|---:|---:|
| 1 帧 | 8 ms | 16/16 | 16 | 20,872 | 1 | 1 |
| 1 帧 | 12 ms | 16/16 | 15 | 20,843 | 0 | 4 |
| 2 帧 | 8 ms | 16/16 | 15 | 20,724 | 0 | 1 |
| 2 帧 | 12 ms | 16/16 | 16 | 20,864 | 0 | 0 |

用新种子 75000–75015 固定 12 毫秒再测。每种操作各 16 局，前 8 个种子先跑预留 2 帧，后 8 个先跑 1 帧。每批按原动作复验，按全部决策重新计算百分位。模拟时钟仍只累计操作和等待帧。

| 预留 | 返场 / 估算 King | 决策数 | P50 / P95 / P99（微秒） | 超预算 / 截断 | 仅计算 / 再加 8 毫秒后错过首按 |
|---:|---:|---:|---:|---:|---:|
| 1 帧 | 32 / 32 | 41,383 | 2955 / 9424 / 12171 | 1100 / 1097 | 1 / 5 |
| 2 帧 | 32 / 32 | 41,417 | 3013 / 9310 / 12145 | 1064 / 1058 | 1 / 3 |

预留 2 帧仍会遇到没有 ARE 的边界。STANDARD 75003 首块用 9,010 微秒，TGM 75004 返场首块用 10,790 微秒，两者加 8 毫秒后均赶不上第一帧。STANDARD 75001 在 898 级的决策单独花了 52,892 微秒，已经超过第 3 帧。两档差异小且有调度噪声，保留默认 1 帧。需要在实际硬件上分别验证普通入场、开局、换场、失焦与减速。

旧版[8 / 16 毫秒测试](#软限时对整局的影响)的单进程、无按键约束两组各为 32 次成功返场。重读逐手计时，分别有 46/41,599 和 4/41,566 次超预算，6 次和 2 次超过 1/60 秒。它们与上表在操作约束、种子和并发数上都不同，不能直接用来比较性能。

```sh
d=$(mktemp -d target/tgm-controls-check.XXXXXX)
python3 -B scripts/tgm_bench.py ae-master --controls --adaptive --nodes 4096 \
  --style both --policy target --jobs 2 --start 73000 --count 16 --trace --out "$d/ae"
python3 -B scripts/tgm_verify.py "$d/ae" --input-lag-us 8000
python3 -B scripts/tgm_probe.py "$d/ae/"*-target-*.jsonl
cargo test --offline --locked --release -p aotaka-tgm --lib sampled_routes -- --ignored --nocapture
```

换为 `shirase` 或 `ti-master --state examples/tgm-ti-exam.json` 并使用新目录即可复验另外两个模式。时限组另传 `--lead 1` 或 `--lead 2` 及 `--budget-us 8000` 或 `--budget-us 12000`，按上表调整种子。每次新搜索受机器负载影响。复查已录动作和原始耗时用 `tgm_verify.py`，复测当前机器上按键核对的往返时间用 `tgm_probe.py`。

### 跨规则复盘与下一步验收

以下是对 2026-12-29 本项目三个方向的复盘。只比较验证方法。Jstris 和 S2 的实验数据由各自的工作树提供，本轮没有在 TGM 引擎里重做这些实验。

| 已有对照 | 可复用的检查 | TGM 另需复验 |
|---|---|---|
| Jstris 的 `docs/jstris-rotation-results.md` 在 164 个半转独占的挖掘或续连机会里区分了自动采用的 108 手和放弃的 56 手。两组干预的净送方向相反 | 去掉一个键后重新找所有可达替代，分别看原落点、同一目标、短期存活和整局成绩。保留未采用样本 | 本篇的同方向双键半转、Ti 的单旋转键子集、ARS 踢墙和 20G 剩余时间。不能直接移用 Jstris 的半转判定、固定 PPS 或单消权重 |
| S2 的 `docs/tetrio-s2-results.md` 第 445–457 行中，地形策略带来每块净发增加 0.071，同时己方实涨也增加，配对得分差为 0。第 529–531 行同工作量的 CPU 降低时墙钟 P99 没有同步下降 | 对战固定公开信息，交换供给，并让双方在分歧后重新决策。分列抵消、净送、双方实涨、存活和得分。同节点与同墙钟预算分开测 | SHIRANUI 要用自身的来袭、消行与计时。S2 的蓄力包、全旋收益、两手内压力门槛和帧时钟不能直接套用。MASTER 和 SHIRASE 仍按各自的完成条件评价 |

1. 先拿同一版本和设置的真实输入历史。分开核对冷启动、预蓄力、消行等待、开局和返场。独立样本中逐项比对首次横移、重复间隔、锁定帧和落点，歧义或不吻合时不得放行旧计划。当前只有合成记录及公开录像片段。
2. 再看预输入和松键给定时搜索带来的漏招。用同盘禁键、逐格验证和实机姿态复核。只比较在时限内可执行的替代路径，单列无替代解与证据缺失。
3. 最后比较等时整局。固定规则、可见信息、线程和预算，记录首按超期、最慢请求、按键拒绝和恢复结果。对战还要交换供给，跟踪分歧后五手、十手和终局。不能只据同盘得分提高就采用新策略。
