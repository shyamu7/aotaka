# 多规则平台的接口、来源与验证

2026-12-29，平台分支 `feat/platform-core` 从 `1ca8150` 开始。本次整合将三个仍在使用的实现置于同一工作区。策略、权重和研究条件沿用各自的来源，未开启新一轮强度调优。使用入口见 [README](../README.md)。

## 运行边界

依赖从命令行、网页到游戏模块，再到共享能力。三个游戏 crate 之间没有依赖。变更某一方向时优先在该游戏内部完成。共享前先找出第二个真实消费者，逐项比较规则和可见信息。

| 位置 | 负责的内容 | 调用边界 |
|---|---|---|
| [core](../crates/core/src/lib.rs) | 按列棋盘、块、落点、碰撞、消行、SRS 几何与踢墙表、基础攻击表类型、随机流 | 具体攻击数值、时钟、旋消判定和策略留在游戏内 |
| [engine](../crates/engine/src/lib.rs) | 决策接口、束搜索、可见预览与 Hold、地形特征 | 通过关联类型保留每套规则的操作和计时语义 |
| [protocol-tbp](../crates/protocol-tbp/src/lib.rs) | 协议单元格坐标与方向转换、外部进程通信 | 不判断某一游戏能否走到该位置。接收方按本游戏路径和旋消分类再验证 |
| [Jstris](../crates/games/jstris/src/lib.rs) | 毫秒时钟、移动、攻防策略、双人裁判、TMR、TBP 和 Worker | [可见输入](../crates/games/jstris/src/decision.rs)内没有发块和洞位随机流。基础束搜索、实验策略与贪心对照互相独立 |
| [TETR.IO S2](../crates/games/tetrio/src/lib.rs) | 60 Hz 移动、攻击、相消、在途动作、对手估计与战术搜索 | [对战](../crates/games/tetrio/src/battle.rs)根据出生时快照规划，按实际锁定时刻结算。[记录](../crates/games/tetrio/src/record.rs)负责校验、换招与路线诊断 |
| [TGM](../crates/games/tgm/src/lib.rs) | 各模式的入场、重力、按键、等级、回退和双人规则 | [单人](../crates/games/tgm/src/trace.rs)与 [SHIRANUI](../crates/games/tgm/src/shiranui/replay.rs)都用逐帧路径重建。供给与回放写入器在决策之外 |
| [命令行](../src/main.rs)和[公共导出](../src/lib.rs) | 选择游戏、参数分发、文件读写和命令结果 | 根包提供原生程序与跨游戏集成测试，浏览器构建只选 Jstris 的 cdylib |
| [本地服务](../tools/lab/README.md)与[前端](../web/README.md) | 引擎身份、白名单配置、录制与导入、帧、基准报告和展示 | 浏览器不直接启动外部程序，也不依据搜索评分重新结算 |

