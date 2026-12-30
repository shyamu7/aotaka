# 15.B / 15.C · 全消续接与定式可达性

## 生效条件

[配置文件](../../config/styles/campaign.toml)使用 `strategy.pc_chain` 和 `strategy.book_mirror`。连续全消还要开启 PC 和 `pc.allow_continuation`，镜像与定式后继检查受定式权限、家族白名单和章节排除约束。额外探索在没有墙钟和父节点上限时才进入。来袭、阶段、实际输入和时钟由游戏适配器另行判断。完整五手两行 PC 需要至少五手有效搜索深度，六手上限仍受当前可见手牌限制。

| 路径 | 何时使用 | 调用方 |
|---|---|---|
| 共享全消候选 | 本轮合法且目标矩形可装入 PCF 六行位板 | [Jstris](../../crates/games/jstris/src/search/configured/strategy.rs) 和 [TETR.IO](../../crates/games/tetrio/src/planner/strategy.rs) |
| 原生并行候选 | 对局给出至少两个线程，配置席允许额外全消求解 | [独立工作线程](../../crates/engine/src/resources/worker.rs) |
| ZXCL 边界值 | 显式加载固定版本的本地数据，采用 Jstris180，余袋和全部候选的重置状态均有效 | [终局期望](../../crates/engine/src/resources/boundary.rs) |
| 定式路径检查 | 走增强定式查询，在初选和后继排序时使用本地规则 | [后继排序](../../crates/engine/src/resources/ranking.rs) |

## 15.B　当前路线与下一轮

[连续全消查询](../../crates/engine/src/resources/chain.rs)保留至多 16 条当前 PCF 候选，再按剩余 Hold 和队列游标对重置状态去重。每条返回路线都停在当前全消。游戏适配器重建每一步的合法动作，检查落格、储备、队列消耗和末盘。`first` 使用排在前面的可行解，`fastest` 或 `attack` 仍可按执行时间或攻击重新选择。

- `two_line_hits / two_line_total` 表示接续两行硬降解的覆盖。最多补三次抽取，按剩余七袋无放回枚举，跨袋会恢复满袋，最多 210 种。`dpc_hits / dpc_total` 表示 DPC 前两手图谱覆盖。两个分母可以不同。分母为零表示未计算，不能解读成不可能。默认先比较两行覆盖，再比较 DPC。覆盖的分子允许各个条件块序各自选择最合适的合法几何解，不能声称存在统一的隐藏块序策略。
- [预求解表](../../crates/engine/src/resources/prefetch.rs)按 Hold 占用和六个有序方块缓存。余序足够时，五手两行硬降几何解可以在本轮尚未执行完时先求出。`next_pc_ready` 表示该候选已有完整可见供给的预解。下一次查表仍要求观测到空盘、相同有序手牌和足够的搜索深度，之后照常走当地验路。每个线程最多缓存 64 条完整手顺和 4096 个成败标记。依赖假设补块的结果只缓存成败。线程切换、驱逐或未命中时重新计算。
- 例如十列位板 `1 1 1 0 0 0 0 1 1 1`，Hold 为 I，可见 `LJTOLJ`。用 I 消掉单行后，下一轮 Hold 为 L，已有五个可见块 `JTOLJ`。回归先检查当前路线只含一手，再检查实际空盘新预览 `JTOLJZ` 能复用几何见证。换 Hold、调换顺序或深度降为四手时不得直接使用该路线。
- 独立 PC 线程参考 [Zetris 的提前求解](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L715)。原生调用线程按需复用一个后台线程，等待队列容量为 1。另一条执行路径可以同时处理首层或定式。取结果时核对棋盘、Hold、有序预览、余袋、深度、候选上限、DPC 权限和 Jstris180 模式。失配或未取用的任务发出取消信号并等待回收该工作额度。PCF 只在组合边界支持部分中断，不能保证单次枚举的固定延迟。任务提交失败或线程不足时使用同序同步查询，WASM 不创建此线程。

## 可选的 ZXCL 重置价值

