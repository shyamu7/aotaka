# 第十八阶段 · 离线训练与晋升

从仓库根目录构建 `cargo build --release --locked`。下面的遗传调参和统计门槛使用 Python 3.10+ 标准库，Nana 优化器另需 NumPy。所有工具调用原生裁判，种子控制供给，Bot 只接收本席规则允许的可见信息。没有神经网络，也不改默认策略或开启线上对局。

[第 22 阶段](../stage22/README.md)起，池内覆盖还会校验生效的探索设置、全消采样、预留和投影深度。评分摘要分别记录 evaluation、adaptive 和 conditioning，缺少可比记录的局计入 `scoring_unavailable_legs`。对照存在此类局时 `control_ok=false`，请核实采集条件。

## 三规则最小流程

这组短局检查参数接线、换席与拒绝逻辑。每次使用新输出路径。若要检验胜率，须在看结果前另定充分时长、对手、种子区间和停止条件。用过的探针种子不能再当盲测。

```sh
set -e
out=$(mktemp -d target/training.XXXXXX)
for rule in jstris s1 s2; do
  match="config/matches/$rule-adaptive.toml"
  if [ "$rule" = jstris ]; then set -- --pps 0.1; else set -- --frames 480; fi
  ./dev pool --match-config "$match" --pool config/pools/default.json "$@" \
    --start 41 --pairs 3 --field decision.offense --step 2 --out "$out/$rule-probe.json"
  ./dev optimize --match-config "$match" --pool config/pools/default.json "$@" \
    --fields decision.offense,covered_depth --objective net --optimizer genetic \
    --population 2 --rounds 1 --start 41 --seeds 3 --out "$out/$rule"
  ./dev promote --match-config "$match" --state "$out/$rule/state.json" \
    --start 51 --pairs 1 --holdout 61 --holdout-pairs 3 --pool config/pools/default.json \
    --out "$out/$rule-gate.json"
done
```

### 读报告

1. [pool.py](../../tools/lab/pool.py) 按对手 ID 和整数权重平滑轮转，除以最大公约数得到最小周期。默认池 2∶1 顺序为原右席、关闭 PC 的右席、原右席。每个种子只选一次对手，候选先左再右。两局共用种子，交换策略及其资源，得分与送出差都转换回候选视角。短批次可能只覆盖部分对手，报告按实际出场次数统计。建议每轮种子数取完整周期的倍数。
2. 指定 `--field` 时，基线、显式重写当前值、减一步、加一步使用同一赛程。越界时裁到边界，重复当前值的一端省略。`control_ok` 同时检查动作、结果、实发差和已确认候选的评分摘要。`scoring_changed_legs` 单列候选评分或候选集合变化的局数，评分变动不保证动作改变。败局的 `loss_tail` 记录候选最后至多六次实际落锁后的高度、涨入、抵消和送出。负向对照不一致时保留报告并返回失败，尤其要排查外部程序随机性和墙钟截断。`changed_legs` 包含双方动作变化，`delta_net` 是相对基线的平均净送出差。只比较同一规则和时长。任一局截止则整对退出胜负统计，零完整对时 `score=null`。
3. [optimize.py](../../tools/lab/optimize.py) 复用检查点与优化器。短字段名沿用七种手工评分权重，范围 −100 到 100。自适应决策支持 `decision.position/offense/relief/tempo/horizon/reserve/scouting`，每个字段都要写完整前缀，范围 0 到 100。`decision.danger` 是 4 到 20 的高度阈值。要求左席开启自适应，scouting 还需要双方可见和对手观测。缺省值由引擎 capabilities 补全。检查点绑定引擎、赛局、目标、池配置、外援文件摘要与种子。原参数加 `--resume` 可恢复。
4. 默认优化目标 `score` 的胜、和、负训练分为 1、0.5、0，截止按中性值处理。短局可用 `--objective net`，令 d 为己方实际送出减对方实际送出，每局训练分为 `0.5 + 0.5*d/(1+abs(d))`，原始 d 同时保存。这个分数不能解释为胜率。遗传优化无池时种群互赛，有池时所有成员面对相同对手和供给。
5. [promote.py](../../tools/lab/promote.py) 先验证调参、晋升、留出三段种子互斥。候选与未修改的原左席换席直战。SPRT 使用每对均值，score 忽略截止对，net 采用原始送出差。固定留出集只能否决晋升。所有留出对都要完整，主指标须好于平局，另一指标至少不退化。基线未变化、已启用的 TSD 守卫失败、门槛未接受也会拒绝。额外传入 `--pool` 时，完整周期的留出种子还要让基线与候选各自对战池内对手，逐个对手比较得分和净送出，任意退化或截止均否决。判断以 `promotion.promoted` 为准，只有通过时才提供 `promotion.overrides`。SPRT 是统计筛选，留出集是工程回归条件。

## 内外混合池

[示例](../../config/pools/mixed.json) 只记录对手 ID、权重和类型。只有显式命令行参数能启动本地程序。外援应为已核验的可执行程序，勿将陌生路径传给命令。摘要覆盖指定文件，不递归覆盖包装脚本引用的二进制、动态库和模型。

```sh
./dev pool --match-config config/matches/jstris-pool.toml \
  --pool config/pools/mixed.json --rival challenger=/absolute/trusted-jstris-tbp \
  --start 41 --pairs 2 --out target/mixed-jstris.json
```

Jstris 采用 own、单线程、同速且关闭 180。两季换成 `s1-pool.toml` 或 `s2-pool.toml` 和兼容该赛季的程序，默认双方 4 ms，允许 1 到 4999 的相同整数毫秒，双方来袭均可见、对手观测开关一致。墙钟和外部程序可能带来非确定性。两季标准池沿用纯内置对手的固定工作量，启用两季外援才允许墙钟预算。外援换席后检查回执中的席位和 SHA-256。弃权、握手错误、验证失败或程序变化终止批次，避免计为正常获胜。

## 来源与验证边界

- [Nana 3cb49c6 的对手池](https://github.com/Nightcrab/nana/blob/3cb49c6/tuner/stadium.py) 按种子对分配权重。这里用平滑轮转减少短批次开头集中遇到同一对手的情况，程序绑定移到命令行。继续使用[已引入的 Nana SPRT 函数](../../third_party/nana/README.md)和优化器。
- [KasugAI 15b8bae 的调参守卫](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae/crates/arena/src/bin/tune.rs) 提供 TSD 样例。Jstris 可在训练时加 `--guard-tsd`，晋升时会再次检查。协议基础见 [TBP 规范](https://github.com/tetris-bot-protocol/tbp-spec)，两季扩展以[本地适配器](../../crates/games/tetrio/src/rival.rs)为准。
- 专项测试用 `python3 -B -m unittest tools.lab.test_pool tools.lab.test_optimize tools.lab.test_training`。三规则短局实跑覆盖正反换席、负对照、调参和拒绝晋升。混合池 Jstris 使用本地引擎，S1、S2 使用仓库测试程序的空场首手，种子 42、3.75 PPS、16 帧。没有据此判断强度、长期稳定性或收益。
