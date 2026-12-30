# 14.6　三套本地对战裁判

本阶段保留现有攻击公式，把 S1 直接对局、回放、恢复和外部候选绑定到同一赛季。表中均为本地模型。S2 的来袭激活边界和开局抵消条件使用默认假设，不承诺在线服务器行为。

| 项目 | Jstris 配置席 | TETR.IO S1 | TETR.IO S2 |
|---|---|---|---|
| 时钟与旋转 | 毫秒落块，默认 90°，本地 T 旋 | 逐帧 SRS+，固定每帧 0.020 格，仅 T 旋 | 逐帧 SRS+，7200 帧后重力上升，All-Mini+ |
| 全消 | 本次攻击替换为 10 | 追加 10 | 追加基础 5，按时间倍率取整 |
| 同时攻击 | 双方先抵消旧包，再互发 | 双方先抵消旧包，再互发 | 旧包结算后，互相抵掉同帧发出的较小总量，再入队 |
| 来袭与上升 | 500 ms，按旧包优先，可抵消未到期包，消行挡升 | 0 帧等待，不消行时当前队列合为同洞上升 | 默认 20 帧激活，每次上升至多 8 行 |
| 专属机制 | 连击表、B2B | 连击和 B2B 等级加成 | Surge 阈值 4，首 14 手有额外抵消条件 |

依据为 [Jstris 计分](../../crates/games/jstris/src/rules/attack.rs)、[延迟和抵消](../../crates/games/jstris/src/rules.rs)、[同时落块](../../crates/games/jstris/src/arena.rs)、[S1](../../crates/games/tetrio/src/s1.rs)、[S2 计分](../../crates/games/tetrio/src/attack.rs)、[同帧交换](../../crates/games/tetrio/src/lib.rs)和[物理时钟](../../crates/games/tetrio/src/physics.rs)。

## 三个容易误判的边界

1. Jstris 两侧都有 2 行未到期垃圾，同时全消。每人先抵掉 2 行，然后各送 8 行。500 ms 发出的包到 1000 ms 才激活。任一侧缺少应有动作，另一侧不得先消耗队列。见 `simultaneous_perfect_clears_only_cancel_preexisting_packets`。
2. 两季双方同时普通四消，初始各发 4。S1 各自积压 4 行，下一帧一侧空锁只升本侧的 4 行。S2 同帧对消后均无积压。相同帧再次提交会报错，拒绝不改变队列。见[同帧回归](../../tests/stage14.rs)。
3. 早期两季重力相同，只用开局很难发现串季。以第 20000 帧空盘 T 左移一帧为例，S1 锚点仍为 y=21，S2 已到 y=20。S1 的[直接对局与复盘设置](../../crates/games/tetrio/src/record/settings.rs)及[独立执行](../../crates/games/tetrio/src/movement/execution.rs)使用一致的默认重力。独立执行可显式指定自定义重力。

## 复盘和信息边界

- `s1-duel` 直接对局写 `s1-local-v1` 并显式标记赛季。S2 直接对局保留 `s2-local-v2`，旧 `s2-local-v1` 仍走兼容物理。配置席共用 `tetrio-local-v3`，两席、头部和复盘命令必须同季。拒绝 S1 下的 Surge、AllSpin 和仅适用于 S2 的预测策略。
- [记录验证](../../crates/games/tetrio/src/record.rs)按录制输入重算事件与结果。`probe` 用指定局面另求解，`fork` 从分叉点生成新记录，二者与普通回放分离。外部进程不参与回放。[集成用例](../../tests/s2_replay.rs)移除临时对手后重播两季，并拒绝篡改赛季的头部。
- [对手快照](../../crates/games/tetrio/src/rival.rs)只提供可见块序、Hold、公开场地、已知袋余量和来袭时间与量。`--blind` 不发对手信息。新包的未来洞位与隐藏块均不传入求解器。Jstris 的供给和垃圾洞位使用独立随机流。
- 同一批次的 `s1-watch`、`s1-probe`、`s1-fork`、`s1-recover` 与 `s2-*` 使用相同参数。回放恢复前缀含 P 或 S，独立 `execute` 前缀仅含活动块的操作。

从仓库根目录运行以下命令复核两季，输出到新目录。`same` 在这个固定深度、无时间上限的用例中应复现原结果。

```sh
set -e
exe=target/release/aotaka
dir=$(mktemp -d target/run14.XXXX)
for s in s1 s2; do
  f="$dir/$s.json"
  "$exe" --pps 3.75 "$s-duel" immediate free 42 240 "$f" --depth 1 --blind >"$dir/$s.sum"
  "$exe" "$s-replay" "$f" | cmp - "$dir/$s.sum"
  "$exe" "$s-fork" "$f" 0 same "$dir/$s-fork.json" | cmp - "$dir/$s.sum"
  "$exe" "$s-watch" "$f" "$dir/$s.html"
  "$exe" "$s-probe" "$f" 0 3 immediate --depth 1 --routes
  "$exe" "$s-recover" "$f" 0 P
done
```
