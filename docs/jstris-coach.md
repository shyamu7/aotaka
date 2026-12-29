# Jstris 深度攻防实验

在 0.13.0 上增加可选策略 `coach`。访客模式选择「深度攻防 · 实验」，对手下拉框取自房间提供的 Bot。仅限未登录的双 Bot 观战，刷新清除。原来的 `tactics` 仍然是访客默认。以下数据只来自本地模型和保留回放。未重新启动批量对战，也没有把实验权重应用到其他策略。

## 实现与边界

- [Worker](../browser/worker.js) 在周期至少 120 ms 时，在预览更新后排一次后台搜索。下一次更新取消未启动的任务。当前 Worker 中已开始的 WASM 调用同步完成，不增加常驻线程。收到 suggest 后重算，复用分支图及通过盘面、预览、Hold 和可达性检查的预搜候选。主搜索共享同一份可见信息，PC 仍同步求解。预搜和限时迭代加宽是不同的机制。
- [适配器](../browser/observe.js) 读取可见 20 行、当前块和五预览、Hold、B2B、连消、双方可用的垃圾表及对手配置的落块周期。对手没提供兼容接口时降级。时间按各自周期折算，假设双方从同一时点开始计算，不知道实际相位。非固定速度对手缺少周期时沿用己方周期。
- [预测器](../crates/games/jstris/src/search/tree/coach.rs) 对火力、续连、防守、蓄力、均衡五套偏好各走四手，加入旧版三手束搜索作参照。下一次可对齐的对手观测按预测首手与实际占格的差异调整权重。重复请求不重复学习，重置会话清空历史。百分比为模型权重占比，最大值仅限样本，均未经概率校准。面板展示时间和占比，TBP 的 move_info.coach.enemy.windows 另有均值和最大值。跨周期把对手预测映射到我方前三手，按总量加权中位数修正逐手取整。
- [搜索](../crates/games/jstris/src/search.rs) 先走动态攻防束搜索，保留各首手最优分支，再比较主选、爆发、REN、挖掘、PC、可达的六手开局库和预搜首手。每个首手使用相同的假想发块和洞位，常规 5 样本 12 手，高压或长连 8 样本 15 手，高速 2 样本 10 手。未来每一步用贪心选招，已知袋尾优先，未知袋状态假设从完整新袋开始。没有访问真实隐藏块。采样长度不等于完整束搜索深度。
- 逐手结算抵消、延迟、接收、换洞与出生，比较平均分、最差样本和存活。假想对手按既定路线发送，己方反击抵消后续威胁只做近似，不模拟对方重新选招。底部连续单空行可能误认普通井。风险分使用中心高度、到期行和近期预测。没有对手时要求新路线至少少两个死亡样本，高风险时同等存活沿用原选。深度推演可能漏掉可行逃生路径。
- 评分包含四手送出峰值、挖掘行、连续消行、PC、连续 TSD 与 TSD/TST 转换，以及边井、6-3 和 7-2 井与 I 块依赖。全消后在假想新预览里重新寻找下一轮 PC，失配即放弃。定式按可达盘面和动作识别，不保证完整执行所有命名开局。面板路线来自中位评分样本，不是后续出招承诺。
- [训练脚本](../scripts/fit_nnue.py) 使用 16 手净送出、抵消、消行、死亡及终局标签，训练 415 输入、16 隐单元的量化网络，终点重建累加器。训练与留出按供给对编号模 5 划分。84,483 个训练、26,737 个留出局面，留出平均绝对误差由常量均值 4.165 降到 3.912，单位为复合标签分。没有用胜率解释此分数。模型 SHA-256 为 cffedfc57a11570a02b18ce7a367b4d44b60005e13e11a9d8f58777f9d31f9f8。
- [自动迭代](../scripts/evolve.py) 的 CLI 使用固定引擎，两组变体对相同的多策略池交换供给。训练按胜负差、净送出差排序。切换新种子挑战在位版，净胜至少四局且送出领先才晋级，最后独立对原版。门槛是工程筛选规则。未运行新赛事，只做了模拟调度和门槛测试。原来的 tactics 实验目录不兼容这个新入口，不要混用。

## 复盘结果

开发中查看了 Tempo 对 Bag 的 212000–212003。下表另取 2 PPS 的 Tempo 对 Bag 212004–212007 以及 5 PPS 的 Tactics 对 PC 230500–230503，各四对交换供给，均为既有回放。双方每手只用当时公开输入预测，之后才读取实际动作。三手滑动窗口互相重叠，不能当成独立比赛。

| PPS | 窗口 | 逐手 MAE 原版 → 新版 | 三手合计 MAE 原版 → 新版 |
|---|---:|---:|---:|
| 2 | 4,714 | 0.391 → 0.367 | 0.786 → 0.803 |
| 5 | 13,886 | 0.346 → 0.307 | 0.651 → 0.663 |

两组逐手预测都改善，三手合计均退步。不能根据其中一项判断总体更强。使用 2 PPS 同批回放随机抽 500 个双方局面，单线程原生 TBP 冷启动、预热 10 手，原版和新版中位耗时 3.71 / 6.21 ms，P95 为 5.41 / 11.60 ms。此项不含浏览器后台预搜，实际耗时受机器负载影响。

[六手 PC 回归集](jstris-tempo.md) 两版都是 122/128。12 场历史 P1 败局固定敌方发送、无敌方视野，提前 5/10/20 手介入，原版撑过死亡时刻 4/7/10 场，新版初测 3/6/8 场。收紧改招后在同一批上为 4/6/10 场，属于开发回归，不能当作独立验证。尚未测量对战胜率、线上的异速对手兼容性和延迟尾部。默认切换前需对新种子和不同对手做配对验证。

## 复验

需保留相应实验回放。下列命令只使用已有数据，输出文件需使用新路径。

```sh
cargo build --offline --release --locked
cargo build --offline --release --locked --example forecast
target/release/examples/forecast target/validation/tempo-bag-2/21200[4-7]-*.tmr
target/release/examples/forecast target/tactics/final-5/23050[0-3]-*.tmr
cargo test --offline --locked --release six_lock_pc_drill -- --ignored --nocapture
python3 -B scripts/diagnose.py target/validation/pc-bag-2 target/validation/pc-bag-5 --width 56 --out target/coach-check.jsonl
python3 -B scripts/fit_nnue.py --horizon 16 target/validation/pc-bag-2 target/validation/tempo-bag-5 target/validation/tempo-nova-2 target/validation/bag-nova-2 target/tactics/final-2 --out target/coach-check.json
python3 -B scripts/latency.py --engine target/release/tetrisbot --style coach --count 500 --seven-bag --meter --enemy target/validation/tempo-bag-2/21200[4-7]-*.tmr
python3 -B browser/build.py
node browser/test-worker.cjs
python3 -B scripts/evolve.py --help
```

上游参考包括 [Cold Clear 279edd7 的中央列与爆发兜底](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/evaluation/standard.rs#L144-L162)及 [Lemon Tea fb70e73 的独立爆发候选](https://github.com/citrus610/lemon-tea/blob/fb70e735dfcab727d5ff1862ce4e02c3afc57a4a/bot/search.cpp#L393-L474)。仅借鉴思路，未沿用对方规则和权重。
