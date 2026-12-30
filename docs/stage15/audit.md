# 第十五阶段 · 八个项目战术对照

以下链接固定到本次核对的源码版本。对照只讨论对战战术。行号指向设计依据，适配范围以本地程序和回归为准。没有沿用上游胜率、训练结果或默认权重。

| 项目与源码 | 吸收的做法和本地落点 | 边界与剩余差距 |
|---|---|---|
| [Cold Clear](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/changed.rs#L175) · [PC 循环](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/pcloop.rs#L44) | 已有的 PCF 和定式图继续直接使用。新增余块比较、井墙测量、盖洞代价与有 T 时的填槽潜力。见[共享场地](../../crates/engine/src/campaign/field.rs) | 不重复导入镜像图。当前增强 PC 仅检查短路线，未照搬独立循环模式 |
| [Cold Clear 2](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L124) | 分开累计消行收益与当前场面分，区分 Mini、Full、消耗 T 的机会成本和仍可用的槽。见[战术推进](../../crates/engine/src/campaign.rs) | 共享构型只投影可见 T 与 Hold。原有 `strategy.bag_slots` 估计可单独启用，不能把未揭示的 T 交给执行器 |
| [KasugAI](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L543) · [定式](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/opening.rs#L519) | 当前块与 Hold 续消检查、四宽侧井与中井许可、配置继承和章节排除。新增[镜像与后继排序](../../crates/engine/src/resources/ranking.rs) | KasugAI 原图为可选构建输入。不同引擎的旋转与规则须重验。未用战术层替代对手策略选择 |
| [clys](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/eval.cpp#L15) · [捐赠](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/eval.cpp#L322) | 考虑储备对全消和捐赠的影响。可见 T 支持的槽位给机会分，Jstris 同一分支检查[实际旋消、后续四消和余井](../../crates/games/jstris/src/configured/tests.rs) | 有限模板无法枚举全部捐赠或连旋，投影不增加实际消行 |
| [Nana](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L208) | 井深按真实井壁计算，封井和无 I 有代价。非 T 判旋服从赛季规则。[两季用例](../../crates/games/tetrio/src/planner/control/campaign/tests.rs)检查相同 L 旋输入 | 9-0 等标签只描述局面，没有移植对应引擎的全部地形权重或训练体系 |
| [SOLD](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-amount-only-public-candidates.mjs#L413-L444) | [两季战术](../../crates/games/tetrio/src/planner/control/campaign.rs)对同一次消行移除 combo 或 B2B 重新结算。追踪铺垫后实际接成 TSD、到期抵消和释放 | 沿用本地两季裁判与帧模型。边际差值不合并成总攻击，未复现上游完整候选分类器 |
| [Zetris](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L647) | 区分候选、执行首步和待确认的余招。Jstris [承接条件](../../crates/games/jstris/src/search/configured/campaign.rs)检查实际路径后的场地、供给和来袭 | 本阶段没有新增独立 PC 工作线程。存在显式预算时缩减额外查询，不承诺 PCF 组合内部的抢占 |
| [ZXCL](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs#L1) | 比较不同全消后余下的可用手牌。[接续排序](../../crates/engine/src/resources/chain.rs)区分两行硬降覆盖和 DPC 前两手图谱覆盖 | 最多补两次公知余袋抽取，无整张终局值表、全序列最优策略或无限连续全消证明 |

## 复用与取舍

- 已经能直接使用的 [PCF、Cold Clear 图谱及可选模板构建入口](../../third_party/README.md)继续沿用。没有把外部仓库、未确认分发授权的资源、整张值表或额外运行进程带入本阶段。
- [FOUR 的三个局面](https://www.four.lol/methods/polymer-tspin/)使旋消判定增加了 Mini 条件。仅看双消和入口形状会把所测 Neo 例子误当完整旋消。[正反例及重放方法](techniques.md)给出了输入。
- 共享战术只能给候选排序。实际落点、消行、垃圾结算和对战回放继续由各规则实现负责。现阶段没有用配对对战测战力，保留独立模板便于后续按相同信息与预算比较。
