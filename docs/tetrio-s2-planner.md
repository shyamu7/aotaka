# S2 逐帧操作和多手搜索

在任务工作树根目录运行下列命令。示例的三个参数依次是本地种子、落块数、工作线程数。三套策略用相同七袋序列，每次只展示当前块和五个预览块，执行第一手后重新搜索。每次执行都从出生位置重放并断言实际锁定结果等于搜索预测。

```sh
cargo run --release --offline --locked --example tetrio_s2 -- 42 140 4
cargo test --release --offline --locked --test tetrio_s2
```

[主程序](../src/main.rs)和[兼容示例](../examples/tetrio_s2.rs)都调用 [tetrio::solo::compare](../crates/games/tetrio/src/solo.rs)。[专项测试](../tests/tetrio_s2.rs)从同一个库导入裁判和规划器。主程序等价命令为 `target/release/tetrisbot --threads 4 tetrio-s2 42 140`。

## 逐帧操作的校准依据

重新读取 [Triangle 公开测试集](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/test/data/replays.tar.gz) 的压缩流前 2 MiB，取 19 份完整联赛记录的 208 小局。单方记录重复包含同一玩家，下表按 416 条记录计数。样本不代表全服玩家。

| 参数 | 实际来源 | 本地选择 |
|---|---|---|
| 重力 | 416 条首个 full 事件均为 0.02，options 均为 gmargin 7200、gincrease 0.0035 | 每秒 60 帧。超过 7200 帧后每帧再加 0.0035 / 60，上限 20G |
| 横移 | DAS 从 3.1 到 7.5 帧，ARR 为 0 的有 392 条，为 0.1 的有 24 条 | DAS 6，ARR 0，DCD 0。按住时立即横移一次，达到 DAS 后重复。ARR 0 直接滑向障碍 |
| 软降 | 405 条 SDF 41，11 条 SDF 40 | 41 表示瞬降。有限值按重力与 0.05G 的较大值乘 SDF。默认四项操作参数同时出现于 47 条记录 |
| 时间精度 | 329,963 次按下或松开事件中 278,017 次 subframe 非零，取值步长 0.1 帧 | 整帧规划，另支持以 0.1 帧为单位划分输入区间，检查按键重叠和 DAS 截断 |
| 锁定 | [联赛预设](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/classes/room/presets.ts#L104-L157)为 30 帧，416 条 options 没有单列 locktime 和 lockresets | 按 [Triangle 的严格大于](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L675-L725)判定。可切换为达到即锁。默认 15 次重置上限属于假设 |

横移和瞬降语义参考[官方 FAQ](https://tetrio.github.io/faq/mechanics.html)、[第三方横移处理](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L1840-L1928)和[重力与锁定](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L761-L813)。按[第三方出生矩阵](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/utils/tetromino/index.ts#L84-L96)将 22.04 的矩阵原点换算为本地 21.04 锚点。重力以每格 600,000 单位表示，带小数帧的下落累积再细分十倍。成功横移或旋转重置计时，受阻操作保留计时，实际降到新低重置次数。上一手消行后遇出生碰撞则上移寻找首个可用位置。

[逐帧模块](../crates/games/tetrio/src/physics.rs)的三种入口共用同一个状态转移。

- `Flight::tick` 和 `Field::replay_timed` 每字符一个输入帧。L/R 轻点，连续 l/r 按住，C/A/F 为顺逆 90° 和 180°，S 按住软降一帧，句点等待，H 硬降。若已自动锁定，后续按键让整条路径失效。旧的几何路径仍使用原来的 `replay`。
- `Field::observe` 接收 `Segment` 序列，每段给出持续时间、有效方向、是否按住软降和段首动作。按整帧和事件边界推进，返回第一处锁定或最后一次采样的位置。硬降在段首触发。若左右同时按下由调用者决定有效方向。回放实例的左移按下、释放和硬降时刻取自 7.1、18.3、22.5 帧，位置预期由输入手算。没有逐帧官方坐标用于比对。
- `Field::timed_moves` 做限帧广度优先搜索。首步和各后续层共用这条路径。相同姿态按下一帧重力是否多跨一行分组，另保留未完成的长按和软降。靠近地形且横移可能在蓄力时下落的分支仍尝试 DAS 越沟。重新到达相同姿态时，先核对本次旋消证据。最终按占格和旋消等级归并。即使最后一个输入帧只够旋转，仍可用剩余等待时间自然锁定。默认 48 个输入帧，硬降占一帧。未穷举所有小数高度、重置余量、等待长度、跨块 DAS、IRS、IHS 和并行按键组合。

### 时钟版本

新录像使用 `s2-local-v2`。根据 [Triangle 踢墙](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/utils/kicks/index.ts#L71-L91)和[锁定处理](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L701-L812)，默认重置上限下前 31 次旋转中产生位移的踢墙将小数下落量设为 0.1 格，原地旋转保留余量。完整接受的重力步保留小数，即使刚好落到最后一行也不提前强锁。只有受阻时才查锁定计时器。降到新低补充可重置次数，已经消耗的接地时间由仍可用的成功操作重置。连续原地旋转超过保护次数会额外加速。O 原地旋转可以重置时间，几何搜索无需重复四个方向。这里校验的是指定第三方版本和本地输入模型。

读旧录像、从旧录像换招及重搜时，`Handling::legacy_fall` 保留旧时钟。不要直接替换 JSON 版本号。复现历史选招还需要当时的引擎和搜索设置。见[单手物理核对](tetrio-s2-vs.md#单手物理核对)和[旋转回归测试](../tests/s2_rotation.rs)。

## 多手决策

[搜索实现](../crates/games/tetrio/src/planner.rs)使用 `Position::plan`。默认束宽 24，深度 5，最多 4 线程按父局面分块，按原顺序合并和稳定排序。空 Hold 首次用掉两个队列元素，已有 Hold 时交换只消耗一个。预览不足时缩短到可以公平比较的深度。Hold 成本按一帧估计。无可生存到搜索深度的候选返回 None。

每个候选复制当前[裁判](tetrio-s2-judge.md)，按真实模拟帧结算 B2B、REN、释放分包、抵消与垃圾上升。搜索期间假设玩家 0 没有新的对手攻击。用 `scenario` 给已知待收包估算洞位，分次上升的同包保持同洞。该估算不读取未来随机数。实际对战适配器仍需从双方同帧事件与观测盘面更新状态。

- `Policy::Immediate` 与 `Policy::Surge` 都累计实发、抵消、升行和时间成本，并在每层剪枝时评估高度、空洞、凹凸与待收风险。
- Surge 额外给尚未断掉的 B2B 和已蓄储备估值，仅在当前搜索边界计一次。待收多或盘面高会降低储备估值，鼓励尽快兑现。只有裁判真正判定断链时才有释放包。权重是手工设定的启发式，未训练。
- 每次只执行选中计划第一手，使用 `Position::play_path` 验证并提交本地状态，向前消费 `Turn.consumed` 个块，再补齐预览。无效路径不会修改局面。不能把整条预测当作后续实际对局。

新增的 [Tactical、Triple 与双人调度](tetrio-s2-tactics.md) 继续使用上述输入校验和裁判。默认 Search 保持 Surge。

## 同袋序对照

本地 Release 示例用种子 1–16，每种策略每个种子 140 块，均完成 2,240 次锁定。没有对手发包。比较固定块数下的净发出总量，无法据此推断胜率、真实 APM 或联赛表现。

| 策略 | 净发出 | 其中 Surge 释放 | 出现释放的种子 |
|---|---:|---:|---:|
| Immediate | 675 | 8 | 2 / 16 |
| Surge | 779 | 108 | 13 / 16 |

Surge 多发 12 组，持平 1 组，少发 3 组。种子 16 从 44 降到 28 且未能蓄到 ×4。固定种子 42 单独用于演示，不在上述统计内。第 21、26、30 手分别存 4、5、6 行，第 37 手普通三消释放 2+2+2，再发普通攻击 2。单线程和四线程该例消行日志一致。

```sh
cargo build --release --offline --locked --example tetrio_s2
for seed in $(seq 1 16); do
  target/release/examples/tetrio_s2 "$seed" 140 4 | grep 'locks '
done
```
