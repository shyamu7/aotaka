# Zen 旋入实测与 S2 Bot 对照

2026-12-27 · 本地基线 51dbe4b，另含未提交的 [S2 裁判](tetrio-s2-judge.md)

## 网页实测

在 [TETR.IO](https://tetr.io/) 匿名单人 Zen 使用页面按键。侧栏原先选择 All-Mini+、Multiplier 和 SRS+。测试时用 Subzero 和 Versus 计数器。未接入 Bot、网络对局或脚本。没有可下载的访客 Zen 回放，以下是观察到的关键读数和本地复核步骤。结束后还原了临时选项。重试清空了练习盘面，但没有回滚 Zen 分数。

| 场景 | 页面记录 | 本地复核 |
|---|---|---|
| 4 行同洞灰行 | 第 4 块竖 I 四消，攻击 0 → 5。第 5 块 L 普通单消后仍为 5 | 四消 4 + 挖掘 1，普通单消 0 |
| 12 行同洞灰行，生成后关闭补充 | 第 4、11、16 块竖 I 四消，攻击累计 5、11、17，后两手显示 B2B ×1、×2 | 按这些落块序号给裁判传入四消且清 4 行垃圾，其余手零消。逐次得到 5、11、17 |
| 空盘 T 旋单消 | 第 6 块后攻击 0，第 7 块旋入后消 1 行，攻击 2 | 原有移动模块独立找到同一落点且判 Full，裁判给 2 行。若先转完再直落，落点高 2 行，无法消行 |

### 可复核的 T 旋路径

首袋 I S O Z T J L。暂存 T，放 J、L 后取回 T。前六块锁定顺序和 [moves::replay](../crates/games/jstris/src/moves.rs) 使用的几何动作如下。L/R 表示左右，C 顺时针，D 下移一格，H 硬降。均从出生位置开始，Hold 单独处理。

| 块 | I | S | O | Z | J | L |
|---|---|---|---|---|---|---|
| 动作 | LH | H | LLLLH | CLLLLH | CLLH | RRRRH |

第七块前棋盘，最下行是地面，列号从左起 0–9。

```text
.#........
####......
#.#.##....
#####....#
######.###
```

网页操作为顺旋、右移两格、软降到底、再顺旋、锁定。按本地出生高度展开为 `CRR` + 19 个 D + `CH`。本地枚举得到等价的 `RRC` + 19 个 D + `CH`。T 占格 (5,1)、(6,0)、(6,1)、(7,1)。第 1 行还缺第 8 列，因此是 TSS。对照路径 `CRRCH` 被顶盖挡在上面。该例验证了一个两边共有的 90° 旋入。另在空中按过两次 180° 并观察到复原，不能据此确认受阻踢墙表。

Zen 样本未达到 ×4，不能据此确认 Surge 分包。双边抵消、同帧对冲及 20/21 帧边界仍需联赛回放验证。

## 其他 Bot 如何处理旋转

| 项目 | 可核查的做法 | 适合作为哪项对照 |
|---|---|---|
| [Cold Clear 2 原版](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/movegen.rs#L249-L293) | 探索软降、平移、顺逆旋转，按顺序试踢墙。非 T 分类为 None | 常规 T 旋转和软降成本基线 |
| [chouhy 的 CC2](https://github.com/chouhy/cold-clear-2/blob/b20a92b0ed3230dd910d0674f7a09c552a34dd46/src/movegen.rs#L249-L304) | 非 T 四向受阻判 Mini。T 不满三角直接返回 None，这一分支会漏掉不可移动 T。该文件仅见顺逆 90° 搜索 | 用同一障碍盘检查非 T Mini。另测 [All-Mini+](https://tetr.io/about/patchnotes/#chlog_BETA_1_5_0) 的 T 兜底 |
| [Sold Slear](https://note.com/61bi_234469/n/n480cce89c75a) | 作者记载多次踢墙、分段下降和按住旋转键预旋，含 180°。待收量变化时允许继续执行仍合法的路径 | 测候选转实际按键的成功率，区分按键执行和[理论可达](https://note.com/61bi_234469/n/n1b248d5161d3) |
| [Attax](https://github.com/souta-lab/attax/blob/c8535aef834fd095618c24d590cd1e302ea95de3/README.md#L184-L215) | 作者用独立规则配置共用搜索，并用同种子换边测量 S2。历史结果注明踢墙修复和兼容错误 | 比较时分列正常完赛、无合法动作、接口失败。不要混用不同版本的胜率 |
| [Cobra Movegen](https://github.com/Kixenon/cobra-movegen/blob/acf7e2507b4b950301655c8b1db7c73b20017ba3/src/ruleset.hpp) | 独立落点库，可选 SRS+ 和 180°。旋消策略枚举只有 NONE 和 TSPIN | 对照落点可达性与按键路径，不作为 All-Mini+ 裁判 |

Attax 项目报告的 S2 基准使用 Rust 6655fd7、束宽 96、300 个种子双边共 600 场，对手为固定版本 Sold Slear。228 胜中有 42 场对手接口失败，排除后 186/558（33.3%）。这是[对方公布的实验](https://github.com/souta-lab/attax/blob/c8535aef834fd095618c24d590cd1e302ea95de3/README.md#L184-L215)，本次未复跑。另有 [Mochbot 和 ZZZTOJ](https://tetrio.wiki.gg/wiki/Bots) 的站内训练说明，未核实当前在线情况和内部实现。

上述旋转用例已加入[离线路径测试和对接说明](tetrio-s2-movement.md)。受阻 180° 踢墙仍需更多客户端样本。
