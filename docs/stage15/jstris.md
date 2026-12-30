# 第十五阶段 · Jstris 配置席实走与续接

本页适用于 Jstris 本地配置席。`campaign.enabled`、`strategy.pc_chain`、`strategy.book_mirror` 分别开启逐手战术、连续全消排序和镜像定式，默认均关闭。沿用既有对战规则、可见预览、Hold 与可推断袋。旧策略入口保持原状。

## 搜索和执行

- [配置搜索](../../crates/games/jstris/src/search/configured.rs) 从有按键路径的首步出发，后续沿用本地落点与垃圾结算。定式、PC、捐赠提示必须落到可达分支。每条边分别记录实际消行、旋消、抵消、净送、已知垃圾行消除和同井进度。未知垃圾只计涨行风险。
- [逐边战术](../../crates/games/jstris/src/search/configured/campaign.rs) 将当手收益按层折扣，局面分只用于当前层。束宽内先保护原有首选和强制项，再按 `reserve` 为不同战术保留候选。四宽沿同一井比较续消与构筑进度，REN 看连续消行，捐赠看可走路径、完整旋消和重开井，挖掘反击看已消垃圾与抵消。分支各自保存证据，最终只发布完整层。
- [实际落锁](../../crates/games/jstris/src/configured.rs) 只承接匹配的首步。失配、涨行、全消和重开清除续接。下次观察重新核对棋盘、垃圾行标记、Hold、连击与 B2B、剩余预览、可推断袋、旋转规则、落块间隔、垃圾可见性和按 FIFO 抵消后到期的包。续接失败时重新规划。旧尾段用于比较新路线连续性，不绕过合法性检查。

## 读出结果

- `move_info.campaign` 的 `first` 对应本手，`line` 与 `plan.steps` 逐项对应。`alternatives` 给出其他首步、末端战术、逐手类别、得分与证据。`confirmation` 是落锁确认结果，`resumed` 和 `reset` 表示观察校验，`followed` 是新路线与上一条尾段实际重合的步数。
- `ren_coverage` 只在选中路线末端仍连击、无虚拟涨行、无墙钟限制且预算足够时检查下一手。可见块足够时检查一次，只缺一块时遍历公知袋的可能补块，检查可达消行及是否仍在同井。`hits / possible` 和 `in_well / possible` 是覆盖计数。未揭示的块不会追加到路线或预支火力。
- 连续全消和镜像图谱的额外查询要求无墙钟和扩展数上限。连续全消还要求允许接续，DPC 受定式开关和家族白名单约束。`resources.pc_chain` 和 `book_mirror` 表示实际查询，`pc_reset` 提供候选全消后的下一轮覆盖。资源缺失、预算受限或路线不通时，原有本地搜索仍可选招。

## 取舍依据和回归

[KasugAI 的续连检查](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L543) 启发了末端的当前块与 Hold 双路验算。[Clys 的捐赠推演](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/ai/eval.cpp#L322) 与 [Nana 的进攻及槽位评价](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L458) 提示要区分构型潜力与已兑现攻击。本地只让 Jstris 规则裁定后的边贡献旋消和净送。

[专项用例](../../crates/games/jstris/src/configured/tests.rs) 覆盖同井两手与确认失效、抵消挖掘、镜像 T 旋与缺 T、PC 预算门控、四手捐赠接双消和四消、只缺一块的 REN 覆盖。运行 `cargo test --offline --locked --release -p aotaka-jstris campaign_` 可复查。这些用例检验规则和选招，尚未测量配对胜率或时延收益。