参考了 Attax 的[共享核心设计](https://github.com/souta-lab/attax/blob/de66bf56210cddbf2a51638b676e63d474ecd814/docs/UNIFIED-CORE.md)和[对战控制器](https://github.com/souta-lab/attax/blob/de66bf56210cddbf2a51638b676e63d474ecd814/src/versus/controller.ts)。这里采用统一调用边界，保留三套裁判。S2 的锁定时间、Jstris 的落块时刻以及 TGM 的重力和入场在不同单位下推进，不做跨游戏分数或耗时排名。

## Jstris 和 S2 的共用部分

- [可见供块](../crates/engine/src/preview.rs)只接收当前块、可见队列和 Hold。空 Hold 额外消耗一块。是否跳过同块交换以及换块耗时仍由游戏决定。
- [束搜索](../crates/engine/src/beam.rs)管理宽深、父层和下一层缓冲区。只有完整的下一层才会替换父层。Jstris 按排名去重，最后一层直接保留最佳动作，深层无解可退回已有选择。S2 在稳定排序后保留特定战术分支，超时退回上个完整层，确认无解时返回空。两者不共用节点和缓存。
- [地形特征](../crates/engine/src/features.rs)计算列高、洞、起伏和井深。Jstris 在计算起伏时跳过井列，S2 计算所有相邻列。权重和奖励分别在 [Jstris 评价](../crates/games/jstris/src/search/evaluation.rs)和 [S2 评价](../crates/games/tetrio/src/planner/evaluation.rs)。
- [Jstris 推演](../crates/games/jstris/src/search/simulation.rs)跟踪抵消、应涨行和相对高度，不猜洞位。[S2 推演](../crates/games/tetrio/src/planner/simulation.rs)按帧推进，调用本地裁判的结算，再用公开信息投影上涨。TGM 保留独立的逐帧搜索。

### 更换规则

规则预设在编译时选择。修改下表对应入口后重新构建。更换基础数值不需要修改搜索循环。改变规则语义时还要核对策略假设、路径可达性和旧回放的适用版本。

| 规则 | Jstris | TETR.IO S2 |
|---|---|---|
| [基础攻击表](../crates/core/src/attack.rs) | [JSTRIS](../crates/games/jstris/src/rules/attack.rs) 处理连击、B2B、全消替代 | [S2](../crates/games/tetrio/src/attack.rs) 处理蓄力、释放、倍率和分包 |
| [旋转预设](../crates/core/src/srs.rs) | [ROTATION](../crates/games/jstris/src/moves.rs) 共用于首步、回放和后续层 | [ROTATION](../crates/games/tetrio/src/kicks.rs) 共用于计时与非计时路径 |

旋转预设适用于 SRS 轴心，四分之一转有五个按优先级排列的测试，首项为原位。半转偏移可以为空，按键许可仍由游戏控制。新轴心、重力或锁定机制需要相应的移动实现。

## 扩展方式

1. 在对应游戏实现 `Bot<R>`。决策只能消费 `Observation` 和本次预算。完整棋盘以外的隐藏队列、真实未来垃圾和对手未完成的计划都留在裁判侧。固定宽深与真实截止时间分别配置。
2. 返回 `Decision`，包括可执行路径、诊断和规则专属分析。Jstris 的首字母表示是否 Hold，S2 的路径还包含逐帧移动，TGM 保存入场和每帧按键。规则裁判执行并计算实际结果。
3. Jstris 可用 [Match::new、step、snapshot、finish](../crates/games/jstris/src/arena/controller.rs)驱动两个独立策略。两条路径都合法后才提交同一时刻的锁定，随后互发攻击。普通 [Match::replay](../crates/games/jstris/src/arena/replay.rs)没有策略实例。观战页从同一裁判取帧。
4. S2 可用 `battle::play_with` 替换决策器，或用 `record::verify` 取得已核验的记录。只有显式 `probe` 与 `fork` 重新选招。记录里的诊断按席位和手数对应，不能用数组索引将出生顺序当作锁定顺序。
5. TGM 通过 [Config::split](../crates/games/tgm/src/bot.rs)分离策略和资源预算。按键纠错继续使用已观测的动作前缀。SHIRANUI 的交换供给前后各一场 BO3，导出复盘帧时复用已核验的两席结算，不显示未赶上局末的落块。
6. 要让配置进入研究台，编辑 [profiles/local.json](../profiles/local.json)，用 [配置映射](../tools/lab/profiles.py)已有的命令组合。新增命令需明确识别、验证和导出逻辑。浏览器只能提交游戏、配置键与整数种子。

## 整合清单

冻结前审计了 16 个工作树，其中 14 个有未提交内容。下表的变化数是冻结时的 `git status --porcelain -uall` 行数。比较范围包括已跟踪与未跟踪源码。只凭分支提交号不能恢复三份有效实现。

| 原工作树 | HEAD | 变化数 | 采用方式 |
|---|---|---:|---|
| tetrisbot | 1ca8150 | 0 | 主分支基线，保留当前项目约定 |
| jstris-vs | 2b0b562 | 83 | Jstris 主来源，含分数 PPS、半转策略、攻防复盘和对手计时 |
| tetrio-s2-vs | 2b0b562 | 66 | S2 主来源，含帧时钟、策略选择、全旋、外部对手和回放分支 |
| tgm-steam | 2b0b562 | 51 | TGM 主来源，含按键校准、纠错、追踪和 SHIRANUI |
| jstris-tspin | 2b0b562 | 57 | 保留可独立使用的并行 Worker、旋消图例和玩家样本分析，搜索沿用 jstris-vs |
| jstris-vs-viewer | 2b0b562 | 45 | 新版观战和逐步复盘已覆盖旧页 |
| tetrio-s2 | 51dbe4b | 11 | 较早的规则模型，使用 S2 主来源的裁判和测试 |
| s2-pps-view | 2b0b562 | 18 | 采用带均速、相位和逐帧验证的新实现 |
| s2-tactics | 51dbe4b | 72 | 战术路线、对比和分段实验以当前 S2 版本为准 |
| tgm-trace | 2b0b562 | 25 | 采用含后续按键和回退处理的 tgm-steam 记录器 |
| tgm-shiranui | 2b0b562 | 21 | 采用 tgm-steam 的配对、计时与验算 |
| engine | 51dbe4b | 46 | 沿用后续版本的搜索、NNUE、诊断和时间预算 |
| integration | 51dbe4b | 62 | 旧双规则单库试验归档，不沿用旧目录及 M15 发布说明 |
| dual-bot-plan | 2b0b562 | 1 | 旧研究分工归档，当前入口以本文和三个方向的进度为准 |
| duel-ren | 2b0b562 | 0 | 没有独立源码增量，保留实验记录 |
| research-priorities | 1ca8150 | 1 | 仅项目协作约定。主分支随后单独更新到 `ee45bde`，本次代码未修改该文件 |

本机的 `artifacts/frozen/source/<工作树>/` 有 1,708 份源码和资料，共 12,659,514 字节。`artifacts/frozen/assets/<工作树>/` 有 60,261 个实验和工具文件，合计 25,591,857,560 字节，含 15,533 份 TMR。按逻辑文件大小计算。使用独立副本、清单和逐文件 SHA-256 复核，跳过链接、可重建缓存及本地工具链。原工作树的实验目录未迁移或清理。

三份独立引擎保存在 `artifacts/baselines/`。各阶段源码在 `artifacts/stages/`。备份仅在这台机器的任务工作树中，未纳入 Git。回收此工作树前应先为这些资料安排持久存放位置。用 [checkpoint.py](../tools/checkpoint.py) 的 `verify` 子命令检查清单，恢复时从 `data/` 复制到新的隔离目录，原树和新修改都不要覆盖。

## 保留的历史能力与精简

- Jstris 的 TMR v1、v2、v3 分别承载默认时钟与相位、整数周期、分数或异速时钟。v4 显式记录每席半转权限。按头部和动作复验既有录像，默认生成器仍只使用 90°，路径解码器可以检查半转。
- S2 v1 的下落轨迹用于复核旧数据，新录制走 v2。仅在读取旧记录时选旧时钟。TGM 分开识别单人和配对 JSONL，以校验按键和未完成动作。
- 根级 Rust 导出服务于现有示例和外部 TBP 调用方。Jstris 专项观战页保留旋转分解和外部对手，S2 专项页保留同盘换招与离线 HTML。浏览器 Worker 支持访客观战。研究台提供共同的复盘、配置和对比功能。
- 用配对工具取代旧 M2 的 200 局打印测试，将 S2 批量计时移入独立 bench。保留逐格参考、合法动作、同步结算、搜索选择、协议互通与损坏回放检查。修正跨游戏测试中「解码器永远拒绝半转」的旧假设。
- 研究文档与原始指纹保留当时的版本和实验结论。历史命令中 `src/arena.rs` 等 Jstris 路径现在位于 `crates/games/jstris/src/`，S2 和 TGM 分别位于各自的 `crates/games/<游戏>/src/`。根命令的 `--lib` 需要加上游戏包名。

## 复验与研究恢复点

固定对照使用原生 release、单线程、相同可见信息、无真实截止时间。三份原始引擎和整合引擎均通过 [固定轨迹检查](../benchmarks/regression/README.md)。六份历史样本逐一复验，修改后的六份副本均被拒绝。六条新录制的确定性内容指纹分别一致。下列每项是同机器五次固定任务的墙钟中位数，包含启动和写文件，单位为毫秒。

| 任务顺序 | 整合前 | 整合后 |
|---|---:|---:|
| Jstris 两组供给 | 32.495 / 13.909 | 31.906 / 13.687 |
| S2 交换座位 | 33.900 / 33.799 | 35.684 / 34.032 |
| TGM 单人 / 对战 | 8.425 / 32.528 | 8.245 / 32.025 |

来源为本机 `artifacts/validation/legacy-5.json` 与 `artifacts/benchmarks/regression/20261229T114922-308732Z.json`，整合引擎 SHA-256 前缀为 `7c5a81af7233`。样本量只适合发现明显偏差，不能据此判断策略强弱、单步截止时间表现或稳定的性能差异。

| 方向 | 已保留的进度与继续条件 |
|---|---|
| [Jstris](jstris-progress.md) | 受压时的 I 与 Hold、独立对手时钟和路径复查。继续前核对外部程序与时间预算，保留默认对照 |
| [S2](tetrio-s2-progress.md) | 保留 I48 的同盘分歧和保留 T 的负面结果。恢复研究时先复查无消行搭建的候选与可见信息 |
| [TGM](tgm-steam.md) | 保留合成校准、逐帧输入与 Steam 规则假设。实际设备的按钮采样与官方评级仍需独立证据 |

后续从稳定主线分别开研究分支。每轮记录规则、代码与引擎指纹、可见信息、预算、种子和反例。有跨游戏价值的改动单独验证后再提升为公共能力。
