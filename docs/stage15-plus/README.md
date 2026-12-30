# 第十五阶段补充 · 对战战术与兵法

范围为 Jstris 离线配置席、TETR.IO S1 和 S2。三者共享战术判断，各自负责动作生成、计时、攻防结算和复验。默认 Bot 仍关闭多手战术。已有 `campaign.toml` 使用补充后的战术规则，保留原搜索深度。新增的 [campaign-deep.toml](../../config/styles/campaign-deep.toml) 把搜索与定式后继上限提到六手，启用全消独立计分。未引入神经网络。

## 运行和核对

从该工作树的根目录执行。每次录制使用新目录。研究台的“新建实验”可直接选择同名配置，左席为增强模板，右席为普通默认配置。`visibility = "meter"` 仅使用己方和允许看到的来袭。

```sh
cargo build --offline --locked --release
out=$(mktemp -d target/campaign.XXXXXX)
target/release/aotaka config --match-config config/matches/s2-campaign-deep.toml
target/release/aotaka play --match-config config/matches/s2-campaign-deep.toml \
  --seed 1 --pps 3,3 --frames 360 --set 'left.tactics.pc="force"' --out "$out/s2.json"
target/release/aotaka s2-replay "$out/s2.json"
python3 -B docs/stage15-plus/verify.py
```

| 模板 | 旋转和线程 | 要看什么 |
|---|---|---|
| [Jstris](../../config/matches/jstris-campaign-deep.toml) | 两席默认旋转，最多两线程 | `.tmr.config.json` 中的 `diagnostics.left[].resources` 和 `campaign.next` |
| [Jstris 180°](../../config/matches/jstris-campaign-180.toml) | 双方同时获准使用 180°，最多两线程 | `frames` 中 `half_turns=3`，可选值表命中看 `pc_reset.boundary` |
| [S1](../../config/matches/s1-campaign-deep.toml) | 按 S1 节奏和旋消判定，最多两线程 | `decisions[].policy.campaign.witness` 对照 `confirmation.event` 指向的实走事件 |
| [S2](../../config/matches/s2-campaign-deep.toml) | 按 S2 节奏和旋消判定，最多两线程 | 同一位置另看 `conversion`、`conversion_gain` 和 `defense_gain` |

`game.allow_180` 只对 Jstris 原生离线双席开放，不能从一席覆盖。Jstris 允许第二线程做 PC，S1、S2 从已有线程额度中借用。`pc_parallel` 仅表示成功派发。默认安装没有 ZXCL 值表。`pc_reset` 表示求解得到重置估计，实际全消看裁判确认。手数上限还受可见队列约束。六块可见且 Hold 为空时须留一块供交换，可确定袋末第七块或 Hold 已有块时才能用满六手。

## 15.A　纠正会改变选择的边界

| 问题 | 处理方式 | 回归入口 |
|---|---|---|
| 袋末唯一剩块已加入可见序列，余袋仍留着它 | 先消耗该块，下一次推演从新袋开始 | [Jstris 袋末、四宽与后继](../../crates/games/jstris/src/configured/tests.rs) |
| 开局的权限被带到中盘或空盘以后 | 搜索层按模拟锁数和空盘状态判断 PC、续接和四宽，限制越界路线 | [Jstris](../../crates/games/jstris/src/search/configured.rs) 和 [两季](../../crates/games/tetrio/src/planner/control.rs) |
| 自定义危险线与四宽证据不一致 | 候选、井证据和实际计划共用启用后的 `campaign.danger` | [两季用例](../../crates/games/tetrio/src/planner/control/campaign/tests.rs) |
| 全消重复获得连击、B2B、旋消和爆发加分 | 启用 `pc_exclusive` 时排除重复战术奖励，保留真实攻击、抵消与净送出 | [共享得分用例](../../tests/stage15.rs) |
| 连击标签遮蔽爆发，或把零送出隔开的攻击相加 | 逐手累计连续净送出，零送出即截断，达到阈值独立标记，首次跨线才加分 | [共享计划](../../crates/engine/src/campaign.rs) |
| PC 余招在未确认输入或环境改变时可能沿用 | 两季统一用首手确认和下次观察核对，即使只开余招复用也检查 | [两季配置席](../../crates/games/tetrio/src/configured.rs) |

