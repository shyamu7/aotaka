# 证据索引

仓库链接固定到核验版本。许可栏记录本轮查见的声明，只用于识别来源。未查到许可的项目仅作行为参考。原文附各自文件行号。

|来源|具体核查入口|许可和使用边界|
|---|---|---|
|[Ti](https://www.tetris.wiki/Ti)|Master 与 Shirase 的 Speed timings、section COOL、Torikan|社区资料，计数口径见[逐档表](s1/00.md)，没有给出 Steam 各帧采样|
|[Cambridge](https://github.com/cambridge-stacker/cambridge/blob/cdf73d99ad0022282e18c7cfe58c937e97b2a29f/tetris/modes/gamemode.lua#L347-L364)|chargeDAS、processDelays、marathon_a3 与 survival_a3 见 [01](s1/01.md)|MIT，克隆版反例|
|[NullpoMino](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-run/config/rule/Classic3.rul#L34) 与 [PoochyBot](https://github.com/nullpomino/nullpomino/blob/4de098dd0b48d991247313d8dba30b9721e6f9d9/nullpomino-core/src/main/java/net/tetrisconcept/poochy/nullpomino/ai/PoochyBot.java#L142-L202)|规则开关见 [01](s1/01.md)，AI 入口和重算见 [02](s1/02.md)|根 BSD-3-Clause，规则文件可换|
|[DeathBot](https://github.com/DemoninCG/deathBot/blob/826dd04c362ac2622c867a3bdacef5671786a8d0/tgm_bizhawk/tgm_player.lua#L476-L531)|[作者记录](https://github.com/DemoninCG/deathBot/blob/826dd04c362ac2622c867a3bdacef5671786a8d0/tgm_bizhawk/BIZHAWK_STATE.md#L260-L268)、路径和桥接见 [02](s1/02.md)|未查到明确许可，TAP Death，作者报告 1-ply + IRS 到 999|
|[ir5](https://github.com/ir5/tetris20g-ai/blob/30a1f204a703192ba0014380c3ad647a607b3b2d/tetris20g_ai/src/enumeration.rs#L73-L113)|[作者文章](https://ir5.hatenablog.com/entry/20171105/1509865348)、[指令](s1/02.md)、[训练与评价](s1/03.md)|未查到明确许可，经典 20G、简化随机供块|
|[Cold Clear](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L247-L349)|[默认配置、决策与重置](s1/03.md)|MPL-2.0，默认 ZeroG|
|[Blockfish](https://github.com/blockfish/blockfish/blob/739953f9331b7648f269fc52cff5aae330108ccd/blockfish-engine/src/ai/eval.rs#L18-L93)|[底行、依赖列和终止条件](s1/03.md)|LGPL-2.1，Cheese Race|

本地根为 tgm-independent。AGENTS.md 的知识学习段、docs/tgm-steam.md:33,50 给出研究与操作口径。实际依据为未跟踪 tgm 子目录，[源文件摘要](s1/local.sha256) 固定本次读取范围。旧记录引用 [r11](../omx-live/r11/summary.txt)、[r14 核验](../omx-live/r14/verification.md) 和 [CSV](../omx-live/r14/chain.csv)。未从 baseline.md 取独立证据。

第二轮沿用同一版本，补查 [GameEngine 采样与 AI 缓存](s2/01.md)、[Lua 消费与 ir5 前端](s2/02.md)、[Cold Clear 请求、控制器和 DAG 重置](s2/03.md)。第一轮的 C API 调用者责任与第二轮内置客户端自动检查属于不同入口。

[SHIRASE 涨行表](https://www.tetris.wiki/Shirase) 按生成计数、ARE 判定叙述，不能独立证明本地锁后结算的逐帧顺序。[中文资料](https://tetris.huijiwiki.com/wiki/TGM3) 仅作模式背景，未作另一份独立实测。

[第三轮交叉审查及流程偏差](s3/verification.md)。s2/02 原文中的「成功发布」以 REPORT.md 的 lastpub 赋值条件为准。
