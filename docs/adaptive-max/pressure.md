# 高压首手复核

对照双专家版 31092 P1 的第 93、95 手。假设两边都危险时，在不损失消行、抵消、挖掘和送出、不增加涨行的前提下降低中央堆高，可以保留更多下一手生存落点。固定 3 PPS、六分区，公开局面重置后重复三次，以裁判核对合法性和下一手存活落点数。首手死亡或存活选择减少则不采用此通用条件。另检查低压和已有延迟防守用例。只验证局面，不推断胜率。

## 结果与取舍

参考 [Jstris 规则汇总](https://tetris.wiki/Jstris) 对顶部缓冲区和攻击的说明，生存判定采用本地裁判实际出生和结算，未把中央高度直接当作死亡判据。使用上一轮双专家对局，公开快照重置后候选会随分区完成情况改变。第 93 手试验版三次中一次选出 SRRRCCH，下一手存活落点为 68，原记录 SRRRH 为 69。第 95 手试验版三次都选出 SDDDDCCH。两种 T 旋都抵消 2 行，本手不涨行。

| 第 95 手 | 中央高度 | 下一手存活落点 | 下一手可消行 | 此后最多存活手数（上限 3） |
|---|---:|---:|---:|---:|
| 原记录 SDDDDLAH | 17 | 21 | 0 | 2 |
| 降高 SDDDDCCH | 16 | 22 | 0 | 1 |

离线 position 在收到建议后才计算这些标签。裁判先按同刻双方动作结算，包含第 95 手对方发来的 4 行，再假定对方停火。真实洞位仅用于离线裁判。next_survivors 按当前规则落点枚举计数，含 Hold 分支。survival_cap3 从首手后算起，best_survival_cap4 含本手，触及上限即停止，未达到上限则穷尽存活分支。有更长路径时 escape 给出一条改进首手。无建议时仍仅返回公开局面。

31092 P1 第 95–97 手的 best_survival_cap4 分别为 3、2、1。31021 P1 第 291–294 手分别为 3、2、1、0。两局在对应的第 95、291 手已经无法撑过第四次落块。不能由此断定此前一定有救。放弃双高危时优先降高的临时改动，保留原策略。后续应查第 94、290 手或更早的局面，只有新路线能在同等来袭下延长生存才重启此方向。

## 复现

从工作树根目录运行，使用本机 target/adaptive-expert 中的上一轮回放。下列命令仅给裁判输入备选落点。将 moves 设为空数组可只查原路线与生存上限。

```sh
cargo build --release --offline --locked --example jstris
printf '%s\n' '{"type":"suggestion","moves":[{"location":{"orientation":"south","type":"T","x":3,"y":16},"spin":"full"}]}' > target/pressure-choice.json
target/release/examples/jstris position 1 95 target/adaptive-expert/31092-0.tmr target/pressure-choice.json
cargo test --release --offline --locked -p aotaka-jstris --lib arena::review::position
```
