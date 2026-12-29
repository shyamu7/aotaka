# 联赛 S2 离线裁判 · 第一阶段

[专项测试](../tests/tetrio_s2.rs)通过 `tetrisbot::games::tetrio` 调用[裁判](../crates/games/tetrio/src/lib.rs)。在项目根目录运行 `cargo test --offline --locked --test tetrio_s2`。裁判依赖现有的 `Piece`、`Spin` 和 Rust 标准库，移动模块另用 `Board`。

## 调用约定

每小局创建一个 `Duel::default()`。上层在完成双方动作选择后将同帧事件合并提交。帧号从开局按 60 Hz 计算，允许跳帧。以下为已实现的接口。

```rust
Duel::new(assumptions: Assumptions) -> Duel
Duel::step(&mut self, frame: u32, locks: [Option<Lock>; 2])
    -> Result<[Option<Outcome>; 2], Error>
Duel::pending(&self) -> [u64; 2]
Lock::spin(self) -> Spin
Outcome::charge(&self) -> u32
```

- 无落块传 `None`。锁定未消行传 `Some(Lock::default())`，会断 REN、保留 B2B 并尝试抬升。重复帧、逆序帧或无效计数在修改任一方状态前被拒绝。裁判信任上游的局面与可达性，无法检查所有形状约束。
- 消行事件提供 `lines`、实际消掉的垃圾行数 `garbage_lines` 和消行后、上升前的 `perfect_clear`。来源要随行压缩，普通单洞行不自动算垃圾。
- 仅在锁定时仍有有效旋转证据时提供 `Rotation`。上游传入块型、消行前四向都不能平移一格的 `immobile`、常规 T 三角及踢墙结果 `t_spin`。非 T 传 `Spin::None`。现有只支持 T 旋转分类的落点不足以恢复全部证据。[移动模块](tetrio-s2-movement.md)负责出生检查和 SRS+ 路径。裁判不处理顶出或 Clutch Clear。
- 输出 `combo`、`b2b` 从 `Some(0)` 起计，`None` 为未激活。`charge()` 是本手结算后未乘时间倍率的储备。`released` 是已乘倍率的释放量，已包含在 `raw` 的前三包中，无须再加。全消奖励排在常规攻击后。零值包省略。
- 先用自身各包按 FIFO 抵消旧队列，包括未到期部分。双方剩余攻击逐行对冲后才向对方入队。累计已发采用对冲后的净值。同帧互消不使用开局额外额度。这里是 [Zero Passthrough 的离线近似](https://tetr.io/about/patchnotes/#chlog_ALPHA_6_3_4)，没有模拟网络确认。
- `cancelled` 含开局额外抵消 `extra_cancelled`，`crossed` 只计同帧对冲。`sent` 是净发包。逐手满足 `sum(raw) + extra_cancelled = cancelled + crossed + sum(sent)`。
- 棋盘按 `risen` 顺序插入垃圾行，单次最多 8 行。以接收方、发送帧 `frame`、净发包下标 `index` 标识同一包，跨两手上升时复用同一洞位。棋盘层负责洞位随机数。裁判不向搜索提供未来洞位。

## 可切换的假设

通过 `Duel::new(Assumptions { … })` 选择，三个开关默认均为 false。以下用例在[测试入口](../tests/tetrio_s2.rs)均有独立期望值。

| 开关 | 默认 | 打开时 | 边界用例 |
|---|---|---|---|
| `boost_on_equal` | 前 14 块，待收大于累计实发时双抵消 | 大于等于 | 第 14 块，待收和已发各 4，打 2，分别剩 2 和 0 |
| `boost_once_per_lock` | 每包重新判断双抵消 | 整手只判一次 | 待收 10，已发 7，打 2+5，分别剩 1 和 0 |
| `activate_after_boundary` | 发包后第 20 帧可升 | 第 21 帧可升 | 第 0 帧发 1，第 20 帧空放，分别升 1 和 0 |

依据见[前期研究和公开回放样本](tetrio-s2-research.md)、[官方开局说明](https://tetr.io/about/patchnotes/#chlog_BETA_1_2_0)、[Triangle 队列](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/garbage/index.ts#L157-L290)。时间倍率按帧号直接计算，180 秒后每 7,500 帧增加 1，常规、Surge、全消分别向下取整。按[第三方攻击函数](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/src/engine/utils/damageCalc/index.ts)保留合成 Spin Quad 的 10 行分支。该测试只验证算分，未证明其在 SRS+ 下可达。

本次使用手算事件和预先观测到的分包形态验证，同时检查镜像双方的对称性及攻防行数守恒。尚未把原始按键回放逐帧重演。后续应优先选有相等条件、双包全消和到期当帧硬降的样本校准三个开关。
