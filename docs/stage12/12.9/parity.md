# S2 离线搜索对照与落点计量

这两个检查只构建 [Rust 示例](../../../crates/games/tetrio/examples/s2_debug.rs)和临时目录里的上游测试。线上 Bot、Worker、配置和依赖保持原状。两组对照各自比较同一份搜索的原生与 WASM 输出，不能用来判定两个引擎谁更强。

## 运行

在仓库根目录使用 Rust 1.88、已安装的 `wasm32-unknown-unknown`、Python 3 和 Node.js 24。完整对照还需要 Git、tar 和包含下述提交的可信本地 s2-bot-lab 克隆。依赖已缓存时可追加 `--offline`。

```sh
# 仅检查 Aotaka
python3 -B tools/s2-debug/check.py

# 检查 Aotaka 和上游固定叶答案，替换为本地克隆路径
python3 -B tools/s2-debug/check.py --sold /path/to/s2-bot-lab

# 上述任一命令构建完成后，可独立查看原生排序或输出逐项计量
target/release/examples/s2_debug
target/release/examples/s2_debug --bench 2 > target/s2-movegen.jsonl
```

[检查脚本](../../../tools/s2-debug/check.py)在缺少 `--sold` 时会明确报告上游未运行。提供路径后，缺少固定提交、样例变化、生成物缺失、搜索或排名不符都会导致非零退出。只读取该提交并解包到临时目录，不切换上游工作树。两个构建都用各自的锁文件。

## SOLD-24

| 对照 | 输入与约束 | 比较内容 |
|---|---|---|
| 上游 s2-bot-lab | 原样保存 [8 个合成请求](../../../tools/s2-debug/fixtures/positions.jsonl)，500 次访问、探索常数 0.7、每批最多 8 叶 | 原生测试与 WASM 的 JS 桥各自核对同一份[期望](../../../tools/s2-debug/fixtures/expected.jsonl)，逐项检查出招、调用数、评估数、完整排名中的动作、访问数和累计分 |
| Aotaka | 下列 4 盘分别用无 Hold 的 `TIOLJS` 和 Hold T 的 `ZSJIOL`。只给当前块和 5 个预览。单线程，束宽 6、深度 2，默认 Surge、Selection::Base，无墙钟截止 | [Node 检查](../../../tools/s2-debug/compare.mjs)比较两端展开数、深度、选中下标和有序候选的 Hold、按键路径、格子、锁定帧、旋消、消行、分数与收益。两端还分别用 play_path 回放所有保留候选的首步 |

上游固定 [21cf3aa](https://github.com/61bi-234469/s2-bot-lab/tree/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85)。直接运行其 [same_search.rs](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/s2-nn-search-wasm/tests/same_search.rs) 和 [JS 桥测试](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/tests-js/nn-search-bridge.test.mjs)。[answer](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/bot/s2-nn-search-wasm/src/lib.rs#L78) 从叶行字节和动作编号确定性生成合成答案，无模型、推理或训练。脚本逐字节核对两份样例，并屏蔽上游的 `SAVE_EXPECTED` 覆写开关。[保留 MIT 许可](../../../tools/s2-debug/LICENSE-sold)。

上游请求含超长队列和对方屏幕，限于其自身接口测试。Aotaka 使用自己的整数评分与真实束搜索，两端比对公开结果，不向本地搜索注入上游答案或长队列，也未记录全部内部叶序列。WASM 在 Node 中实例化，覆盖范围不含浏览器线程调度、实时对局或胜率。

## CC2-15

沿用 [Cold Clear 2 ed8b193 的 movegen 基准](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/benches/movegen.rs) 的 empty、tspin、dtd、terrible 四盘及 I、O、T、L、J、S、Z 顺序。列掩码最低位为底格，垃圾标记清零。[保留 MIT 许可](../../../tools/s2-debug/LICENSE-cc2)。

- `geometry` 调用 Field::generate，使用 Timing::default()。包含路径生成，软降每格耗时为零。
- `timed` 调用 Field::timed_moves，使用 Handling::default()，从第 0 帧开始，关闭 clutch，动作预算 48。逐帧模拟有界，未穷举所有等待历史。
- 每行记录一组棋盘、块和模式，合计 56 行。单线程预热一次，在计时外逐条回放并校验返回的完整 Landing，测完再生成一次检查稳定性。`landings` 是一次调用返回的条目数。每组测 7 批，每批调用次数由 `--bench` 指定，范围 1 至 10000。`ns_per_call` 为各批耗时除以次数后向下取整的纳秒数，按升序保存，第四项为 `median_ns_per_call`。计时包含结果分配和销毁，不含预热、回放、打印及搜索。

这套计量复用棋盘与分组方式，具体生成器和计时方法均为本地实现。两种模式的耗时差不能解释为纯物理模拟成本，也不能直接与上游 Criterion 数值比较。
