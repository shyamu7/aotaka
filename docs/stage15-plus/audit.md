# 八个项目的战术复核

逐项以固定源码、可见输入、规则检查、选招影响和失败回退为准。项目同名选项不代表强度或实现等价。下表只讨论对战战术，剔除神经网络与单人模式。

| 固定来源 | 在 Aotaka 中如何生效 | 验证与差距 |
|---|---|---|
| [Cold Clear 279edd7 · 计分](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/changed.rs#L175) 与 [PC 循环](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/pcloop.rs#L44) | 沿用 PCF 和开局数据。全消额外奖励可互斥，结合余块比较下一轮。出现来袭、空盘条件不满足或供给失配时按实际局面重搜 | [共享计分](../../tests/stage15.rs)及[预解回归](../../crates/engine/src/resources/prefetch.rs)。仅预求完整可见五手两行解，没有穷尽后续循环 |
| [Cold Clear 2 ed8b193 · 估值](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L124) | [Plan](../../crates/engine/src/campaign.rs)分开场地潜力与已发生的消行收益，按本地判旋区分 Mini、Full 和普通消除。消耗 T 却丢失构型会影响评分 | 已测独立全消和实际旋消。保留本地整数权重、搜索剪枝及供给约束，未照搬对方参数 |
| [KasugAI 15b8bae · 同层可续消](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L543-L556) 与 [定式后继](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/opening.rs#L672-L688) | 同父合法落点含 Hold，剪枝前结算主动断连与累计弱消。保留四宽井证据，镜像还原后逐手验证定式。可选导入 TD 模板 | [Jstris 用例](../../crates/games/jstris/src/configured/tests.rs)和[两季用例](../../crates/games/tetrio/src/planner/control/campaign/tests.rs)覆盖只有 Hold 可续和第二手超时。上游所有模板未随仓库分发 |
| [clys ccae45f · 递归捐赠](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/eval.cpp#L322) | [投影](../../crates/engine/src/campaign/spins.rs)用假想 T 消行后的棋盘继续判断第二、第三层，还看可用 T、到达延迟及投影后的负担 | [七种构型双向操作](../../tests/stage15.rs)与 Fractal 供给对照。投影最多三层，不能证明中间方块、旋转路径和未来垃圾都可兼容 |
| [Nana 3cb49c6 · 井深](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L208) | [井型估值](../../crates/engine/src/campaign/field.rs)按连续实心井壁判断深度，加入本地短侧供给、建井进度及原目标。压力下转向解堵和消除 | 已测封井、无 I、未完成井壁与危险线。主动推荐范围为 9-0、6-3、7-2，未覆盖任意地形的全程堆叠规划 |
| [SOLD 21cf3aa · 收尾分类](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-conversion-qualified-ren-finisher-classification.mjs#L1-L29) | [两季策略](../../crates/games/tetrio/src/planner/control/campaign.rs)按同帧反事实结算计算连击与 B2B 的边际贡献。只有 S2 用收尾分类。搭桥分推迟到下一手完整 TSD 兑现 | [两季专题](tetrio.md)记录阈值和单位换算。使用有界整数收益，未移植 SOLD 整套候选调度、对手估计和筛选实验 |
| [Zetris f2cfbe1 · 提前求解](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L715) | [原生 PC 工作线程](../../crates/engine/src/resources/worker.rs)与根落点或定式查询并发。请求失配时撤销，复用余招时重新确认输入和场面 | [单双线程回放](verify.py)核对实际轨迹。线程可复用，单次求解限于当前决策，在常规并行搜索前回收。未接入 Windows 组件，也不承诺任意时点抢占 |
| [ZXCL a4964a3 · 终局价值](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/values.rs) 与 [多块序搜索](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs) | [本地值表适配](../../crates/engine/src/resources/boundary.rs)在无来袭 Jstris180 下比较可达 PC 终点的条件期望，缺表或无法完整比较时退回覆盖排序 | [资源专题](resources.md)记录表版本、哈希与上限。未分发未明确授权的值表，未移植全量未来块序搜索及非空盘续算 |

## 如何判断还缺什么

1. 旋消投影、目标井形和定式后继分属于候选优先级。实际动作须通过规则与路径检查。想确认选中的动作时，查看回放的首手输入和消行事件，不用投影分作依据。
2. `two_line_hits`、`dpc_hits` 和 `boundary` 衡量不同的后续机会。前两者有独立分母，后者为量化值的条件均值。三者都不能换算成实战胜率。
3. 可复验的功能包含单线程回退、双线程派发、预算门控、实走确认、跨手失效和规则隔离。没有用这批定向局面回答同预算强敌胜率、典型耗时或跨规则最优参数问题。
