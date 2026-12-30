# TETR.IO S1 / S2 战术延续与仲裁

配置席开启 `campaign.enabled` 后，[搜索](../../crates/games/tetrio/src/planner.rs) 对每个实际可达的分支调用 [战术推进](../../crates/games/tetrio/src/planner/control/campaign.rs)。默认关闭，旧配置不输出 `campaign`。规则与时钟取当前季节的本地裁判，沿用 [S1](../../crates/games/tetrio/src/s1.rs) 和 [S2](../../crates/games/tetrio/src/lib.rs) 的假设。战术权重不修改判定或攻击表。

## 一手如何影响下一手

- 新增的 `gain` 随路径累加，`terrain` 只评价末局。按原有顺序保护普通首选、显式指定项、已验证的 PC 路线与定式，随后在同一束宽内最多再留 `reserve` 个未保留的战术类别。不会为战术增加搜索父节点。备选按不同首个输入去重，和每层保留的类别数量含义不同。
- [SOLD 的反事实比较](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/s2-amount-only-public-candidates.mjs#L413-L444) 用同一落点分别移除 combo 和 B2B。这里在相同帧、相同可见来袭上重新结算该消除，比较送出加抵消的行数差，分别记作 `ren_delta` 和 `chain_delta`。每项计分最多取正负四行，两项可能相互影响，不能加成真实伤害。S2 释放、额外抵消与实际分包分开记录。`mature` 只算锁定帧前已达生效时间的包，提前能抵消的行数可能更多。
- 旋消沿用实际落锁分类。Mini 或单行旋消记为 `setup`，下一手沿该分支确实用 T 完整旋双才记 `converted`。同一条 L 旋输入在两季按各自规则处理。
- [KasugAI 的续连、建井和压力判断](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L614-L622) 启发了分开计分的做法。本地四宽要求 combo 和四宽同时开启，遵守中侧井与中盘许可。建井只奖励井外投入带来的墙体进展，最多看四行。续连要求旧井成立，残块至多六格，四个落格均入同一井且消行。涨行或堆高加待收达到危险线停止续井。`well.floor` 从井内最低列高起，每列四位，按左到右从低位打包，只作形状记录，不能证明下一手可续。
- [配置席](../../crates/games/tetrio/src/configured.rs) 在不同渐宽轮次共用同一初始状态，仅发布最终选中首步。[对局](../../crates/games/tetrio/src/record.rs) 按席独立确认上一手 Hold 和指令，再核对锁数、帧、场地、Hold、预览余序、B2B、combo、可见来袭和配置。涨行、失配、关闭、重开、未确认及兜底均不继承旧计划。分叉与探针从新状态开始，不从旧日志恢复计划。

## 资源与诊断

`strategy.pc_chain` 和 `strategy.book_mirror` 独立开关。显式节点限制或墙钟截止时沿用普通查询。无可见压力时，PC 在允许续接的前提下可对最多八条候选按下一轮覆盖排序，[逐步复验](../../crates/games/tetrio/src/planner/strategy.rs) 实际可达性、Hold、棋盘、队列消耗及终局全消。仅在允许 DPC 定式时计该覆盖。`policy.pc_reset` 表示求解器候选的未来覆盖，不能当作已执行。镜像查询沿用白名单、排除项及本地可达性过滤。

查看 `decisions[].policy.campaign` 的 `first`、`line`、`witness` 可对照首步、整段计划与逐手结算，`resume` 说明继承或重置原因。`alternatives` 给出备选末步计划，`alternative_routes` 按相同顺序列出分数与输入。所有预测只取席位授权的观察，`own` 看不到的包仍由实战裁判结算。

专项复验用 `cargo test --offline --locked --release -p aotaka-tetrio campaign`。覆盖两季真实输入、帧边界、续连、跨手确认、渐宽与并行、资源门控及双席对局按输入复验。没有对战胜率或延迟收益结论。
