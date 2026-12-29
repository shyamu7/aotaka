# S2 离线旋转和按键路径

[专项测试](../tests/tetrio_s2.rs)通过 `tetrisbot::games::tetrio` 调用[移动模块](../crates/games/tetrio/src/movement.rs)和[裁判](tetrio-s2-judge.md)。S2 使用项目已有的 Board、Piece、Spin，独立处理按键和攻击结算。

## 复现

在任务工作树根目录运行以下命令。

```sh
cargo test --offline --locked --test tetrio_s2
cargo test --offline --locked --test tetrio_s2 zen_bag -- --nocapture
./dev bench s2-movement
```

[Zen 实测](tetrio-s2-zen-bots.md)的前六块按锁定顺序重放，得到相同盘面。第七块 T 有两条耗时相同的 Full 单消，都发 2 行。下表的时间是模型估算。只在网页手动观察过第一条路径。

| 动作 | 占格 | 默认成本 |
|---|---|---|
| `CRRSCH` | (5,1) (6,0) (6,1) (7,1) | 6 帧 |
| `RRCSFH` | (5,1) (6,0) (6,1) (6,2) | 6 帧 |
| `CRRCH` | (5,3) (6,2) (6,3) (7,3) | 5 帧，无消行 |

L、R 左右一格，C、A 顺逆时针 90°，F 直接旋转 180°，S 瞬间软降到底，D 软降一格，H 最后硬降锁定。S 和 D 对应不同设置。回放拒绝无效按键、碰撞、重复硬降和没有终止 H 的路径。未移动的 H 保留末次旋转，有实际位移的 H 清除旋转证据。

## 旋转与搜索

- 采用已有 10×40 棋盘和出生锚点 (4,20)，左下为原点，朝上为正。I 以相对锚点 (+0.5,−0.5) 旋转。O 不扩展原地旋转。已满行、越界占格、标在空行的垃圾或出生冲突会拒绝生成。
- [踢墙表](../crates/games/tetrio/src/kicks.rs)按目标朝向依次试位，优先原位，首个成功即停止。I 单列正反方向次序。180° 直接测试专用偏移。交叉参考 [Triangle SRS+](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/utils/kicks/data.ts#L430-L562) 与 [Cobra](https://github.com/Kixenon/cobra-movegen/blob/acf7e2507b4b950301655c8b1db7c73b20017ba3/src/gen.hpp#L155-L214)。这些是第三方实现，尚未用客户端逐项核实所有受阻踢墙。
- 旋转后先检查 T 三角。三角满足时，朝向两角占用或特定向下两格的斜踢判 Full，其余判 Mini。未满足三角的 T 及其他可旋转块，可按消行前上下左右均不能平移判 Mini。见[官方 All-Mini+](https://tetr.io/about/patchnotes/#chlog_BETA_1_5_0)、[特殊踢墙](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L1102-L1116)和[旋消判定](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/index.ts#L1259-L1300)。
- Dijkstra 按输入成本扩展位置及方向。每次有效动作会替换末次旋转，因此先在所有到达地面的边上判断旋消，再合并相同姿态。最终按占格和旋消等级一起去重，每种保留最低成本路径。搜索用列位图检查碰撞，输出前逐格重放校验占格、旋消和耗时。两者共享踢墙表，重放一致不能单独证明表正确。
- 回归用例包含 I 左右镜像受阻、J 和 T 仅 180° 可达的目标、同占格普通与 Mini 共存、J 的 `LCSASCFH` 两次软降三次踢墙，以及四消后的垃圾来源位图压缩。

## 对接约定

1. 上游按当前盘面创建 `Field { board, garbage }`。每个垃圾来源行 y 设置位 y。Hold 和队列由上游处理。
2. `Field::generate(piece, timing)` 返回所有候选。`Field::replay(piece, path, timing)` 单独检查路径。`Timing::default()` 每次输入 1 帧，允许 F 和 S。设置 `soft_cell_frames > 0` 时只允许逐格 D，按该成本计时。其它输入最低 1 帧。
3. `generate_batch(&[(field, piece)], timing, workers)` 按输入顺序返回结果。1 表示串行，0 自动，显式数量受可用并行度和任务数限制。批次内分块启动线程，外层已有并发时可传 1。适合独立根节点或多局批量测试。
4. `choose_attack(&moves, &duel, start, overhead)` 为玩家 0 在裁判副本里试算，假设期间对手无落块。按 (抵消行 + 实发行) / (固定耗时 + 输入耗时) 最大化，同效率选更快路径，再按候选顺序取首个。固定耗时参与锁定帧计算。已有测试在同盘面分别选出快速普通单消和较慢的 T 旋单消。该启发式只看一手，未评价后续地形、存活、Hold 或长期蓄力收益。
5. 实际锁定时汇总双方同帧事件，调用 `Duel::step`。使用 `Landing.after` 作为消行后的盘面，并按 `Outcome.risen` 补垃圾。洞位分配、顶出处理由上游负责。

本页描述几何路径基线。自动重力、锁定延迟和重置次数、DAS/ARR、按键重叠回放及多手搜索见[逐帧操作和多手搜索](tetrio-s2-planner.md)。成本用于比较几何可达路径，未校准到客户端逐帧操作。未改动[裁判时序假设](tetrio-s2-judge.md)。

## 本机测量

固定种子 6731，160 个合成八行盘面 × 7 种块，默认瞬降，合计 1,120 个任务、27,519 个候选。Release 预热后交替执行各 7 次，每轮计时后都比较全部结果。单线程中位数 34.45 ms，四线程 10.34 ms，约 3.33 倍。测量包含生成和路径重放，不含多手搜索、网页输入或对战。随机盘面用于压力测试，不代表实战分布。
