# SOLD-22　离线读取 TETR.IO S2 联赛回放

[命令行工具](../../../tools/replay/ttrm.mjs)读取本地 UTF-8 JSON `.ttrm`，选一小局，按原顺序和子帧逐帧执行双方输入，生成 `aotaka.external-replay/1`。它与本地双席归档隔离，不写研究台、训练集或 Bot 配置。工具保留引擎内部队列等离线信息，禁止把这些信息作为实战观测。

## 用法

从仓库根目录运行。使用 Node.js 24 和独立的 [npm 依赖](../../../tools/replay/package.json)。`--round` 从 1 开始，省略时取第 1 小局。省略 `--out` 仅显示摘要。输出路径的父目录须已存在，已有文件不会被覆盖。

```sh
npm ci --prefix tools/replay --ignore-scripts --no-audit --no-fund
npm test --prefix tools/replay
node tools/replay/ttrm.mjs match.ttrm --round 1 --out round-1.external.json
```

工具采用 [s2-bot-lab 的解析和模拟代码](../../../tools/replay/vendor/README.md) 与同版 Triangle 引擎。上游解析器允许缺项使用默认值，部分默认值没有 S2 的蓄力和开局规则。因此此入口要求文件为 `version=1`、`gamemode=league`，每小局恰有两席且席位 ID 不重复。选中小局须提供种子、操作参数，`end.data.options` 与 `replay.options` 合并后须明确记录并符合 [v19 规则表](../../../tools/replay/vendor/rulesets/tetrio-s2-v19-beta-1-5-0-observed.json) 的 162 项。重复选项优先采用 `replay.options`，按上游算法还原末段垃圾倍率，并记录冲突数。自定义规则、未知选项、其他版本、单人回放、压缩包和 MessagePack 不在此入口支持范围内。

- 文件最多 8 MiB。上游结构检查限制每席 100 万帧、5 万事件，全文件合计 200 万帧、10 万事件。选中小局额外限制每席 72,000 帧和 20,000 事件。先检查事件顺序和操作设置，再启动模拟。
- 命令行将模拟放在单独的 Worker，老生代上限 256 MiB，新生代上限 32 MiB。每席处理预算 10 秒，Worker 25 秒超时，输出最多 32 MiB。`Ctrl+C` 可中断。出错时返回非零退出码。`rules` 表示规则不匹配，`size` 表示输入超限，`verify` 表示统计不符，`EEXIST` 表示文件名已用。
- 两席都通过落锁数、消行数、送出量三项对照才写出。`source` 包含原文件 SHA-256、选中小局、版本和合成来源标记。`localJudgeVerified` 恒为 false。统计相符无法证明回放来源、每手落点、胜负、双方互发或终局状态正确。输出不写用户名及玩家账号 ID。
- `players[].locks` 含实际落锁帧、同帧序号、子帧、消行、Hold、前后棋盘。`fullFieldBefore`、`fullFieldAfter` 按行从底向上存满 40 行，显示窗口为 23 行。`garbageEvents` 区分接收、确认、抵消、实涨。`visual` 的活动块、棋盘、队列和垃圾在状态变化时记录，同帧仅保留最后一次显示状态。`terminal` 含最后一次落锁后的变化。结果原因沿用录像声明。

## 在本地按帧读取

[会话接口](../../../tools/replay/session.mjs) 面向已经限制大小的本地输入。`step` 步长为 1 至 4096，调用之间可暂停，`abort` 后不能再推进或交付。接口直接调用没有命令行外层的 Worker 资源限制，处理陌生文件时使用命令行。

```js
import { openReplay } from './tools/replay/session.mjs'

const controller = new AbortController()
const session = openReplay(bytes, { round: 1, signal: controller.signal })
const firstFrame = session.step()
while (!session.done) session.step(120)
const replay = session.finish()
```

## 已验证的范围

14 项上游测试和 6 项本地测试通过。使用上游 `two-attacks.json` 构造双席输入，两席各 23 锁、9 行、净送 2 行，攻击帧为 28 和 97。分批执行与一次执行的落锁和显示序列一致。另一个用例在第 28 帧接收并确认 6 行，抵消 2 行，至第 49 帧实涨 4 行。覆盖同帧双锁、取消、不支持的规则、输入超限、统计不符和禁止覆盖。命令行已在合成的两小局文件上实际执行。没有真实联赛导出样本，未验证实际平台版本的文件兼容性。