[ZXCL 的数据格式与期望](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/values.rs)按 Hold、剩余袋掩码及六块有序队列索引。这里按 `IJLOSTZ` 的独立序号计算有序状态在 1,120,140 条记录中的位置，直接读取压缩的 12 位值。每条当前解的终点按公开余袋枚举缺少的队列元素，最多补六块，共至多 5,040 条等概率条件序列。重置时 Hold 为空则把当前块视作储备选项，其后的队列用于求值。这种等价只用于比较供给，不能产生操作指令。

`boundary.states` 记录完整求值的条件序列数，`boundary.mean_q12_milli` 是 12 位码均值乘以 1,000 后四舍五入的整数。固定量化表的值与码呈正线性关系，按其排序，同分沿用默认覆盖顺序。该值不表示百分比、攻击或当前对战胜率。若任一候选无法完整求值，所有候选一同回退到默认排序。这里只给有限 PCF 候选接入终局价值，没有移植 [ZXCL 完整多块序搜索](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/engine/value_search.rs)。

[上游说明](https://github.com/muse918/zxcl-pc-jstris-tbp/tree/a4964a36a7cc5b1a54d83c080097b487c880fe48)适用于 Jstris180、七袋与无来袭的连续全消。未确认该版本提供值表再分发许可，仓库不包含原表，默认构建不读取外部数据。若有权使用对应版本的本地文件，可用下面的命令在独立目标目录复核。显式启用会把值表内容编入本地构建产物，勿将该构建当作默认可分发产物。

```sh
# ZXCL_ROOT 指向已经取得的上游 a4964a36 本地目录。
mkdir -p target
python3 - "$ZXCL_ROOT/data/values.zlib" <<'PY'
from pathlib import Path
import hashlib, sys, zlib
raw = Path(sys.argv[1]).read_bytes()
assert hashlib.sha256(raw).hexdigest() == "de9295165d50289d7ad54f50d2ff91c553b80362f30340bc16ec6ef1946321e1"
Path("target/zxcl.local").write_bytes(zlib.decompress(raw))
PY
AOTAKA_ZXCL_VALUES="$PWD/target/zxcl.local" cargo test --offline --locked --release -p aotaka-engine --target-dir target/pc-local
```

[构建入口](../../crates/engine/build.rs)核对解压文件的绝对路径、长度 1,680,234 字节与 SHA-256 `b85157a00da71ecd6cde5dd3b409bbd46165aa1920eb93941c75419c10604670`，拒绝错误或损坏的数据。值表摘要单列于允许 180° 的 Jstris 配置快照，定式摘要保持独立，普通 Jstris 和两季回放不受装表影响。

## 15.C　定式后继过滤

参考 [KasugAI 的后继可达性检查](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/opening.rs#L672)。正反图均在游戏坐标系里检查根落点，收到已通过的首步后再逐边检查同族同章节后继。只有通过回调的边可以计入后继进度，包括完成定式的最后一边。后继不可达时，首步仍可独立保留，但该后继的进度归零。整个排序超过额度时放弃不完整的排序，仍保留经过授权和可达性过滤的首步。

Jstris 的 `checked_opening_hints` 在单次查询内按棋盘和提示缓存路径结论。TETR.IO 的 `checked_opening_lines` 另外传递已走的前缀与从根开始的队列，用于检查 Hold、时钟和后续出生。镜像查询会还原棋盘、四格坐标、块型及条件队列。根检查永远只收到真实观察，条件补块只影响后继评分。定式图谱仍采用既有 Cold Clear 和可选 KasugAI 数据。

## 复验

```sh
cargo test --offline --locked --release -p aotaka-engine
cargo clippy --offline --locked -p aotaka-engine --all-targets -- -D warnings
cargo check --offline --locked --release -p aotaka-engine --target wasm32-unknown-unknown
```

独立资源工作树中，默认构建和加载本地 KasugAI 与 ZXCL 的构建分别通过 80 个引擎单元测试、4 个导入测试、严格 Clippy 与 WASM 编译检查。对同尺寸值表修改一个字节，构建按预期拒绝。测试覆盖真实空盘条件、未知补块不得提供动作、线程失配与取消、可选量化表序号、5,040 种余袋期望、定式后继失效与镜像还原。没有据此推断实际延迟或胜率收益。
