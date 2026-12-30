# 第十五阶段补充 · TETR.IO 两季

## 从合法选项到取舍

- [KasugAI 的断连判断](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L543-L556)检查当手是否有可消落点，[弱消累计](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L634-L646)在断连时清算。两季在同一父节点的合法子节点生成后、剪枝前计算，含 Hold。共享 `Plan::check_ren` 的调整同时进入累计收益和本层分数，复盘使用所选分支逐层记录的可消性，避免重搜或借用另一父节点。
- [SOLD 的 S2 收尾分类](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-conversion-qualified-ren-finisher-classification.mjs#L15-L29)区分高 Surge、续连四消或 TSD、旋消搭桥、长连或防守、未转化短连。转换成本地计数时，首消和首个 B2B 从 `Some(0)` 起算。按同一锁定帧和垃圾队列分别移除连击或 B2B 重算抵消加净送出，差额记作 `ren_delta`、`chain_delta`。S1 沿用本季差额，S2 才应用收尾分类。
- S2 高 Surge 要求释放前 B2B 至少 6、实放至少 5 且边际收益至少 5。Mini 或单行旋消续连保 B2B，下一手实走完整 TSD 后才给搭桥分。六连起或有抵消的消除按正边际计，二至五连的普通单、双消无抵消时扣分。本地按配置缩放并限制正收益，延迟确认的搭桥与该手 TSD 奖励择一。防守另计到期抵消和从危险线以上降回线下。裁判结算保持原值。
- 开启 `strategy.campaign.enabled` 后，按当前父节点重新判断开局、中盘、续 PC 和四宽权限，PC 候选也逐手检查。四宽形状、候选与路线共用 `campaign.danger`。已获许可的互斥全消不叠加本地连锁、旋消、井或防守收益。记录见 [campaign.rs](../../crates/games/tetrio/src/planner/control/campaign.rs) 的 `witness`，含 `conversion`、`conversion_gain`、`defense_gain`。

## 定式、全消与跨手

- [KasugAI 定式后继](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/opening.rs#L672-L688)沿用实际生成约束。增强镜像查询在 [BookPaths](../../crates/games/tetrio/src/planner/control.rs) 逐手检查还原后的出生、Hold 消耗、按节奏可达的格子、锁定结算和下一块出生。按前缀缓存只在一次查表中有效。袋推演只参与条件后继评估。
- 参考 [Zetris 的提前 PC 求解](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L715)。允许连续 PC、无预算限制、无来袭且没有可复用余招时，原生双线程以上可从现有预算借一个工作线程与定式查找并行，进入束搜索前收回。共享资源层处理后续求解，本地继续检查行为与规则。单线程和 WASM 走同步路径。只有开启 `pc_chain` 才输出 `pc_parallel`，表示本次实际派发，命中与选用另看 `pc_hint`。
- [配置入口](../../crates/games/tetrio/src/configured.rs)让 PC 余招和跨手路线使用同一次确认。即使单独开启 `pc_reuse`，也须实际输入、锁数、时钟、节奏、规则、策略、场地、Hold、已知后缀、连锁和来袭全部匹配。未确认或不匹配则丢弃。

## 验证边界

[专项回归](../../crates/games/tetrio/src/planner/control/campaign/tests.rs)覆盖含 Hold 的断连择路、S2 收尾、互斥全消、跨阶段权限、自定义危险线、定式第二手时限和两季实际对局重放。配置入口另测 PC 余招确认及失效。执行 `cargo test --locked --offline --release -p aotaka-tetrio` 与 `cargo clippy --locked --offline -p aotaka-tetrio --all-targets -- -D warnings`。这些验证只支持行为与结算结论，未测胜率、对手强度或延迟收益。
