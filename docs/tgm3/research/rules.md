# TGM3 Ti 独立引擎 · 第一轮规则与逐帧操作调研

> R1 调研记录。文中原工程指 Aotaka 共享模型。实现状态以 [R20 验收](../omx-r18/REPORT.md) 为准，录像链接仅供复核。

**建议将 Ti 实现为独立的逐帧状态机，以街机规则为初始基线，保留 Steam EXTRA 的版本化校准参数。** 现有 Aotaka 已经积累了相当完整的速度表、旋转规则和评级逻辑，可以复用其研究成果和回归局面。操作执行、出生与锁定时序、垃圾行结算则需要重新建模。

本轮核对了当前 `main` 的 `c8d0dd8`、Cambridge `cdf73d99`、NullpoMino `4de098dd` 以及中英日资料。没有修改文件、写入 Wiki、启动实验或操作游戏。

## 一、Steam EXTRA 的证据边界

EXTRA 是 TGM4 中运行的 TGM3 Ti 移植版本。社区资料称其基本保留街机功能，WORLD 仍会反转旋转按钮。但存在直接影响逐帧操作的官方信息。

| 证据 | 已知情况 | 对独立引擎的影响 |
|---|---|---|
| [ARIKA 2.5.0.0 开发公告及回复](https://steamcommunity.com/app/3328480/discussions/0/591824446489136134/) | 开发者收到反馈，EXTRA 原有的不正输入对策影响键盘玩家的响应 | 不能假定键盘输入一定逐帧生效 |
| [ARIKA 2.6.0.0 开发公告](https://steamcommunity.com/app/3328480/discussions/0/591824723217789304/) | 恢复部分旧版控制行为，增加控制选项，明确 EXTRA 仍可能发生处理减速 | 游戏逻辑帧、显示刷新和实际时间必须分开 |
| [TetrisWiki EXTRA Mode](https://tetris.wiki/Tetris_The_Grand_Master_4_Absolute_Eye#Extra_Mode) | 社区记录移植版与街机版的基本对应关系 | 可作为规则初始依据，单帧行为仍需核对 |

**原 Windows 问题原因仍然未知。** 官方公告为输入过滤和运行减速提供了值得排查的线索，但没有证据证明之前的问题就是其中之一。

同样，不能直接将 TGM4 本篇的 Legacy、STANDARD、EXTRA 辅助落下键、斜向输入设置等规则移植到 Ti。

---

## 二、CLASSIC 与 WORLD 操作规则

### 2.1 基础区别

| 项目 | CLASSIC | WORLD |
|---|---|---|
| 旋转系统 | Ti-ARS | Arika SRS |
| J、L、T 出生方向 | 平边朝上 | 平边朝下 |
| A / B / C | 逆时针 / 顺时针 / 逆时针 | 顺时针 / 逆时针 / 顺时针 |
| D | Hold | Hold |
| 上 | Sonic Drop，瞬降后仍可操作 | Hard Drop，立即锁定 |
| 下 | 加速下降，接地可锁定 | Soft Drop，通常不立即锁定 |
| 接地重置 | Step Reset，实际下降才刷新 | Move Reset，移动及旋转受次数限制 |
| I 踢墙 | Ti 特殊规则 | 独立的 Arika I 表 |
| 20G | 出生即快速贴地 | 同左 |

来源：[TGM Guide](https://tetris.wiki/TGM_Guide)、[TGM3](https://tetris.wiki/TGM3)、[中文 TGM3 资料](https://tetris.huijiwiki.com/wiki/TGM3)。

接口应保留物理按钮 A/B/C/D。尤其 A 和 C 虽然旋转方向相同，仍然是两个独立输入。

### 2.2 CLASSIC / Ti-ARS

推荐按以下顺序判定一次旋转。

1. 尝试原地旋转。
2. 对横向 J、L、T 检查中心列限制。
3. 非 I、O 块依次尝试右移一格、左移一格。
4. T 满足目标朝向及几何条件时尝试向上一格。
5. I 使用自己的横踢或地踢规则。

其中有几个容易写错的细节。

- **中心列限制**取目标姿态按从上到下、从左到右检查时遇到的第一个碰撞格。仅检查中心列是否存在任何碰撞会排除合法旋转。
- I 从竖向转为横向时，存在侧面阻挡才尝试特殊横踢，顺序为右一、右二、左一。
- I 从横向转为竖向时，在接地条件下尝试向上一格、两格。
- T 优先横踢，不能把横踢和地踢合成一次斜向踢。
- I/T 地踢后再次成功旋转会改变锁定行为。街机资料描述为锁定延迟永久归零，但该帧仍有横移与重力处理机会。
- T 存在极特殊的第二次地踢可能性，需要保留状态，而不能简单统一成所有块只允许一次地踢。

来源：[ARS 规则及地踢特例](https://tetris.wiki/Arika_Rotation_System)、[Cambridge arika_ti.lua L13–106](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/rulesets/arika_ti.lua#L13-L106)。

**三个实现存在实质差异。**

| 实现 | I 横踢顺序 | T 地踢与后续锁定 |
|---|---|---|
| Aotaka | 右一、右二、左一 | T 地踢分支没有显式接地及次数判断，后续旋转设置强制锁定 |
| Cambridge | 右一、右二、左一 | 地踢需要接地且计数为零，后续使用多阶段计数 |
| NullpoMino ClassicPlus | 左一、右一、右二 | 上踢由 `allowUpward` 控制，具体限制依赖外层规则配置 |

源码定位：

- [Aotaka rotation.rs L62–103](../../../crates/games/tgm/src/motion/rotation.rs#L62)
- [Aotaka motion.rs L359–372](../../../crates/games/tgm/src/motion.rs#L359)
- [NullpoMino ClassicPlusWallkick.java L45–105](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/game/subsystem/wallkick/ClassicPlusWallkick.java#L45-L105)

初始实现建议优先采用街机资料与 Cambridge、Aotaka 相互印证的 I 横踢顺序。NullpoMino 的差异可用于构造鉴别局面。

### 2.3 WORLD / Arika SRS

JLSTZ 的基础踢墙可按通用 SRS 处理。I 必须使用独立的有向旋转表，不能通过简单反转顺时针表生成逆时针表。

以下坐标采用右正、上正，省略每行共同的原地尝试 `(0,0)`。

| 旋转 | 第 2 次 | 第 3 次 | 第 4 次 | 第 5 次 |
|---|---|---|---|---|
| 0→R | −2,0 | +1,0 | +1,+2 | −2,−1 |
| 0→L | +2,0 | −1,0 | −1,+2 | +2,−1 |
| R→2 | −1,0 | +2,0 | −1,+2 | +2,−1 |
| R→0 | +2,0 | −1,0 | +2,+1 | −1,−2 |
| 2→L | +2,0 | −1,0 | +2,+1 | −1,−1 |
| 2→R | −2,0 | +1,0 | −2,+1 | +1,−1 |
| L→0 | −2,0 | +1,0 | −2,+1 | +1,−2 |
| L→2 | +1,0 | −2,0 | +1,+2 | −2,−1 |

现有 Aotaka 表与 Cambridge 对应的八组 90° 旋转一致，坐标轴方向不同。

来源：[Arika SRS](https://tetris.wiki/SRS#Arika_SRS)、[Cambridge standard_ti.lua L144–216](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/rulesets/standard_ti.lua#L144-L216)、[Aotaka WORLD_I](../../../crates/games/tgm/src/motion/rotation.rs#L7)。

WORLD 锁定以 **10 次横移、8 次旋转**作为初始参考，但触发条件需要进一步区分。

- Cambridge 在移动完成后检查是否接地，旋转向上踢或旋转完成后接地都会影响计数。
- Aotaka 主要检查动作前 `grounded > 0`。
- 街机资料记录了利用未接地上踢延缓锁定的特殊情况，说明这里不能简单统计所有成功旋转。

来源：[Cambridge WORLD 锁定](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/rulesets/standard_ti.lua#L218-L253)、[TGM3 已知特例](https://tetris.wiki/List_of_TGM_series_bugs#Terror-Instinct)、[Aotaka reset](../../../crates/games/tgm/src/motion.rs#L336)。

---

## 三、20G、出生和逐帧输入

这是新引擎最需要独立处理的部分。

### 3.1 出生与发块

街机资料和现有实现共同支持以下初始约定。

- 棋盘宽 10，显示 20 行，额外保留第 21 行。
- 超出第 21 行的落锁格存在裁剪行为。
- 预览三块，另有 Hold。
- Ti 采用 35 格随机池、四块历史、最多六次抽取。
- 首块排除 S、Z、O。
- 初始池中七种块各五份，抽取过程中用长期未出现的块回填。
- 空 Hold 要额外消费一个预览，已有 Hold 交换不额外消费预览。

现有实现对极少见的随机池回填异常做了简化。Cambridge 则维护 drought 直方图，并尝试复现历史异常。

来源：[TGM Randomizer](https://tetris.wiki/TGM_randomizer)、[Cambridge 随机器](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/randomizers/history_6rolls_35bag.lua#L37-L74)、[Aotaka supply.rs](../../../crates/games/tgm/src/supply.rs#L30)。

建议将供给分成两种实现。

- 离线模拟使用可复现的 Ti 随机池。
- Windows 模式只消费确认过的当前块、Hold 和三个预览。

随机池精确复现不应成为第一版逐帧执行的前置条件。

### 3.2 IRS / IHS / DAS

| 机制 | 初始规则 | 必须保留的状态 |
|---|---|---|
| IRS | 出生前按住旋转键，使新块以旋转姿态出生 | 上一帧按钮、当前按钮、出生旋转请求 |
| IHS | 出生前按住 Hold，出生时执行交换 | Hold 内容、本手是否已用、队列消费数 |
| DAS | 长按方向后自动移动，等待期可能用于蓄力 | 方向、蓄力计数、重复相位 |
| ARR | DAS 完成后的连续移动间隔 | 相邻自动移动的逻辑帧差 |
| 20G | 单帧最多下降 20 格 | 出生姿态、重力余数、接地状态、下降距离 |

日本顶尖玩家 hebo-MAI 的 SHIRASE 实战记录提供了一条非常关键的操作证据。

**需要翻转 180° 时，可以先用 A 做 IRS，再于下一帧按 C。** 过早同时锁定可能只完成一次 90° 旋转。

这说明 A/C 独立边沿值得优先支持。当前 Aotaka 按键模式对 Ti 强制采用单个同方向旋转绑定，无法完整覆盖这一技巧。

来源：[hebo-MAI 日文 SHIRASE 实战笔记](https://gist.github.com/hebo-MAI/04cef2784552fb7ce084afcc58370def)、[Aotaka controls.rs L53–95](../../../crates/games/tgm/src/controls.rs#L53)。

### 3.3 同帧操作顺序

目前三个参考系统给出的行为不完全一致。

| 环节 | Aotaka | Cambridge | NullpoMino |
|---|---|---|---|
| 出生前旋转 | 直接尝试目标姿态 | 默认 IRS 不踢墙 | 可配置 IRS 踢墙 |
| 活动帧旋转和横移 | 两种规则均先旋转 | CLASSIC 默认先旋转，WORLD 默认先横移，可配置 | 主要流程先旋转再横移 |
| 出生首帧 | 先应用一次重力 | 建块与出生下降分开处理 | `moveFirstFrame` 等选项影响行为 |
| DAS 跨等待期 | 按键模式主动先松键 | 支持持续蓄力及方向优先设置 | 锁定闪烁、消行等阶段分别配置 |
| 活动期 Hold | Ti 路径主要建模预输入 | 支持活动期交换 | 支持活动期交换及交换后的 IRS |

源码：

- [Cambridge ruleset.lua L221–305](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/rulesets/ruleset.lua#L221-L305)
- [Cambridge gamemode.lua L623–645](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/gamemode.lua#L623-L645)
- [Cambridge IHS 与出生](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/gamemode.lua#L725-L826)
- [NullpoMino GameEngine.java L2190–2399](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/game/play/GameEngine.java#L2190-L2399)
- [Aotaka spawn 和 step](../../../crates/games/tgm/src/motion.rs#L256)

建议第一版明确区分以下阶段。

```text
Ready
  → ARE / LineClear / LineARE
  → IHS
  → Spawn + IRS
  → SpawnCollision
  → Active
  → Lock
  → Clear / Grade / Level / Garbage
  → 下一次 ARE 或 Roll
```

`Active` 内部的旋转、横移、下降、重力和锁定执行顺序由规则配置决定。出生帧是否允许横移、是否收取第一帧锁定时间，应独立校准。

特别需要避免在每次 ARE 开始时强制清空方向蓄力。当前 Aotaka 按键模型采用这种保守处理，适合生成部分可靠路径，但不足以表达全部街机操作。

---

## 四、MASTER 与 SHIRASE 时序

以下统一采用社区整理的**玩家可观察帧数**。DAS 包含初次按键帧，ARE 已考虑部分内部处理时间。

不能直接复制 NullpoMino 的内部常量。例如 MASTER 初始 ARE 为 23、Lock 为 31、DAS 为 15，在其内部状态机中另有其他计时处理。Aotaka 对应的观察值为 27、30、16。

### 4.1 MASTER

MASTER 应维护两个独立等级。

- `level` 为实际游戏进度，最高 999。
- `speed_level` 为速度等级，完成获得 COOL 的区段后额外增加 100。

重力在速度等级 0 时为 4/256 G，200 时回落至 4/256 G，251 达到 1G，400 达到 5G，500 进入 20G。因此表现优秀时可能在实际等级 300 左右就进入 20G。

| 速度等级 | ARE | 消行 ARE | DAS | Lock | 消行动画 |
|---|---:|---:|---:|---:|---:|
| 0–499 | 27 | 27 | 16 | 30 | 40 |
| 500–599 | 27 | 27 | 10 | 30 | 25 |
| 600–699 | 27 | 18 | 10 | 30 | 16 |
| 700–799 | 18 | 14 | 10 | 30 | 12 |
| 800–899 | 14 | 8 | 10 | 30 | 6 |
| 900–999 | 14 | 8 | 8 | 17 | 6 |
| 1000–1099 | 8 | 8 | 8 | 17 | 6 |
| 1100–1199 | 7 | 7 | 8 | 15 | 6 |
| 1200+ | 6 | 6 | 8 | 15 | 6 |

普通局达到 500 时超过 7 分钟会触发限时结束。升段考试存在例外。达到 15 分钟后，街机资料记录会切换到 SHIRASE 600–1099 的速度。

来源：[TGM3 MASTER](https://tetris.wiki/TGM3#Master)、[Aotaka 重力及延迟表](../../../crates/games/tgm/src/ti.rs#L216)、[NullpoMino GradeMania3Mode.java L53–89](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/game/subsystem/mode/GradeMania3Mode.java#L53-L89)。

### 4.2 SHIRASE

全程 20G。

| 实际等级 | ARE | 消行 ARE | DAS | Lock | 消行动画 |
|---|---:|---:|---:|---:|---:|
| 0–99 | 12 | 8 | 10 | 18 | 6 |
| 100–199 | 12 | 7 | 8 | 18 | 5 |
| 200–299 | 12 | 6 | 8 | 17 | 4 |
| 300–499 | 6 | 6 | 8 | 15 | 4 |
| 500–599 | 6 | 5 | 6 | 13 | 3 |
| 600–1099 | 6 | 5 | 6 | 12 | 3 |
| 1100–1199 | 6 | 5 | 6 | 10 | 3 |
| 1200–1299 | 6 | 5 | 6 | **8** | 3 |
| 1300 BIG | 6 | 6 | 6 | 15 | 6 |

| 限时检查 | CLASSIC | WORLD |
|---|---:|---:|
| 500 | 2:28 | 3:03 |
| 1000 | 4:56 | 6:06 |

1200 段只有 8 帧锁定时间。按 60 Hz 换算约为 133 毫秒，而且其中还要容纳输入采样和移动。搜索模块需要提前利用可见预览规划下一块。

来源：[TGM3 SHIRASE](https://tetris.wiki/TGM3#Shirase)、[Cambridge survival_a3.lua L56–119](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/survival_a3.lua#L56-L119)、[Aotaka timing.rs](../../../crates/games/tgm/src/timing.rs#L26)。

### 4.3 SHIRASE 垃圾行

500–999 级复制当前底行向上顶升。

| 区段 | 上涨阈值 |
|---|---:|
| 500–599 | 20 |
| 600–699 | 18 |
| 700–799 | 10 |
| 800–899 | 9 |
| 900–999 | 8 |

街机社区资料描述为每次出生加一，每消一行减一，下限为零，跨区段保留计数，在 ARE 内达到阈值时复制底行并清零。

这里发现了明确的实现分歧。

| 实现 | 计数方式 |
|---|---|
| Aotaka | 在本手落锁后计算 `max(0, counter + 1 - lines)` |
| Cambridge | 无消行落锁加一，有消行时直接减去消行数 |
| NullpoMino | 出生阶段加一并检查上涨，消行阶段另行扣减 |

例如计数为 19、当前阈值为 20、下一手恰好消一行，三者可能产生不同的上涨时机或计数结果。

来源：[街机上涨规则](https://tetris.wiki/TGM3#Rising_garbage)、[Cambridge L156–219](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/survival_a3.lua#L156-L219)、[NullpoMino SpeedMania2Mode.java L684–697](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/game/subsystem/mode/SpeedMania2Mode.java#L684-L697)、[Aotaka position.rs L536–579](../../../crates/games/tgm/src/position.rs#L536)。

建议把 `PieceEntered`、`LinesCleared` 和 `GarbageRaised` 分成三个独立事件。

---

## 五、评级裁判

### 5.1 两模式共用进度规则

自然出块通常增加一级，在 `x99` 停止自然增长。MASTER 另有 998 停止条件。

| 消行数 | 额外等级 |
|---|---:|
| 1 | 1 |
| 2 | 2 |
| 3 | 4 |
| 4 | 6 |

需要记录锁定前等级、消行后的等级、下一块出生后的等级。三者影响评级倍率、COOL、限时和速度切换。

### 5.2 MASTER 内部等级

MASTER 最终评级由内部等级映射、区段 COOL、片尾积分共同决定。

内部积分初始参考公式为：

\[
GP=\lceil Base\times Combo\rceil
\times(1+\lfloor Level/250\rfloor)
\]

达到 100 升一级，多余积分清零。未维持连击时，还有随内部等级变化的积分衰减。

这里存在两个关键差异。

- Aotaka 采用消行完成后的等级计算 250 倍率。
- NullpoMino 在更新消行等级前计算倍率，并对乘积进行整数截断。Cambridge 使用向上取整。

因此 249、499、749 附近和含非整数连击倍率的局面要单独校准。

来源：[街机评级资料](https://tetris.wiki/TGM3#Internal_grade_system)、[中文段位认定系统](https://tetris.huijiwiki.com/wiki/段位认定系统)、[Aotaka ti.rs L90–138](../../../crates/games/tgm/src/ti.rs#L90)、[NullpoMino L1258–1274](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/game/subsystem/mode/GradeMania3Mode.java#L1258-L1274)。

### 5.3 MASTER COOL / REGRET

| 区段 | 到达 x70 的 COOL 基准 | 完成区段的 REGRET 界限 |
|---|---:|---:|
| 000 | 52 秒 | 90 秒 |
| 100 | 52 秒 | 75 秒 |
| 200 | 49 秒 | 75 秒 |
| 300 | 45 秒 | 68 秒 |
| 400 | 45 秒 | 60 秒 |
| 500 | 42 秒 | 60 秒 |
| 600 | 42 秒 | 50 秒 |
| 700 | 38 秒 | 50 秒 |
| 800 | 38 秒 | 50 秒 |
| 900 | 无 | 50 秒 |

关键规则：

- COOL 在 x70 附近判定，通常随后显示，完成整个区段才获得评级及速度收益。
- 连续 COOL 还受前段 x70 时间加 2 秒限制。
- REGRET 扣除内部等级映射收益，有重复扣减保护。
- 同段 COOL 和 REGRET 可以同时出现。

**前段过快可能损害后段 COOL。** MASTER 策略模块需要获得当前允许的到达时间范围，单纯最小化耗时会遗漏这一目标。

现有实现和参考引擎对等号、上一段没有 COOL 后是否继续受相对时间约束存在分歧。

- Cambridge 使用严格小于绝对界限，并比较上一段时间。
- NullpoMino 使用小于等于，且仅在上一段取得 COOL 时继续比较。
- Aotaka 与后者接近，并区分消行跨越 x70 和自然出生跨越 x70。

来源：[Cambridge L200–255](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/marathon_a3.lua#L200-L255)、[NullpoMino L643–655](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/mu/nu/nullpo/game/subsystem/mode/GradeMania3Mode.java#L643-L655)、[Aotaka ti_master](../../../crates/games/tgm/src/ti.rs#L161)。

### 5.4 MASTER 片尾与 GM

街机资料给出的全隐片尾进入条件包括九个 COOL、内部等级至少 27，以及登录玩家账户。

| 片尾事件 | 渐隐 | 全隐 |
|---|---:|---:|
| 单消 | 0.04 | 0.10 |
| 双消 | 0.08 | 0.20 |
| 三消 | 0.12 | 0.30 |
| 四消 | 0.26 | 1.00 |
| 生还奖励 | 0.50 | 1.60 |

推荐使用整数百分之一段存储片尾积分。

Cambridge、NullpoMino 和 Aotaka 都使用约 3238 帧的片尾长度，但 Cambridge 另有进入片尾的过渡计时。具体起止帧还需确认。

GM 必须区分以下结果：

1. 本局理论评级。
2. 本局实际显示评级。
3. 是否具备考试资格。
4. 是否正在参加考试及通过考试。
5. 账户已认定等级。

英文资料的升段资格算法为最近七局中第 2、3、4 高成绩的平均值向下取整。GM 另有 MM 资格、历史成绩和片尾生还要求。

目前尚未确认 Steam EXTRA 的账户持久化、考试触发及游客局行为是否与街机完全一致。第一版应允许外部传入账户和考试状态，并把未知状态显式保留。

来源：[TGM3 片尾与考试](https://tetris.wiki/TGM3#Staff_roll_grading_system)、[Aotaka TiGrade](../../../crates/games/tgm/src/ti.rs#L45)、[Cambridge 片尾判定](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/marathon_a3.lua#L350-L381)。

### 5.5 SHIRASE 评级

SHIRASE 裁判更简单。

- 每完成一个百级区段获得一级，最高 S13。
- 前两段超过 60 秒、其余段超过 50 秒会产生 REGRET，每次扣一级。
- 1000 后出现单色方块。
- 1300 进入 2×2 单元的 BIG 片尾。
- 达到 S13 与片尾生还是两个独立结果。

日本玩家实战记录还明确区分了片尾生还和窒息对应的最终成绩标识。

来源：[hebo-MAI 实战记录](https://gist.github.com/hebo-MAI/04cef2784552fb7ce084afcc58370def)、[TGM3 SHIRASE](https://tetris.wiki/TGM3#Shirase)。

---

## 六、Windows 校准局面清单

建议按以下优先级安排后续验证。以下均为测试设计，本轮没有实际运行。

| 优先级 | 局面 | 需要观察的结果 |
|---|---|---|
| P0 | 空场 O，分别在 ARE 各帧开始长按左 | 首次移动帧、DAS、ARR、出生首帧移动 |
| P0 | 长按方向跨越无消行和有消行落锁 | 蓄力是否保留，哪些等待阶段可蓄力 |
| P0 | 20G 空场 O，全程中立 | 出生、第一次接地、自然锁定的帧差 |
| P0 | A 做 IRS，下一帧按 C | 是否连续完成两个同方向 90° |
| P0 | 同帧旋转和横移，设置单格台阶 | CLASSIC 与 WORLD 的先后顺序 |
| P0 | 空 Hold、已有 Hold、IHS 加 IRS | 实际出块、消费预览数及旋转作用对象 |
| P0 | 连续按键和隔帧按键，在不同刷新率下比较 | 输入过滤、重复采样、处理减速 |
| P1 | J/L/T 目标姿态同时碰到中心和侧面 | 中心列碰撞检查顺序 |
| P1 | 竖 I 左右踢均合法 | Ti 横踢优先级 |
| P1 | 横 I 接地后旋转，再旋转并横移 | 地踢后强制锁定时点 |
| P1 | T 凹槽，横踢及地踢均可能 | 横踢优先、二次地踢 |
| P1 | WORLD I 镜像井 | Arika 专用 I 踢墙 |
| P1 | WORLD 第 9/10 次横移及第 7/8 次旋转 | 重置上限、离地和落地计数 |
| P1 | 顶部第 19–22 行带障碍，IRS 可救场 | 出生碰撞、上方裁剪和判负顺序 |
| P2 | SHIRASE 计数 19/20 时单消 | 上涨发生在出生、锁定还是 ARE |
| P2 | SHIRASE 599→600、699→700、999→1000 | 阈值切换与计数继承 |
| P2 | MASTER 68/69 跨越 70 | COOL 采样帧 |
| P2 | MASTER 249/499/749 消行 | 内部评级倍率结算时点 |
| P2 | 各限时界限前后各一帧 | 等号、过关及停表时点 |
| P2 | 999/1300 进入片尾 | 清场、过渡、片尾第一帧和最后一帧 |

校准记录至少需要保存游戏版本、输入设备、控制设置、显示刷新率、逻辑帧观测、单调时间戳、按钮状态和完整四格坐标。

只记录操作指令发出的时间，无法证明游戏实际接受了那些操作。

---

## 七、建议的最小模拟器接口

以下是供总控会话整合的接口建议，不涉及当前仓库修改。

### 7.1 状态

```rust
struct TiState {
    rules: RuleProfile,
    phase: Phase,

    field: Field,
    active: Option<ActivePiece>,
    hold: Option<Piece>,
    hold_used: bool,
    preview: [Piece; 3],

    input: InputState,
    clock: ClockState,
    judge: JudgeState,
}
```

`ActivePiece` 至少保留：

```rust
struct ActivePiece {
    piece: Piece,
    rotation: Rotation,
    x: i16,
    y: i16,

    gravity_fraction: u32,
    grounded: bool,
    lock_frames: u16,

    move_resets: u8,
    rotation_resets: u8,
    floor_kicks: u8,
    force_lock: bool,
}
```

建议不要直接复用共享引擎已有的 `Pose`、`Board`、`Action` 类型。独立模型需要表达顶部越界、出生碰撞、分阶段锁定、BIG 单元和同帧输入边沿。

### 7.2 输入与推进

```rust
struct Buttons {
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    a: bool,
    b: bool,
    c: bool,
    d: bool,
}

fn step(
    state: &mut TiState,
    buttons: Buttons,
    supply: &mut dyn PieceSupply,
) -> FrameEvents;
```

一次 `step` 推进一个游戏逻辑帧。由模拟器内部根据前一帧按钮计算边沿、DAS、IRS 和 IHS。

模拟器对外提供以下最小能力。

| 接口 | 用途 |
|---|---|
| `step()` | 推进一帧，生成本帧事件 |
| `snapshot()` | 保存可完整恢复的状态 |
| `restore()` | 确定性恢复搜索或回放节点 |
| `observe()` | 输出玩家能够观察到的内容 |
| `replay()` | 从已知状态复演按钮序列 |
| `grade_status()` | 输出当前评级、考试状态及期限 |
| `compare()` | 比较模拟状态与实际观测，返回差异 |

### 7.3 裁判事件

```rust
enum Event {
    PieceEntered,
    HoldSwapped,
    Rotated,
    Shifted,
    Landed,
    Locked,
    LinesCleared,
    LevelChanged,
    SpeedChanged,
    GarbageRaised,
    SectionCool,
    SectionRegret,
    Torikan,
    RollStarted,
    RollFinished,
    TopOut,
}
```

实际实现时每类事件应携带帧号和对应变化量。例如 `Rotated` 包含旋转方向、原始姿态、踢墙序号和最终姿态。

这种记录能够直接回答某次操作失败究竟发生在哪个阶段。

---

## 八、对其他模块的接口需求

| 模块 | 需要提供或消费的信息 |
|---|---|
| Windows 观测 | 逻辑帧候选、采样时间、游戏版本、模式、规则、四格坐标、预览、Hold、等级、时钟、观测置信度 |
| 输入执行 | 每帧完整按钮状态、独立 A/C、计划目标帧、实际发送时间、过期标识 |
| 搜索 | 从任意活动帧开始规划，返回可逐帧复演的按钮序列及目标锁定帧 |
| 策略评价 | 当前速度等级、可用锁定时间、上涨阈值、COOL 时间范围、评级目标 |
| 供给 | 独立模拟随机器和外部可见队列两种实现 |
| 回放 | 保存初始状态、规则版本、逐帧输入、事件及观测差异 |
| 校准 | 支持按游戏版本、设备及设置选择参数，并记录参数证据来源 |

搜索模块尤其需要接受**活动中的状态**。20G 下如果观察到的块已经接地并消耗了三帧锁定时间，从标准出生状态重新搜索会高估实际可达范围。

全隐片尾也需要单独处理。内部盘面可由确认过的落锁事件累积，但发生未确认输入后，应将盘面标记为不确定，不能继续无条件当作真实局面。

---

## 九、现有工程中值得保留的资产

以下测试适合作为独立引擎的初始回归样例来源。

| 文件 | 可复用内容 |
|---|---|
| [tgm_motion.rs](../../../tests/tgm_motion.rs) | 20G、预旋救场、DAS、ARS 地踢、WORLD 重置 |
| [tgm_controls.rs](../../../tests/tgm_controls.rs) | 按钮边沿、漏帧、预输入及执行恢复 |
| [tgm_ti.rs](../../../tests/tgm_ti.rs) | COOL、REGRET、内部积分、考试和全隐片尾 |
| [tgm_shirase.rs](../../../tests/tgm_shirase.rs) | 限时、上涨、顶部裁剪和 BIG |
| [tgm-steam.md](../../../docs/tgm-steam.md) | 既有证据、假设和实验边界 |

这些样例能够检查新旧模型是否出现行为变化。涉及尚未确认的街机和移植版差异时，应保留对应的证据标记，避免把原实现的假设固化成实机标准。

## 最终建议

独立引擎第一阶段的验收顺序建议为：

1. **逐帧物理正确性**，覆盖 CLASSIC、WORLD、出生、DAS、锁定和 Hold。
2. **可复演性**，任意状态加按钮序列能够确定性重建每一帧。
3. **Windows 校准**，优先处理输入响应、20G 首帧、同帧操作顺序。
4. **模式裁判**，完成 MASTER、SHIRASE 的计时、评级、垃圾行和片尾。
5. 再接入搜索和策略优化。

本轮最有价值的新增发现是 A/C 独立旋转边沿、WORLD 同帧操作顺序、地踢后锁定阶段，以及三个参考实现之间的 SHIRASE 上涨差异。这四项都可能直接导致搜索预测正确而实机落点错误。