## 15.B–15.H　怎样参与选招

- **B 全消与 C 定式**。[资源专题](resources.md)给出 PCF、两行预解、DPC 覆盖、ZXCL 终局值、并行任务和镜像定式验路。只在真实可见供给下缓存动作，条件抽取只能影响评分。设置父节点或墙钟上限时停用额外 PC 线程。
- **D 四宽与 REN**。先枚举同一父局面所有合法落点及 Hold 选择，再判断有无续消。已连续消行至少两手时，断连结算累计弱消成本，最多计六次。仅在本可续消时，另按断连前连续消行手数减一计费，最多八级。弱消指普通单、双消，无送出也未抵消。危险、受顶、挖掘或执行专用路线时不强迫续连。四宽还要确认是否继续使用同一条井。
- **E 旋消与捐赠**。[构型识别](../../crates/engine/src/campaign/spins.rs)用三角占位、中心空格、四个朝向和接地检查找槽。每次投影最多试 16 个有效消行构型，双消或三消后才继续。可见 T 数、T 到达顺序和填后埋洞改变评分。以 [Fractal 等七种实走局面](../stage15/techniques.md)为例，两个 T 可以支持两层投影。`projected_spins` 是预估，`spin_run` 只数实际路径判出的连续完整 T 旋消。几何投影可能高估可达性。
- **F 火力与收尾**。净送出与原始攻击分列。S1、S2 在相同时钟和垃圾条件下比较移除连击或 B2B 后的结算差。S2 再分高收益 Surge、搭桥转 TSD、连击转 B2B、防守长连与低收益短连。搭桥要兑现才加分。[两季专题](tetrio.md)列出各个门槛。
- **G 挖掘与堆叠**。压力下比较井道是否贯通、堵塞、折弯和超高。安全时依据实际井壁及可见 I、O、J、L、T 比较 9-0、7-2 和 6-3 的左右方向。短侧平坦并有匹配方块时加分，缺 I 时扣减深井价值。最高分并列不强指定方向，已有目标可小幅优先。可见来袭使局面达到危险线时停止主动造井。[井型实现](../../crates/engine/src/campaign/field.rs)
- **H 跨手执行**。只承接已确认的第一手。预计后续不得当作已发生攻击。[Jstris](jstris.md)会对每层最多八条候选补查下一手可达旋消、井内续消及卸压，互斥走法取最大值。两季在确认时还要核对输入和时钟。遇到失配、受顶、计划到期或已全消时重新判断。

## 可调配置

在 [default.toml](../../config/default.toml) 的 `[campaign]` 段设置，或使用 `--set left.campaign.stacking=six_three` 等席位覆盖。研究台可编辑同一组字段。

| 字段 | 缺省 | 范围和含义 |
|---|---|---|
| `ren_cut` | 4 | 0–100，主动断连每级代价 |
| `ren_weak` | 2 | 0–100，每次弱消的结算代价，也影响 S2 短连评分 |
| `spike_min` | 6 | 1–40，连续净送出的触发线 |
| `spin_depth` | 3 | 0–3，0 关闭几何投影，保留真实判旋 |
| `stacking` | `auto` | `auto`、`edge`、`six_three`、`seven_two` 或 `off`。关闭只取消主动目标，仍评估已有场地 |

## 15.I　复核

[八个项目的源码、采用范围和差距](audit.md)列出复核依据。[验收记录](verification.md)列出构建、测试、回放与研究台检查。当前证据支持上述行为在指定条件下生效，尚未评估胜率或延迟收益。
