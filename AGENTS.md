# Tetrisbot 项目约定

适用于整个仓库。先读当前工作树的 [README](README.md)，用 [Cargo.toml](Cargo.toml) 和 [CLI 入口](src/main.rs) 核对功能与参数。`docs/m*.md` 记录各轮实验，复现前检查相应的二进制、权重和数据是否仍可用。

## 主动调研与能力对标

- 每次研究、设计或改进 Bot 时，都主动联网搜集相关公开资料，无需等用户点名对手、提供链接或再次确认。先查同类 Bot 如何解决这个问题，开发中发现新差距时继续查。已有项目笔记可作线索，仍要核对上游实现和新进展。
- 主动寻找不同路线的强项，范围不限于 Cold Clear、Cold Clear 2、Nana 和 Zetris。优先追到源码的调用入口、默认配置、触发条件和回退路径，结合作者说明、论文与可复现的对局核实。注明来源、版本和适用规则，区分默认行为、可选功能与推测。资料不足时标明未知。
- 例如，研究全消（PC）要查它与主搜索如何调度，是同步求解、切换模式、共享线程池还是独立线程并行，何时启动、取消、选用或放弃结果。研究连击（REN）与火力要查不同堆高、来袭垃圾、B2B 和预览条件下，怎样在续连、即时送出、蓄力爆发、抵消和保命之间取舍。
- 目标是让本项目具备其他 Bot 已验证且适用的每一项优势。逐项对照当前实现，说明已有能力、差距和验证方法。在授权范围内实现并实测，暂未覆盖的列为后续任务，写明原因和复验条件。不同优势发生冲突时，研究按局面切换策略的条件。
- 对照实验统一规则、可见信息、线程和时间预算。用针对性局面验证决策，再用配对对战和延迟数据检查收益与代价。分别报告战术成功率、净送出、存活、胜率和决策耗时中与改动相关的指标，只有实测支持才能声称追平或超越。

## 跨会话研究共享

- Jstris、TETR.IO S2 和 TGM 研究共用本地 Tetrisbot Wiki。开工按 $agent-wiki 的阶段共享流程取 `updates` 快照，读 `brief` 和看板的三个方向页。各会话独立保留游标，选方案、遇到新瓶颈或启动下一轮实验前查 `updates --since "$cursor"`。读完相关变更再推进游标，丢失时重取全量。
- 重要实验、反例、失败路径或明确卡点有可追溯增量时及时整理，按授权用 `capture` 预览并复核后 `apply`，方向变化时更新本方向进度，结束时补漏。并发冲突重读再规划。无增量不写，Wiki 故障不阻塞开发。
- 复用前核对规则、版本、可见信息、计算预算和反例。跨规则结论先作为假设，独立复验后向原主题追加证据与边界，保留旧结论。实现、原始数据与回放留在项目内。

## 引擎与规则

- 先确定目标规则集。Jstris 本地模型的约定见 README。涉及 TETR.IO S2 时先读[规则调查](docs/tetrio-s2-research.md)，再核对当前分支的实现和测试。区分官方说明、回放观测与本地假设，分别处理两套规则的旋转、时钟、攻击与垃圾结算。
- 改落点时同时检查 `src/moves.rs` 的首步动作路径和 `src/moves/frontier.rs` 的后续层枚举。棋盘按列存储，最低位是底格。保留逐格参考实现的独立性，新增边界用例要核对落点和旋消分类。
- 改搜索时只使用当前块、可见预览、Hold 和可推断的袋状态。不要读取隐藏队列。保持 `src/bot.rs` 的贪心基线稳定，将候选策略和权重与基线分开比较。搜索评分不能替代 `src/rules.rs` 的实际结算。
- 改对战时保持 `src/supply.rs` 的块序与垃圾洞位随机流独立。同刻双方先各自结算，再互发新包。回放由 `src/arena.rs` 从种子重建并逐步验证已录动作，不能重新调用 Bot 选招。
- 改 `.tmr` 格式时检查版本兼容性、`src/arena/watch.rs` 和 `scripts/` 中的解析器。用旧回放、新录制和故意损坏的记录分别验证读取、往返和报错。
- TBP 引擎模式下 stdout 每行只写一条 JSON，诊断走 stderr。`src/opponent.rs` 只启动可信的本地程序，校验对手建议，区分弃权、超时、进程故障和正常判负。

## 按改动选择验证

从工作树根目录运行。使用 Rust 1.88+ 和 Python 3。首次执行 `cargo build --release --locked`，缓存依赖后可离线检查。纯文档改动核对路径、命令和差异即可。

```sh
cargo fmt --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --offline --locked --release
python3 -B -m unittest discover -s scripts
```

- 改落点、规则、搜索或协议时，按影响补跑相应的忽略测试。完整回归用 `cargo test --offline --locked --release -- --include-ignored --nocapture`，包含大样本差分、配对对战和 TBP 子进程测试。
- 改回放或 CLI 时，构建后用以下命令验证一局。再次运行请换新文件名。这里的 `battle` 使用双方贪心策略，验证束搜索时改用 `duel greedy`。

  ```sh
  target/release/tetrisbot battle 42 target/smoke.tmr
  target/release/tetrisbot replay target/smoke.tmr
  ```

- 涉及 `attack` 时另跑 `cargo test --offline --locked --release --features attack --target-dir target/offense`，避免覆盖默认构建。
- 改 WASM 或 Worker 时，确认已安装 `wasm32-unknown-unknown`，运行 `python3 -B browser/build.py`，再验证握手与出招。修改 `browser/` 源文件，生成的 JS 留在 `target/` 下。
- 改本地观战页时，先确认有 `target/opponents/cc-tbp`，再运行 `python3 browser/watch.py`，实测新对局、暂停、逐块和拖动。离线 HTML 只能回看。若需网站验证，仅限 Jstris 未登录访客的 Bot 观战，不保存设置、不进入公开匹配。

## 实验与复现

- 新工作树通常没有外部对手，构建方法见 [M2](docs/m2.md)。`target/` 还可能存有对手、历史基线和实验数据，清理前先核对，避免直接执行 `cargo clean`。
- 用 `scripts/bench.py` 做交换供给的配对对战，每次指定新的或空的 `--out` 目录。用 `scripts/compare.py` 比较同批种子，另用 `scripts/latency.py` 测决策耗时。记录对手版本、权重、搜索参数、种子范围和样本量。
- 调参与最终评估分开用种子。已据结果调整过策略的样本不能再称为盲测。报告时区分原始攻击和抵消后送出量、模拟时间和实际耗时。不要用单人输出推断对战胜率。
