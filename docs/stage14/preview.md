# 14.5　迟到预览与可用解

[会话入口](../../crates/games/jstris/src/tbp/sync.rs)服务于 Jstris 原生 TBP 和 Worker。TETR.IO 的本地裁判在锁定边界提供完整的公开队列，外部对手用新快照同步，未向两季引入 Jstris 扩展。所有 `tm_*` 字段均为 Aotaka 本地约定。基础消息见 [TBP 规范](https://github.com/tetris-bot-protocol/tbp-spec)。

## 一次补齐的过程

以下脚本从仓库根目录运行。五块已经可见，已知本袋剩下 S、Z，但真实的下一块尚未公布。主搜索按配置要求六块。首个 `suggest` 明确允许短预览，返回临时的单手几何保底，不使用 Hold。正常对战仍可选择等到补齐才请求。

```sh
python3 - <<'PY' | target/release/aotaka tbp --bot-config config/styles/no-pc.toml --set search.depth=2 --set search.budget_us=0
import json
def send(kind, **fields):
    print(json.dumps(dict(type=kind, **fields)))
send("rules", randomizer="seven_bag")
send("start", board=[[None]*10]*40, combo=0, back_to_back=False, hold=None,
     queue=list("TIJLO"), randomizer=dict(type="seven_bag",bag_state=["S","Z"]))
send("tm_state")
send("suggest", tm_partial=True)
send("tm_prepare_preview", tm_revision=2, min_depth=1)
send("tm_preview", tm_revision=2, pieces=["S"])
send("suggest", tm_revision=3, tm_request_id=42, tm_route="segments")
send("tm_preview", tm_revision=2, pieces=["Z"])
send("quit")
PY
```

- `tm_state` 不改变状态，回复含 `tm_revision` 和当前可见序列。每次规则、开局、实走、补块、信息更新、停止都会推进版本。版本属于会话，不是锁定计数。同一锁定期间也可能更新。标准消息可以省略版本。
- `tm_preview` 必须带版本。`pieces` 追加一批新块，`queue` 替换整条公开序列，两者互斥。全量替换保留相同前缀，按旧后缀反向恢复余袋，再校验新后缀。跨袋时 FULL 指上一袋已抽完。未知袋保持未知。当前块变了需重新 `start`。队列须在 1–6 块之间，包含活动块。错误、旧版本和同值快照均不推进版本。同值快照不更新垃圾，请另发 `tm_update`。
- `tm_prepare_preview` 需要同步配置席、恰好五块、可推断余袋和准确版本。按剩余的至多七种可能逐一运行[配置席](../../crates/games/jstris/src/configured.rs)，每种均按本席预算计算。每个分支只保留未过期且达到 `min_depth` 的选择及对应观察，不复制活跃搜索线程。预计算逐个执行，总耗时可能达到多次普通搜索之和，默认不开启。
- `tm_preview` 或普通 `new_piece` 补齐后，只有与当前公开视图、计时、垃圾行标记和允许观察的来袭信息一致的分支可复用。出现 `move_info.preview_cache.matched=true` 表示本次命中。观察改变就按实际状态重新决策。影子分支不会提前提交实走。任何未确认的旧建议均不能凭输入字符串相同推进跨手状态。
- 带版本的旧 `suggest` 得到空建议和错误，陈旧的普通变更消息不修改状态。`tm_request_id` 原样回送无符号整数，与版本分开管理。`tm_route` 可为 `inputs`、`soft` 或 `segments`，按建议的四格和旋消独立求路，结果在 `move_info.execution`。执行方须检查 `verified`，无法复现会给出错误。

## 八个项目中与补块直接相关的差异

| 来源 | 与本实现有关的选择 |
|---|---|
| [Cold Clear](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/bot/src/desktop.rs#L35) | 预览不足时 Hold 有信息限制，保底只用活动块 |
| [Cold Clear 2](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/dag.rs#L108) | 新块揭示时消除不符的推测。本阶段复用单个已校验选择，不执行跨分支搜索图回传 |
| [clys](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/tbp/main.cpp#L280) | 先收集一批新块再推进状态。这里给批量更新独立的原子校验和回执 |
| [Nana](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/tbp.cpp#L520) | 揭示后从袋中扣除已知块，耗尽才开新袋。协议纠错时额外校验被替换部分 |
| [ZXCL](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/src/lib.rs#L110) | 分开处理补块与实走。Worker 和原生共享 Rust 会话逻辑 |

测试入口在 [Rust 会话用例](../../crates/games/jstris/src/tbp/tests.rs)及 [Worker 对照](../../browser/test-configured-worker.cjs)。用余袋仅 S、Z 的场景分别检查深度不够、过期请求、重复块、来袭改变和真值命中。另一场景先回退跨袋后缀，验证袋内重复被拒、袋尾与袋首连续同块可接受。
