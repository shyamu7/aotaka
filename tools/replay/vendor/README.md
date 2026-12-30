# 离线 TTRM 回放来源

从 [s2-bot-lab 21cf3aa](https://github.com/61bi-234469/s2-bot-lab/tree/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85) 选取下列 MIT 文件。保留 [s2-bot-lab 许可](LICENSE)、[fumen-mobile-fork 许可](LICENSE-fumen-mobile-fork.md) 和 [Triangle 许可](LICENSE-triangle.md)。[上游许可清单](https://github.com/61bi-234469/s2-bot-lab/blob/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/THIRD_PARTY_LICENSES.md) 列出移植来源。Triangle 引擎由独立 npm 锁文件固定在 `@haelp/teto@4.2.7`。

| 本地位置 | 来源和修改 |
|---|---|
| `src-js/replay/{board-converter,engine-config,pieces,ttrm-options,ttrm-parser}.mjs`、`rulesets/*.json` | 同路径原文件 |
| [ttrm-simulator.mjs](src-js/replay/ttrm-simulator.mjs) | 同路径的离线模拟分支，内联 `src-js/triangle/input-rotation-observer.mjs` 的 `clearStaleSpin`。移除实时对局、额外裁判对照、外加初始垃圾、惩罚地板、实时 Bot 状态接口及其依赖。保留每锁使用 Hold 的标记，用完整棋盘判断全消 |
| [two-attacks.json](two-attacks.json) | 上游 `fixtures/input-execution/two-attacks.json` |
| [上游测试](../upstream.test.mjs) | `tests-js/replay-ttrm-pipeline.test.mjs`，修改导入路径。另见[本地回归](../session.test.mjs)，收发和抵消场景参考上游 `tests-js/input-replay-session.test.mjs` |

命令和使用边界见 [SOLD-22 说明](../../../docs/stage12/12.8/replay.md)。
