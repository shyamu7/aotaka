# 八个项目的评价与决策对照

以本地核对的固定源码版本为依据。表中区分本轮实现、沿用机制和不适用的做法。权重均为本地可调参数。

| 固定来源 | 影响本阶段的具体选择 | 落点与边界 |
|---|---|---|
| [Cold Clear 279edd7](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/changed.rs#L150-L170) | 先看首手消行后中央出生区和来袭，再看火力 | [筛选器](../../crates/engine/src/decision/adaptive.rs)使用扣除已抵消和已上涨后的剩余量。全超线时动态模式保留中央投影最低者，旧模式仍保留原爆发兜底 |
| [Cold Clear 2 ed8b193](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L124-L174) | 分开即时消行收益、软降成本、B2B 保留和 T 槽投影 | 复用[战术投影](../../crates/engine/src/campaign/spins.rs)，第一手操作与末盘储备分开。未用剩余袋数虚构一个确定可兑现的 T |
| [clys ccae45f](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/ai.cpp#L100-L156) | 用访问量与中央四列作为最后的候选依据 | `safety="visits"` 保留经过安全检查的最高访问组。访问量取自本局本轮已完成工作，不解释为成功概率 |
| [KasugAI 15b8bae](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/strategy.rs#L76-L163) | 区分四宽竞速、先攻和迎击，对不同观测投票 | [原有战术切换](../../crates/engine/src/decision/model.rs)保留确认次数。新选择器根据当前威胁调整权重，急需保命时不额外优先定式 |
| [Nana 3cb49c6](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/OpponentConditioning.hpp#L11-L58) | 将公开场地、来袭、B2B 与方块供给映射到对方施压能力和可攻击程度 | [观测模型](../../crates/engine/src/decision/scout.rs)加入公开锁速、近期连续消行和减洞趋势。沿用手工统计，未导入对方训练参数 |
| [SOLD 21cf3aa](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/f14_compat/select.rs#L2109-L2125) 及[顶出回退](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/cold-clear-2-s2/src/f14_compat/select.rs#L2854-L2890) | 分离已经涨入的数量、剩余待处理行及可见高度余量 | [两季适配](../../crates/games/tetrio/src/planner/control/dispatch.rs)仅 S2 用额外偿付和顶出比较。可见高度警告不能代替裁判的出生与碰撞判断 |
| [Zetris f2cfbe1](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L647-L665) | 区分普通建议、已执行的全消首手、缓存的后续 | 沿用第十五阶段的确认机制，改选后以真实选中输入核对余招与后续证据。没有引入上游宿主或外部进程 |
| [ZXCL a4964a3](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs#L271-L301) | 后续价值必须和可实现的分支关联，未知后缀与可操作路线分开 | 连续 PC 的[终局值查询](../stage15-plus/resources.md)保留在专用求解层。本阶段只从已完成的同一路线取后续收益，不加载新值表，不声称等价于完整多块序搜索 |

## 验证边界

- [共享专项](../../crates/engine/tests/adaptive.rs)覆盖对手暴露引发追击、己方到期危险压过追击、弱证据降权、去除对手信息、强制战术被安全否决，以及同首手不同后续的计分。
- [Jstris](jstris.md)和[两季](tetrio.md)分别验证判断能落到合法输入和实际回放。只依赖公开信息的决策无法保证预测未来来袭或对手的实际应对。
- [整体验收](checks.md)针对具体配置与样本。没有用八个项目的战绩或其他规则的成绩代替本阶段实测。
