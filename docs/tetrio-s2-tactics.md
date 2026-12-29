# S2 对战与定式选择

本轮在 M15 的 0.14.0 工作副本里增加两种实验策略。原有 `Search::default()` 仍为 Surge。最可靠的发现是保留可兑现的 T 槽和井并配合开局搜索后，组合策略的净发送明显增加。各项改动的独立贡献还没有分离。双人样本大部分只打到时间上限。

## 复盘 Gohan

从 [Triangle 测试集](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/test/data/replays.tar.gz) 的前 160 MiB 中读取 1,476 个完整文件，按 [5HAN 的固定账号 ID](https://ch.tetr.io/u/5e9d4eec530bc13f9fdcd2c0) 匹配，录像当时的名字为 MANOSABA。共 7 场联赛、73 个不同种子，日期为 2026-03-26 至 04-06。用同一版 [Triangle 回放驱动](https://github.com/halp1/triangle/blob/c52b684cc490ee4f1f0800a70d64e8a06b41b6d2/test/engine/replay.ts) 逐帧重演双方交互事件和该账号按键。73 局的落块、消行、原始攻击、净发送分别与记录一致。没有逐格官方真值，以下地形来自第三方重演。未依据视频猜测按键或选手动机。

- 11,451 次落块中共 3 次 PC。3,164 次有消行的落块中，1,042 次达到 REN 1 或以上，136 次达到 REN 4 或以上。151 次 Surge 释放中，85 次单消、51 次双消、15 次三消。单消能释放大包，不能仅按单消本身的基础攻击把它剪掉。
- 38 局以 T 旋三消开火，29 局发生在第 14 手。9 局第 7 手首消 T 旋单消，9 局都在第 14 手接 T 旋双消。这是所选记录内的频次，无法推出固定决策或全局最优。
- 第 239 份记录的第 1、5、10 局分别以 `OZJTSLI`、`JSZOITL`、`OTSZIJL` 开始。前三个实际落块分别为 OJZ、JSO、OSZ。首袋第 6 手后均留下同一槽。第二袋可以用不同的 J/L 顺序和位置搭出相同的 T 入口。第 10 局期间还接入垃圾，所以下图只画上方结构。

```text
首袋收 T 之前   第二袋 J 先落    第二袋 L 先落
               I.........      I.........
               IOO.......      IOO.......
.Z........     IOO......Z      IOO......Z
ZZ.......I     I#...LLLZZ      I#...JJJZZ
Z......LLI     ###.SLJJZ#      ###.SLLJZ#
OO.SSJJJLI     ###.SSJ###      ###.SSL###
OOSS...JLI     ####.SJ###      ####.SL###
```

`#` 为上一袋残形。直接迁移的是目标占格与收尾条件。按键、Hold 和实际落块顺序交给本地物理搜索。模板取自这批记录，下文同序复盘是样本内检查。

## 其他 Bot 的取舍

| 实现与版本 | 已核对的机制 | 本地决定 |
|---|---|---|
| [Cold Clear 初代模式](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/mod.rs#L164-L207) 与[桌面调度](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/desktop.rs#L142-L160) | 普通和 PC 循环模式共用池。[PC 模式](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/modes/pcloop.rs#L44-L69) 需要较长已知队列 | 联赛只看当前和五个预览，先限制在可见深度内 |
| [Zetris 启动](https://github.com/mat1jaczyyy/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L516-L567) 与[线程控制](https://github.com/mat1jaczyyy/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Bot.cs#L825-L857) | 非危险且 PC 开关满足时并行启动 MisaMino 与 PC 搜索，决定时核对盘面与可走路径。[PerfectClearNET](https://github.com/mat1jaczyyy/PerfectClearNET/blob/3dfcd598afc3c435d9ccec4f07d12a7fd59ed1d9/PerfectClearNET/sfinder-dll/main.cpp#L32-L60) 另有可调池，两个仓库的具体依赖版本未锁定 | 目前每手同步重搜，暂不加独立常驻线程。若有背景思考时间，可在相同线程与截止时间下测并行解题和过期取消 |
| [S2 Bot Lab 实验评价器](https://github.com/61bi-234469/s2-bot-lab/blob/b4b44efaf7e312708b146d62d00dcfdb70391b75/bot/cold-clear-2-s2/src/s2_eval.rs#L254-L270) 与[分类代码](https://github.com/61bi-234469/s2-bot-lab/blob/b4b44efaf7e312708b146d62d00dcfdb70391b75/bot/cold-clear-2-s2/src/f14_compat/mod.rs#L307-L354) | 对同次消行重算无连击和无 B2B 的攻击差，另检查 Mini/TSS 后的 TSD。与[上游 CC2](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/bot/freestyle.rs#L133-L158) 的简化连击奖励不同 | 本地只给连击保留分支。最终按 S2 裁判实际抵消、发送、升行和储备比较，没有把倍率再计一次 |

## 搜索和双人时钟

- [开局](../crates/games/tetrio/src/planner/opening.rs) 有 3 个首袋目标和 5 个第二袋目标，支持镜像。Tactical 依次尝试快 TSD、TSS、TST 底座。Triple 将底座提前。选取第一条经验证的可行路线参与束搜索，允许更好的其他路线胜出。整块占格、已放数量、按键可达性和最后旋消级别均需匹配。已接入垃圾、残形不同或收尾手前有来袭时退出。首袋底座不承诺未知的第二袋一定可用。
- 袋首已知六种且 Hold 为空时可以推断第七种。若最后的 T 在 Hold 内且交换对象尚不可见，只验证 T 的几何和时间，不构造未知块。每次只执行第一手。定式估值只加在搜索边界，实际消行由裁判结算。手调参数没有训练。
- [分支保留](../crates/games/tetrio/src/planner/tactics.rs) 在默认 24 宽内保留前 15 名，其余最多 6 个浅盘 PC 候选、3 个连击候选，未用名额回填。按四行以内的体积、最高点及满列分隔后的空格余数筛 PC，属于必要条件过滤，不能保证穷举全解。另对低盘可见 T/I 的近成型槽和井估值，最后仍以逐帧路径为准。所有分支使用同一批分层工作线程。
- [对战](../crates/games/tetrio/src/battle.rs) 同袋序独立消费，双方只在自己新块出生时重新规划。每手先重放路径，到最早锁定帧时由一个 Duel 同时结算所有该帧事件。搜索洞位不回写，实际洞位使用独立随机流，按接收方及包身份保留拆包洞位。暂用每个新包均匀抽洞，未精确拟合换洞规则。深搜无解先缩至一手，必要时只验证当前块，让实际升行决定下一块能否出生。无解单列。
- 帧数由模拟输入决定，未加人为 PPS 限速和计算延迟。没有预测对手未来动作。trace 为按锁定帧的诊断记录，未接入 Jstris 观战器或完整回放文件校验。裁判假设见[规则说明](tetrio-s2-judge.md)。

## 同条件对照

Release，默认 24 宽、5 手、4 个工作线程上限、当前块和五预览、单块 48 输入帧。未设置相同墙钟截止时间，不能推断固定实时预算下的强弱。

### 单人输出

种子 101–116，每局 140 手，每种 2,240 次锁定。三者都完成所有锁定。表中时间为各局搜索、首手复核与日志写入总耗时除以手数后取 16 局中位数，受本机并发负载影响。

| 策略 | 净发送 | 已释放 Surge | PC | Full 旋消 | 四消 | 每手耗时 |
|---|---:|---:|---:|---:|---:|---:|
| Immediate | 622 | 24 | 24 | 14 | 4 | 7.09 ms |
| Surge | 851 | 126 | 24 | 17 | 5 | 6.91 ms |
| Tactical | 1,537 | 253 | 36 | 157 | 19 | 7.34 ms |

Tactical 对 Surge 在 16 个种子均多发，合计增加 80.6%。上述 PC 数不能单独证明保留 PC 分支的贡献。专项测试还构造了一个局面，先用 L 单消再 I 四消，第二手 REN 1 实发 5 行。只剩一手且有到期垃圾时，优先用 I 抵消 4 行。

### 双人实发

种子 201–212，每个种子交换两边各打一局，每局上限 1,200 输入帧。按当前操作模型约 20 秒，实际每秒落块明显快于通常人类对局。Tactical 在 24 局净发送均较高，2 局对手出生碰撞，22 局到时，没有搜索无解或双杀。不能把发送领先当作胜局。最初 202 号 Surge 在左侧时于第 1,043 帧无解，加入只看当前块的最后回退后重跑，该帧及以前事件完全相同，第 1,049 帧确认出生碰撞。其余样本未触发旧的无解分支。

| 策略 | 锁定 | 原始攻击 | 抵消 | 同帧对冲 | 实发 | 升行 | PC | TSS / TSD / TST |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Surge | 6,494 | 2,941 | 1,876 | 22 | 1,075 | 1,263 | 13 | 46 / 28 / 0 |
| Tactical | 6,312 | 4,045 | 827 | 22 | 3,196 | 242 | 37 | 133 / 304 / 0 |

前 14 块开局额外抵消使部分行数不等于简单相减，守恒式还需在原始攻击上加额外抵消。

### 用 73 组实战块序比较开局优先级

两组只切换首袋目标先后。每手重搜，均无对手，不能与 Gohan 实战的攻防量直接比较。表中累计发送含全消和释放。

| 截止手数 | Tactical 发送 | Triple 发送 | Tactical 的 TST | Triple 的 TST |
|---|---:|---:|---:|---:|
| 7 | 172 | 80 | 0 | 0 |
| 14 | 482 | 403 | 1 | 13 |
| 21 | 861 | 905 | 2 | 22 |

第 14 手快攻多发 26 局、少发 5 局、相同 42 局。到第 21 手，三消优先多发 20 局、少发 14 局、相同 39 局。在 Gohan 第 14 手首消 TST 的 29 局中，Tactical 有 1 局同样选择，25 局提前用 TSS 或 TSD 开火。三消优先使槽形更常兑现，仍有不少未学到的底座变体。把首攻延迟纳入评价时，至少要看到第三袋。

### 种子偏差与短局复查

本地兼容生成器沿用 M15 的线性同余序列。相邻整数使第一次洗牌抽样相关。101–116 首袋末块全为 O，201–212 与 301–316 全为 T。这会影响开局覆盖。保留原基线便于复验，再用 `(i × 2654435761) mod 2^32` 补充。后者 16 个首袋末块为 7 个 S、6 个 T、2 个 O、1 个 Z，仍未均匀覆盖。以下都交换位置，每个种子两局。

| 实验 | 局数 | 每局帧数上限 | 左列策略合计实发 | 右列策略合计实发 | 左列多 / 平 / 少发 |
|---|---:|---:|---:|---:|---:|
| Tactical 对 Surge，i 为 1–8 | 16 | 600 | 1,067 | 389 | 15 / 0 / 1 |
| Tactical 对 Triple，301–316 | 32 | 300 | 0 | 0 | 0 / 32 / 0 |
| Tactical 对 Triple，i 为 1–16 | 32 | 300 | 336 | 165 | 10 / 20 / 2 |
| Tactical 对 Triple，定向首袋 | 12 | 300 | 206 | 185 | 5 / 2 / 5 |

这批短局全部到时。301–316 双方原始攻击各 1,300 行，全部同帧对冲。定向样本取 73 组中两策略前七手棋盘有差异的袋序，再从 1 向上找前六个不同首袋匹配的本地种子，得到 528、701、842、847、1006、1151。后续袋序不同。该组只用于观察分歧，不是随机验证集。

Tactical 更适合作为下一轮对战基线。Triple 在安静环境下第三袋的累计发送值得继续研究。比较两者需控制首袋分层、对手首攻时间、决策截止时间与残局样本。现有配对数据不能证明三消优先普遍更强，也不足以估计长期胜率。

## 复现

在本工作树下运行。每个双人命令输出一行 JSON，加 `trace` 保留每次锁定后的位棋盘、按键、攻击和垃圾行标记。用同一个种子互换策略，各自获得另一侧的垃圾洞位流。

```sh
cargo build --release --offline --locked --bins --examples
./dev verify
for n in $(seq 101 116); do target/release/tetrisbot --threads 4 tetrio-s2 "$n" 140 | grep ' locks '; done
for n in $(seq 201 212); do
  target/release/examples/s2_duel "$n" 1200 4 tactical surge
  target/release/examples/s2_duel "$n" 1200 4 surge tactical
done
target/release/examples/s2_duel 202 1200 4 surge tactical trace
```

### 复核原始样本与定式

可选的独立研究步骤使用 Bun、msgpackr 和 chalk。普通 Rust 构建不依赖它们。将 Triangle 的指定版本解包到新的临时目录，在副本里导出回放测试的三个辅助函数。原始数据只在本地读取，不提交或上传。截断的 gzip 会在末尾报缺少尾部，先检查已取满 167,772,160 字节，仅处理完整条目，核对最后的文件数和统计。下载与解压需要额外磁盘和内存。

```sh
rev=c52b684cc490ee4f1f0800a70d64e8a06b41b6d2
work=$(mktemp -d)
mkdir "$work/triangle"
curl -fsSL "https://codeload.github.com/halp1/triangle/tar.gz/$rev" | tar -xz -C "$work/triangle" --strip-components 1
base="$work/triangle/test/engine"
sed -e '/import { pack }/d' -e '/^const runThrough/,$d' "$base/replay.ts" > "$base/read.ts"
echo 'export {Engine, findRounds, convert, splitFrames}' >> "$base/read.ts"
cp scripts/s2_replay.ts "$base/analyze.ts"
npm install --prefix "$work" --ignore-scripts --no-audit --no-fund msgpackr@1.11.5 chalk@5.3.0
curl -fsSL -r 0-167772159 "https://media.githubusercontent.com/media/halp1/triangle/$rev/test/data/replays.tar.gz" | head -c 167772160 > "$work/league.gz"
test "$(wc -c < "$work/league.gz")" -eq 167772160
gzip -dc "$work/league.gz" | bun --no-install "$base/analyze.ts" > "$work/openings.jsonl"
for mode in tactical triple; do
  target/release/examples/s2_openings "$mode" < "$work/openings.jsonl" > "$work/$mode.jsonl"
done
```

[提取脚本](../scripts/s2_replay.ts) 输出每局的块序和前 14 手盘面，约定底行在前。[策略对照](../examples/s2_openings.rs) 对每条序列运行 21 手，独立限制每手可见范围。计算累计攻击时对每条记录的 `locks` 截取前 7、14、21 项，再分别累加其中的 `sent`。对实战首消前的盘面归纳模板时，先去掉已抬升的底行数，再逐手取占格差。已消行的盘面不能直接用占格差还原落点。
