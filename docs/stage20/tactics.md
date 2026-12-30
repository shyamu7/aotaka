# 第二十阶段 · 战术与决策

Jstris、TETR.IO S1 和 S2 共用四个可选项。原模板缺省时，三项权重为 0，极限反击关闭。新字段在默认值下不写入策略快照。下列数值用来检查接线，未据此调整默认参数。

```sh
target/release/aotaka config --match-config config/matches/s2-adaptive.toml \
  --set left.decision.last_stand=true --set left.decision.prediction=3 \
  --set left.campaign.donation=3 --set left.campaign.finisher=4
```

## 最终选招

- **极限反击**。原有非自适应中央保护已支持全越线时按爆发回退。本轮在 [adaptive::pick](../../crates/engine/src/decision/adaptive.rs) 给动态决策增加独立开关。启用 `decision.adaptive` 和 `center` 或 `visits` 后，只有前置风险过滤剩下的候选中央高度连同剩余压力均大于 20 才会触发。优先保留未顶出、满足原有强制项的候选。要求第一手能实际送出，先比本条路线的连续爆发，平手再比首发和中央余量。没有有效进攻则保留最低高度。回放中的 `last_stand` 指被此条件淘汰。参考 [Cold Clear 279edd7 的安全筛选](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/changed.rs#L150)。
- **实时预测**。参照 [Nana 3cb49c6 的公开敌情条件加权](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/OpponentConditioning.hpp#L11)，在 [Scout](../../crates/engine/src/decision/scout.rs) 记录每席连续公开落锁上的消行与未消行转移。只在 `decision.adaptive`、`decision.prediction > 0` 和公开对手观测同时生效时启用。预测项和基础 `scouting` 权重可独立关闭。开局计数 0 不作样本，重复建议不重复计数，跳手、断流和回退不跨缺口推断。
- 从第三次连续转移起，用对称加一平滑估计下一手消行和接连两手消行的概率。累计 32 个转移后各格折半。将来袭紧迫度与候选降高、到期抵消、挖掘和净送出交叉评分。两季若预计操作时间达到对手一手间隔，还计入连续消行风险。Jstris 缺少对应的操作毫秒估计，不启用该时差修正。此结果用于完整候选的最后比较，不修改已经发生的对局结算。它没有估计精确攻击包，也没有导入离线 IOHMM 权重。
- 诊断的 `adaptive.enemy` 含 `next_clear_permille`、`repeat_clear_permille`（千分数）、`interval_ms` 和 `transitions`。非零的候选 `prediction` 已包含在 `scouting` 总分中，分析时不要二次累加。

## 多手战术

- **捐献**。启用 `campaign.enabled`、T 旋和 `campaign.donation > 0`。参考 [Clys ccae45f 的递归构造](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/eval.cpp#L322)。[新投影](../../crates/engine/src/campaign/donation.rs) 在平静的非消行分支上，额外探查下一手可从当前块或 Hold 取得的非 T 块。按真实取块消耗计算随后可连续取到的 T 数，禁止补入不可见方块。每种前置块最多检查 34 个硬降几何位置。构造后须保持低于危险线、没有消行，T 投影至少两行且优于直接投影。扣除遗留盖洞成本，只给剩余盘面加分。`donation_plan` 记录前置块、Hold、坐标、预计行数和权重单位。旋转路径、时间窗口和实际旋消由搜索与裁判独立确认。测试中的 I 竖放可揭示两次 T 双消投影。
- **REN 收尾**。启用连击、`campaign.enabled` 和 `campaign.finisher > 0`。S2 原有 [Finish::classify](../../crates/games/tetrio/src/planner/control/campaign.rs) 已覆盖高额 Surge、B2B 桥接及短弱连击。本轮在 [Plan::advance](../../crates/engine/src/campaign.rs) 增加跨规则的后续盘面价值。结合埋深、最高列变化和底部通道，计算 −4 到 4 的恢复单位。抵消时只奖励改善，未兑现的小消只惩罚恶化。净送出、旋转或四消桥接、S2 释放、已兑现后的退出分别记入 `ren_finish`。不重复计算攻击，退出仍受原有可续却断连的检查。参考 [s2-bot-lab 21cf3aa 分类](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-conversion-qualified-ren-finisher-classification.mjs#L5)。

## 复核

```sh
cargo test --release --offline --locked -p aotaka-engine --lib decision::adaptive
cargo test --release --offline --locked -p aotaka-engine --lib campaign::donation
```

上述七项测试覆盖真实首发与后续爆发的区别、强制和偿付约束、丢帧与重复快照、预测导致的改选、双消与连续构造、连击恢复、旧摘要和字段范围。它们不测胜率。额外投影有计算成本，按同一规则、可见性和搜索上限比较时需另外检查延迟。
