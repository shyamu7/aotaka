# TGM3 Ti 研究与实验记录

Windows 接手开发可先读[完整交接](WINDOWS-HANDOFF.md)。已克隆仓库时，按[仓库版指南](../../tgm/WINDOWS.md)在 `tgm/` 下构建。这里的资料针对 Steam EXTRA 的 Ti MASTER 和 SHIRASE，区分 CLASSIC（ARS）和 WORLD（SRS）。所有成绩来自离线模型，Windows 实机采样与按键采纳仍待验证。

## 先看这三项

- **输入恢复**。R17 发现五处零入场等待时的同键冲突。R20 在这五处都找到合法改道，其中两处多用一帧。见[原始冲突](omx-dev/r17/00/edges.txt)与[恢复结果](omx-r18/r18/00/recovered/pairs)。
- **实时性**。交叉测试在 16,667 微秒窗口下仍有三次超时。终审后仅复测部分场景。见[逐局状态](omx-r18/r20/00/cross/status)、[分位数据](omx-r18/r20/00/metrics.txt)与[最终复验](omx-r18/r20/00.md)。
- **策略**。Sprint 在 SHIRASE 的 12 对样本中平均少用 228.4 个主游戏帧，MASTER 12 对逐手一致。两组共享三个种子，继续比较时另选留出集。见[配对数据](omx-r18/r19/00/hold/pairs)和[R20 验收](omx-r18/REPORT.md)。

## 规则与外部 Bot

| 问题 | 可追溯的资料 |
|---|---|
| MASTER 评级、SHIRASE 上涨与实机判定 | [数值、实现差异及逐帧核对清单](ti-rule-checks.md) |
| 各段速度、预充、入场与消行 | [早期规则调研](research/rules.md)、[18 档时间表](omx-study/s1/00.md)、[跨段与反例](omx-study/s3/01.md) |
| 其他 Bot 怎样搜索及发键 | [源码与许可索引](omx-study/SOURCES.md)、[DeathBot、ir5、PoochyBot](omx-study/s1/02.md)、[实际消费与超时](omx-study/s2/02.md) |
| 评价、堆叠及纠错 | [Cold Clear 评价](omx-study/s1/03.md)、[请求与重置](omx-study/s2/03.md)、[地形迁移边界](omx-study/s3/03.md) |
| 高手经验和模式目标 | [玩家笔记、构型及录像入口](research/players.md)。录像链接用于后续核验，未做逐帧观测 |
| 哪些结论能迁移到当前引擎 | [三轮交叉核查结论](omx-study/REPORT.md)、[共享模型的原始调研](../tgm-steam.md) |

## 研发经过

| 阶段 | 记录 |
|---|---|
| R1–R2 | [接口与首次集成](00.md)、[规则](01.md)、[搜索](02.md)、[策略](03.md) |
| R3–R6 | [输入截止与预算](omx-live/r3/00.md)、[R4 基线](omx-live/r4/00.md)、[R5 交付](omx-live/r5/00.md)、[R6 松键预排](omx-live/r6/00.md) |
| R7–R10 | [R7 竞速对照](omx-live/r7/00.md)、[R8 顶出](omx-live/r8/00.md)、[R9 停止调参](omx-live/r9/00.md)、[R10 开发集](omx-live/r10/00.md) |
| R11–R14 | [R11 留出集](omx-live/r11/00.md)、[800 局数据](omx-live/r11/metrics.jsonl)、[R12 时限](omx-live/r12/00.md)、[R13 审查](omx-live/r13/00.md)、[R14 复验](omx-live/r14/verification.md) |
| R15–R17 | [R15 部分预充](omx-dev/r15/01.md)、[交付会话](omx-dev/r15/02.md)、[多井对照](omx-dev/r15/03.md)、[R16 配对](omx-dev/r16/00.md)、[R17 修复](omx-dev/r17/00.md)、[阶段报告](omx-dev/REPORT.md) |
| R18–R20 | [R18 改道](omx-r18/r18/01.md)、[预算](omx-r18/r18/02.md)、[路径成本](omx-r18/r18/03.md)、[R19 集成](omx-r18/r19/00.md)、[R20 独立审查](omx-r18/r20/00/review.md) |

历史记录中的分支、源码行号、未提交状态及操作计划均指当时的版本。阶段结论优先于早期假设。保留了分轮报告、测量表、测试和审查摘要。部分路径已转为相对路径。历史工作树、团队信箱、临时脚本、编译产物和全量中间轨迹未随文档归档。

## Windows 回放包

[TGM3-R20-Windows.zip](TGM3-R20-Windows.zip) 保存了当时的独立源码和 **80 份回放**。解压后进入 `TGM3-R20`，按包内指南操作。包内文档记录的是合入主分支前的状态。这里的 [SHA256SUMS.txt](SHA256SUMS.txt) 相对解压目录，涵盖包内 126 个文件，不用于校验整个仓库。

| 包内路径 | 份数 | 用途 |
|---|---:|---|
| `fixtures/base` | 8 | 731058 开发反例与时间窗口 |
| `fixtures/tgm-91762031` 至 `fixtures/tgm-91762033` | 24 | 五处冲突及连续交付回归 |
| `fixtures/pairs` | 48 | R19 的 24 对同预算比较 |

压缩包 SHA-256 为 `6bd1de3941803253d00ace256cf9f5ba8ae2143de0d593550ac5f9e0bacc237e`。
