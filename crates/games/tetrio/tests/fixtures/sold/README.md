# S2 对战规则回归样例

本目录 21 个 JSON 原样取自 [s2-bot-lab 的 fixtures/golden](https://github.com/61bi-234469/s2-bot-lab/tree/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/fixtures/golden)，对应提交 `21cf3aa54e51ea4efedbecbdff2f31fa001b8d85`。保留其根目录 [MIT 许可](LICENSE)。上游将这些样例标为手工构造，依据包含 Triangle Engine 4.2.7。本地只引入测试数据。样例能独立检查本地实现与各自预期的一致性，不能证明线上规则，也不能作为 Triangle 自身的独立对照。

运行 `cargo test -p aotaka-tetrio --locked --offline --release --lib golden`。测试直接解析原 JSON，由本地 S2 模型处理下列部分。

- `chain-and-surge` 验证连击和 B2B 计数、断链与 Surge 门槛及分包。上游的零值表示未激活，正值减一转换为本地索引。
- `cancel-fifo` 验证抵消总量、跨包剩余量与包序。测试将已确认包的到达帧用作 FIFO 截止条件，把包编号作为标识，不验证在途帧和洞位。
- 最初接入的五个可达 `placement-*` 样例从输入棋盘和块坐标生成本地按键并回放，检查消行、剩余棋盘、旋消、全消和链状态。连击取整、Surge、四消及开局样例核对抵消前攻击。开局样例另核对加倍抵消及净送出。四消与 Surge 的上游配置未采用本地开局抵消，故不对比其抵消后结果。
- `placement-perfect-clear` 的上游奖励为 10 行，本地为 5 行。两者分别断言，保留差异。
- `placement-tspin-single` 给出了锁定姿态和旋转证据。本地默认按键模型从出生点未生成该落点，单独验证静态旋消与攻击结算，并检查它不会作为可达动作返回。

样例各有自己的规则配置。测试不推导重力、网络时延、线上随机流或 S1 行为。

## 12.3 新增的 13 份原始样例

- `garbage-receive-same-frame-fifo` 用本地四消形成同帧后包，核对两包的帧和行数顺序。只映射原队首的到达帧和行数，未模拟网络确认或上游包 ID 分配。
- `tick-does-not-tank` 在样例起止帧及本地激活边界均不落锁，检查队列不变，再以无消行锁定验证实际涨行。样例用虚拟帧，本地从发送到激活需要 20 帧。
- `garbage-tank` 用样例的三行上限调用生产 FIFO 消费逻辑，核对跨包顺序和拆包剩余量。
- `placement-no-clear-tank`、`placement-tank-cap-boundary`、`placement-messiness-hole-columns` 从实际按键落锁，分别核对本地时间边界、逐包涨行及最终盘面。上游两行上限单独调用队列消费逻辑，本地固定上限八行，该局面实际涨四行。测试直接给定样例中的洞列，只检验插入顺序及盘面，不推断随机数状态相同。
- `move-generation` 按[上游硬降范围](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/src-js/triangle/move-generation.mjs)比较五个六行棋盘共 93 个目标，区分 Hold 来源、按占格去重。前四个棋盘还要能在默认离线模型生成并重放输入。最后一个封井案例预先填满一行，本地正式入口拒绝，只比较静态几何。
- `reachable-move-generation` 逐格软降模型验证两个目标及旋消可达性并重放实际输入。上游踢墙索引不含原位，I 块 2→1 的偏移 (−2, 1) 在本地 SRS+ 的含原位表中索引为 3。保留序号差异，不要求本地最短路径与上游使用同一踢墙。
- `spin-placement` 检查前角、末次踢墙升级、错位证据和 T 单消攻击。`all-spin-placement` 只比较 All-Mini+ 的 O 与 T 受限姿态。两者使用[上游组件测试](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/tests-js/triangle-placement-adapter.test.mjs)给定的静态姿态，不据此认定能从出生点执行。
- `attack-stages` 核对四消、B2B T 双消及 1.5 倍率后的垃圾奖励。上游 modern guideline 连击表样例为 2、本地为 1，全消样例为 10、本地为 5。
- `placement-rounding-rng` 的 1.75 随机取整在样例中为 2，本地向下取整为 1。`placement-dynamic-multiplier-accumulation` 第 12300 帧的 5 行原攻，上游逐帧累积得到 5.99999999999989 后取 5，本地闭式倍率得到 6。两项分别检查实际落锁盘面与各自攻值。

剩余两份没有随仓导入。`garbage-confirm-arrival` 需要按包标识回写到达帧，本地双席没有在途确认通道。`fallback-policy` 体现搜索器对失败的处理，不是通用裁判规则。
