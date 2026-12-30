# 跨版本回归

从仓库根目录运行。只需要 Python 3.9+ 和本地标准版引擎，不依赖网络、外部对手或原研究工作树。

```sh
cargo build --release --locked
python3 -B benchmarks/regression/check.py
python3 -B benchmarks/regression/check.py --repeat 5 --report target/regression-01.json
```

`--engine 路径` 可指定其他可信的本地构建。`--baselines 目录` 改用该目录下的 `jstris-vs/tetrisbot`、`tetrio-s2-vs/tetrisbot` 和 `tgm-steam/tetrisbot` 三份独立引擎。回放在临时目录中生成，报告路径必须是新文件。任何比对失败或命令异常都会返回非零。

另验 Jstris 原生与浏览器的握手、建议、计时和取消。这个检查沿用 [Worker 测试](../../browser/test-worker.cjs)，指定默认构建，需 Node.js 和 Rust 的 wasm32-unknown-unknown 目标。

```sh
python3 -B browser/build.py
python3 -B benchmarks/regression/check.py --wasm
```

## 固定的行为

[冻结值](reference.json) 取自 2026-12-29 三份独立工作树的源文件副本，均基于 `2b0b562` 并含当时未提交内容。Rust 1.88.0，macOS arm64，release 默认特性、单线程、不设搜索时限。每个 `source_sha256` 来自 Cargo.toml、Cargo.lock 与 src 下所有 .rs 文件的相对路径到 SHA-256 的映射，按键排序、紧凑 JSON 编码后再算 SHA-256。该标识仅描述本次原生构建的源码范围。版本号不足以区分这三份源码。

| 方向 | 固定请求和预期 | 逐手比较 |
|---|---|---|
| Jstris | TBP 握手、Hold I、补块、stop 和带分数时钟及垃圾包的 spin-180。当前构建精确检查改名后的身份和新增的 aotaka_request_id、tm_preview、tm_route，独立基线沿用原握手。版本字符串允许不同 | 8 × 2 对 greedy，种子 42 和异或 0xD1B54A32D192ED03 后的供给，按行核对完整 TMR |
| TETR.IO S2 | v2 动作 18，tactical:allspin，6 × 2，挖两行，净送一行 | 同种子 42 交换 tactical:allspin 与 surge，3.25 PPS，240 帧，核对动作、盘面、结算、汇总与候选诊断 |
| TGM | [按键输入](requests.jsonl) 取自 examples/tgm-stream.jsonl 前三行，核对 Match、Mismatch、Replanned 及下一帧按键 | 种子 42，6 × 2，SHIRASE 按键模式 12 块及 SHIRANUI 每轮 120 帧的双向 BO3，核对路径、时刻、双方盘面和结算 |

每份新回放先交给对应裁判重建并核对摘要。对确定性内容按紧凑、排序后的 JSON 做 SHA-256 比较。仅移除墙钟耗时和已经通过验证的、含耗时的 TGM 校验值，保留模拟时间、预算和节点数。时限搜索、后台调度和真实设备输入另测。若指纹变化，先对照旧版查看首次分歧，不从待测构建自动刷新预期。

## 历史样本

[fixtures](fixtures/) 中保留六份未经重新选招的本地记录。校验原字节后逐一复验，再在同一路径写入篡改后的副本，要求裁判拒绝。Jstris 将首次记录的攻击量从 0 改成 9，S2 将首次结算的消行数加一，TGM 改动初始累计消行。以下路径相对于各研究工作树的 target 目录。

| 样本 | 原记录 |
|---|---|
| Jstris v1 | `experiments/strength/cc2/2-tactics/634203-0.tmr` |
| Jstris v2 | `experiments/limits/616305.tmr` |
| Jstris v3 | `experiments/strength/cc2/3.25-spin/634326-0.tmr` |
| S2 v1 | `experiments/rates-before/5.json` |
| S2 v2 | `experiments/v2-smoke.A8duAN/reference.json` |
| TGM trace v1 | `tgm-win/unpacked.e4lJWM/本地 验证/Tetrisbot-TGM-Rounds-Win64/sample-grade/srs-target-42.jsonl` |

## 耗时基线

`--repeat` 只重复固定计算量命令。报告保留每次墙钟毫秒、命令、引擎和轨迹指纹。耗时含进程启动与写记录，不含随后单独复验，不能当作逐手延迟或胜率。以同机、同构建参数复测为准，CI 不设通用毫秒门槛。

首次整合前，以上平台连续 5 次的中位数为 Jstris 两腿 32.495 / 13.909 ms、S2 两席 33.900 / 33.799 ms、TGM 单人和对战 8.425 / 32.528 ms。仅用于同环境的粗略量级核对。
