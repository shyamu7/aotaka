# Tetrisbot 攻击效率调查 · 2026-12-27

**建议先研究怎样提前两到五块搭出可用的 T 双消（TSD），再决定是否扩大搜索。** 12 场本地录像中，我们和两代 Cold Clear 合计各放了 247 个 T，四消次数也恰好相同。差距最大的是用 T 完成旋转消行的频率。下文分开处理站内赛果与本地录像。

## 站内一局能说明什么

[实测记录](m2.md)中双方各落 292 块。按 [Jstris 官方指南](https://jstris.jezevec10.com/about) 的 FAQ，APM 计攻击，SPM 计发送，默认 Full 允许抵消。用 APM × 游戏秒数 ÷ 60 估算，Tetrisbot 约产生 175 行攻击，ColdClear 约 258 行，每块约 0.60 和 0.88 行。若原始攻击与发送量之差全部用于抵消，则两边约抵消 79 和 37 行。发送差 125 行中，83 行来自原始攻击差，另 42 行是推算的抵消差。结算页没有逐手明细，不能认定 42 行都是错误决策，也不能用本地回放代替这局实录。

2 PPS 下达到 100 APM 约需 0.833 攻击/块。这个指标可辅助诊断，不能取代同条件胜率。

## 已有本地录像的逐手检查

材料为 [M2 最终复测目录](../artifacts/frozen/assets/tetrisbot/data/target/m2-final/) 中两代各 6 场 .tmr，种子 0、1、2、3、4、42。先用 [verify](../crates/games/jstris/src/arena/replay.rs) 复验每场。两边各 1,734 次落块，汇总按实际落块数加权。P1 始终是自研搜索。外部进程思考窗口不同，这组数据适合找行为差异，不能排名。

| 指标 | Tetrisbot | Cold Clear 两代合计 |
|---|---:|---:|
| 实际使用 T | 247 | 247 |
| T 双消 | 10 | 108 |
| 四消 | 115 | 115 |
| Full T 旋转基础攻击 | 56 | 440 |
| 四消基础攻击 | 460 | 460 |
| 其余基础攻击 | 267 | 171 |
| B2B 额外攻击 | 38 | 109 |
| Combo 额外攻击 | 173 | 103 |
| 全消攻击 | 10 | 30 |
| 原始攻击 | 1,004 | 1,313 |
| 抵消 | 275 | 147 |
| 实际送出 | 729 | 1,166 |

逐行按 [本地攻击规则](../crates/games/jstris/src/rules.rs) 处理。pc=true 时只计全消 10 行，其余逐项累加 base、b2b_bonus、combo_bonus。两侧均验证 atk = cancel + send。完整 T 旋转基础攻击差 384 行，大于原始差 309 行，原因之一是我们用普通消行和连击补回了部分攻击。改策略时不能直接把 384 行算作可得增益。

### 机会从哪里流失

对每局每一方，取前一事件结算后的棋盘，用 [可达落点生成器](../crates/games/jstris/src/moves.rs) 枚举 T 的全部合法路径，限定 Full 且恰好清两行。再看当前块、Hold 或空 Hold 后首个预览是否允许当步放 T。最后检查实际下一手。每侧检查 1,722 个决策时刻，跳过 12 个空盘开局。相同结构可能连续出现，计数表示时刻数。

| 条件 | Tetrisbot | Cold Clear 两代合计 |
|---|---:|---:|
| 假设有 T 就能打出 TSD | 12 | 238 |
| 当步也能取到 T | 10 | 134 |
| 实际选择 TSD | 10 | 108 |

对一代时实际 TSD 为 7 对 57，对二代为 3 对 51。10/10 只说明样本里没发现现成可用的 TSD 被跳过。对方暂缓也可能有更好的选择。另两个我方有槽无 T 的时刻来自同一局的 85.0 与 85.5 秒，86 秒用 I 完成四消。见 [cc-tbp-3](../artifacts/frozen/assets/tetrisbot/data/target/m2-final/cc-tbp-3.tmr)。

再向前推一步。对当前没有直接 TSD 的我方时刻，枚举合法当前落点与 Hold，检查下一块能否取 T 并完成 TSD。已有待收垃圾且准备步不消行的分支排除，避免猜洞。每个时刻只计一条可行路径。找到 17 个时刻，实际两步后完成 TSD 的有 5 个。其余 12 个是复查候选，可能重叠或存在更优解。

- [cc-tbp-0，72 秒](../artifacts/frozen/assets/tetrisbot/data/target/m2-final/cc-tbp-0.tmr) 当前 Z、Hold T。Z 原位硬降后有合法 TSD，但现有槽检测给 0。实际先用 T 普通双消。适合检验漏识别。
- [cc-tbp-1，39.5 秒](../artifacts/frozen/assets/tetrisbot/data/target/m2-final/cc-tbp-1.tmr) 当前 L，40.5 秒实际完成 TSD。保留作成功对照。
- [cc-tbp-42，7.5 秒](../artifacts/frozen/assets/tetrisbot/data/target/m2-final/cc-tbp-42.tmr) 有两步 TSD，实际选择了四消。不能把所有放弃 TSD 的决策都标成错误。

复看命令为 `target/release/tetrisbot replay artifacts/frozen/assets/tetrisbot/data/target/m2-final/cc-tbp-0.tmr 72000`。原始录像已在本机实验资产快照中保留。外部 Bot 再跑相同种子也可能走出不同路径。

## 源码中值得移植的思想

| 引擎 | 对 T 的处理 | 建议实验 |
|---|---|---|
| [当前实现](../crates/games/jstris/src/search.rs) | 单种几何形状，看到未来有 T 就按槽数加分。地形仍按实际洞数和覆盖扣分。 | 用真实可达 T 试放标定启发式。当前每槽加 32，每洞扣 48，尚未计覆盖等因素。这是可能抑制搭槽的机制，尚未证明因果。 |
| [Cold Clear 一代](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L226-L299) | 对未用于有效旋转消行的 T 扣分。识别多类槽，根据假想消行数给分，部分后续评分使用消除后的棋盘。 | 单独测试低压时保留 T 的收益。 |
| [Cold Clear 二代](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L149-L182) | 对 T 的要求比一代更严格。按剩余袋和暂存估算可用 T，假想消两行以上才继续用消后盘面评估。 | 比较先消除再评地形与直接评地形。 |
| [Nana](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L319-L346) | 单独算假想槽位价值，保留真实盘面计算其余特征。 | 与二代方式对照，检查高堆下会不会低估死亡风险。 |

[TBP 入口](../crates/games/jstris/src/tbp.rs)给搜索传入的待收量是 0。[基础协议](https://github.com/tetris-bot-protocol/tbp-spec/blob/main/text/0000-mvp.md#start)没有红条字段。现阶段站内可用中央高度、可达消行、洞深估计压力，不能假设本地 pending 权重在站内生效。

## 下一轮实验顺序

1. 固定 12 × 3，记录每个可搭槽候选在生成、剪枝和最终选择三个位置的去留。先区分候选被剪、评分偏低与三步内本就无解。
2. 依次单独测试按试放消行数评分、按假想消后盘面估值、低压时减少普通用 T。保留相同预算和输入，检查每百块可达 TSD、实际 TSD、APP、B2B、受压死亡率、每步耗时 p95。实际打出后停止计算潜力，避免重复给分。
3. 最后比较宽度 12/24/48、深度 3/4/5，按同等计算时间再比。训练与验证分种子，旧录像只作诊断。将双方待收信息统一屏蔽，交换发块与垃圾流，报告胜负和、弃权和超时。
