# 双席手工权重优化

[离线入口](../../../tools/lab/optimize.py)读取 Jstris、TETR.IO S1 和 S2 的双席 TOML，由引擎解析配置。只更新候选参数，不改默认配置、不自动晋升。PSO、SPSA、CMA-ES 需要 Python 环境已有 NumPy，遗传搜索和配对对局仅用标准库。

## 运行与恢复

在仓库根目录运行。第一次使用新目录，恢复时保留同一个引擎、配置、优化器、参数顺序、总轮数和种子设置。下面是短局检查，可用来验证恢复路径。实际调参应给足对战时长，并将晋升和留出种子放在调参范围外。

```sh
cargo build --release --locked
python3 -B -m tools.lab.optimize --match-config config/matches/s2-selection.toml \
  --optimizer spsa --start 1000 --seeds 1 --rounds 2 --frames 120 \
  --out target/tune-s2 --stop-after 1
python3 -B -m tools.lab.optimize --match-config config/matches/s2-selection.toml \
  --optimizer spsa --start 1000 --seeds 1 --rounds 2 --frames 120 \
  --out target/tune-s2 --resume
python3 -B -m tools.lab.optimize --match-config config/matches/jstris-pc.toml \
  --optimizer genetic --population 3 --start 2000 --rounds 2 --guard-tsd \
  --out target/tune-j
```

- `--seed` 是优化器内部随机种子，默认 7。`--start` 是对战供给起点，默认 1000。每轮取连续的 `--seeds` 个新种子，每个种子都交换双方座位。PSO、CMA-ES 和遗传搜索的 `--population` 默认 8。两席使用相同的 `--pps`，默认 2。Jstris 禁止指定帧数，两季不指定时沿用本地 1200 帧。
- `--fields` 接受逗号分隔的手工评分项，默认 `covered_depth,counter_cancel,rush_sent`，其余可选 `floor,above_floor,jeopardy,tetris_wait`。优化器以 0 到 1 的坐标工作，执行时线性变换到 −100 至 100 并取整数。首轮中心取左席已解析权重。
- 不允许 `force` 和墙钟截断。每次换席把引擎解析后的策略及独立权重文件写到临时目录，重新解析并核对双方策略、资产、资源、规则和限制。Jstris 用 `frames` 复判，S1/S2 读取 `play` 已核验的判决。每局按候选视角计胜 1、负 0、和 0.5。调参将时限截断计 0.5 并单独记录 `limit`，净送出差 `net` 仅供分析。
- 每轮完成后原子替换 `state.json`。其中 `tuning_seeds` 是已完成轮次用过的种子，`history` 按轮保留候选、检查拒绝项和逐对反馈，`best.overrides` 是可在原双席模板上使用的 `left.scoring.*` 参数。示例为 `--set left.scoring.floor=-2`。恢复时核对内容校验和、规则、配置摘要、二进制摘要、优化器、轮次和种子；仅支持本工具的检查点，未完成的一轮从头重跑。不要同时向同一目录写入两个任务。
- `best.mean` 和 `evaluations` 沿用各算法内部的推荐口径。遗传搜索按当代对战计数，Nana 优化器按批次更新推荐证据。它们不能代替独立对战胜率。

## 已复用的实现与适配边界

| 来源 | 接入 | 差异 |
|---|---|---|
| [Nana](https://github.com/Nightcrab/nana/tree/3cb49c6cc680f07282382de2862f1aa656d9afa1/tuner) | 按 [MIT 许可](../../../tools/lab/optimizers/LICENSE)复用并将[接口](../../../tools/lab/optimizers/contract.py)从工厂拆出，保留 [optimizer.py](../../../tools/lab/optimizers/optimizer.py)、[pso.py](../../../tools/lab/optimizers/pso.py)、[spsa.py](../../../tools/lab/optimizers/spsa.py)、[cmaes.py](../../../tools/lab/optimizers/cmaes.py) | 统一调用 `ask`、`tell`、`best` 和 `state`。左席候选面对原右席，每轮使用同一批供给，SPSA 关闭初始随机偏移并重新评估当前推荐 |
| [Cold Clear](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/optimizer/src/main.rs#L54) | `genetic` 让左席克隆互赛，得分平方加一作为父代采样权重，逐坐标选父母 | 本地独立实现。保留前五，小种群至少留一个新成员名额，每个子代坐标有 10% 概率重新抽样。互赛不使用右席作为对手 |
| [KasugAI](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/arena/src/bin/tune.rs#L531) | 复用 [MIT 许可](../../../third_party/kasugai/LICENSE)下的 TSD 棋盘、Hold 和可见序列。SPSA 正负扰动面对同一对手、同种子和相同换席顺序 | `--guard-tsd` 仅在 Jstris 的实际配置宽深上，通过本地 TBP 检查无对手快照时的首手为完整 T 旋且原攻为 4。未复制 PPT2 的三档宽度。基线失败时中止，候选失败时不参赛，以 −1 惩罚反馈且禁止成为推荐 |

## 验证边界

`python3 -B -m unittest tools.lab.test_optimize` 检查互赛计分和精英保留、正负同源与护栏、覆写范围、检查点损坏和配置偏移、三种 Nana 优化器恢复后的下一批及更新状态。在 12.8 集成引擎上，用种子 1000、1001 和每轮一个新种子，执行两轮中途暂停再恢复，随后用新目录连续运行两轮。四种算法的检查点逐字节一致。S2 用 SPSA、S1 用 PSO，各 120 帧。Jstris 用带 TSD 检查的遗传搜索和 CMA-ES，各 0.25 PPS。种群数取 3。每种执行方式合计 58 局，其中 55 局到时限，结果仅用于验证执行和恢复，不说明强度。
