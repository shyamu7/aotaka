# 本地实验台

从仓库根目录运行。Python 3.10+，只调用本机可信的标准 release 引擎。命令行可独立使用。网页需要先在 web 目录执行 `npm ci`、`npm run build`。

```sh
cargo build --release --locked
python3 -B -m tools.lab catalog
python3 -B -m tools.lab run jstris beam 42
python3 -B -m tools.lab run tetrio allspin 42 43
./dev run jstris match.jstris-pc 42
./dev run tetrio-s1 match.s1-pc 42
./dev run tetrio match.s2-pc 42 43
python3 -B -m tools.lab run tgm shirase 42
python3 -B -m tools.lab import tgm benchmarks/regression/fixtures/tgm-v1.jsonl
python3 -B -m tools.lab reports
python3 -B -m tools.lab list
python3 -B -m tools.lab serve --port 8765
```

目录通过 `aotaka config --batch-matches 路径...` 按输入顺序逐行读取结果，单批 1–32 份。每项为原生配置快照或包含 error 字段的对象。旧引擎回退为逐项读取。预览和运行仍重新解析配置并检查摘要。

打开 [实验台](http://127.0.0.1:8765/)。服务只监听 127.0.0.1，校验 Host 和浏览器 Origin。开发时 Vite 通过同源代理访问 API。服务只接受本地目录中的预设或双席模板、限定的席位覆盖项及 0–2147483647 整数种子，不接受任意参数、路径、外部程序或回放上传。一次仅运行一个网页实验，每个引擎子命令限时 30 秒。

| 游戏 | 可选配置 | 固定条件 |
|---|---|---|
| jstris | beam、greedy | 单线程，2 PPS，P1 束搜索 8 × 2 或贪心，P2 贪心 |
| jstris | cover | 3.25 PPS，spin-180-cover 对 spin，单线程，双方按各自策略使用旋转权限 |
| tetrio | tactical、allspin | 单线程，3.25 PPS，600 帧，6 × 2 对 Surge |
| tgm | shiranui | ARS、按键约束、target 对 safe，6 × 2，每局 600 帧，交换供给的两场 BO3 |
| tgm | shirase、ti-master、ae-master | 按键约束，目标策略 6 × 2，64 块上限，Ti MASTER 用 SRS，其余用 ARS |

`run` 对每个种子输出一行 JSON 摘要。批量运行按顺序执行，失败时终止并保留之前已验证的实验。Python 可使用 `Lab().batch(game, profile, seeds)` 迭代摘要。这里的短局用于复现实验和联调，实力比较仍按各游戏配对工具的规范执行。

配置来源为 [local.json](../../profiles/local.json)。通过 CLI 的 `import` 可以导入可信的本地 TMR、S2 JSON、TGM 单人或对战 JSONL。复制后在隔离目录调用本机裁判，保留原件。导入记录中的 engine 标记复验构建，原始耗时为 null。大于 2147483647 的历史种子以十进制字符串传给网页。

## 双席模板与校验

启动目录按文件名扫描 `config/matches/*.toml`，模板名只允许数字、字母、短横线和下划线，首字符为数字或字母。跳过符号链接。引擎 `config` 负责继承、规则绑定和语义校验。目录按规则分到 `jstris`、`tetrio-s1`、`tetrio` 三个游戏，其中 `tetrio` 沿用 S2 的原标识。无效模板的原因在 `matchErrors` 中返回，不影响旧预设。

| 请求 | 作用 |
|---|---|
| `GET /api/catalog` | `games[].profiles[]` 的双席项带有 `match` 与 `revision`。前者是可展示的有效配置，后者绑定模板摘要和程序版本 |
| `POST /api/matches/preview` | 提交 `game`、`profile`、`revision` 和 `overrides`。后三者分别为目录返回的模板键、版本和覆盖对象。返回有效配置与 `digest` |
| `POST /api/matches/run` | 沿用预览的全部输入，另附 `seed` 和 `digest`。服务端重新校验后执行 `play --expect-config`，返回 `run`、`frames` 和 `match` |

例如 `overrides` 可为 `{"left.tactics.pc":"prefer","right.search.width":6}`。每个键明确指定一席。只允许战术、搜索、全消与四宽范围、定式名单、对手和预测参数，规则与资产不接受覆盖。两个新增请求只接受同源 JSON，最多 8192 字节。无效字段返回 400，预览失效或实验台繁忙返回 409。原有 `POST /api/runs` 的字段和 1024 字节限制保持不变。

双席覆盖项也可传 `{"left.search.initial_width":2,"left.search.max_expansions":12}`，表示左席从宽度 2 逐轮加宽，每手主搜索最多预扣 12 个父节点。前者省略且无继承值时保持固定宽度，后者省略且无继承值时不额外限制。显式传 0 可清除席位设置，对局模板的 `limits.max_expansions` 仍可下调有效上限。录制包含 `diagnostic.work` 时，按逐手记录读取实际交付宽度、搜索轮数、父节点预扣数和停止原因。

原生引擎写出回放及同名追加 `.config.json` 的配置文件。发布前核对种子和实际快照，并用裁判重建落锁。Jstris 的逐手诊断以席位、落锁序号、毫秒和动作关联，TETR.IO 两套规则都按席位和手数关联。读取时若仅配置文件缺失或摘要改变，接口返回 `snapshotUnavailable`，隐藏配置和决策注释。回放或帧内容改变会阻止读取。下载接口仍只返回原始回放。旧记录不要求配置文件。

## 离线训练与实验

[12.8 使用说明](../../docs/stage12/12.8/README.md)提供可选候选记录、特征与目标导出、统计对手模型、手工权重优化和晋升检查。`python3 -B -m tools.lab.training record match.s2-selection 42` 可在本地采集一局。导出工具会重新核对归档和动作。普通 `samples` 输出格式不变。

## 按实际落锁导出训练样本

先用研究台的双席模板录制实验。用 `python3 -B -m tools.lab list` 查看 24 位实验编号。将下面的 `RUN_ID` 换成编号，多个编号用空格分开。命令只写样本，不训练模型，不重新调用 Bot 选招。

```sh
python3 -B -m tools.lab samples RUN_ID --out locks.jsonl
python3 -B -m tools.lab samples RUN_ID --seat right --out right-locks.jsonl
```

默认取 `both`，也可选 `left` 或 `right`。任一席有强制战术时拒绝整局，即使只取另一席。旧预设、仅导入原始回放、丢失或损坏配置旁车、弃权和无计划对局均不进入样本。命令核对归档、配置及旁车所指向的回放摘要，在临时目录用当前本地裁判从原始动作重建锁定。导出不依赖网页帧缓存，任何一局失败均不会发布部分结果。输出必须是新文件。

每行是一个已锁定动作。`rules` 取 `jstris`、`tetrio-s1` 或 `tetrio-s2`。按 `source.run`、`seat` 和从 1 开始的 `lock` 定位。`time_ms` 为 Jstris 模拟毫秒，`frame` 为 TETR.IO 落锁帧。`source` 分列配置、定式库、原始回放、原引擎和复验引擎摘要，训练和验证切分时至少应把同一对局的两席归入同组。

| 对象 | 数据与使用边界 |
|---|---|
| `observation` | 仅提供部分公开输入。棋盘按十列存储，低位为底格。`visible` 从当前块起，最多六枚，另给 Hold、B2B、可见待收量。未知待收为 null。Jstris 取同刻双方结算前的上一份快照，附连击值。TETR.IO 取该席本手起始状态，附起始帧。未导出种子、隐藏供给、未来洞位和对手私有信息 |
| `action` | 裁判已核对的输入、实际块种、终点四格和旋消类型。按席位和落锁序号关联，截止时仍在飞行的输入不产生样本 |
| `preference` | 该席的策略基底、六项战术配置、诊断中的入选类别、理由和回退标志。`opening` 只标注实际采用的家族，`pc_first_move` 标注首手匹配的求解器。可选诊断缺失为 null。全消结果看 `settlement.pc`。诊断不能独立复验，不能由未入选推断动作非法 |
| `settlement` | 实际消行、挖掘、全消、原始攻击、本地抵消、送出、涨入。TETR.IO 另记交叉抵消及释放量。送出不等于对方已涨入。没有把搜索预测写成实际火力 |
| `outcome` | `result` 为本席的 win、loss 或 draw。时限终止写 null，`termination` 保留该规则的终局代码 |

用于学习决策时，只让 `observation` 和必要的规则标识进入输入。动作、偏好、结算与终局各有独立用途。摘要和时间戳用于追溯，不应当作额外棋盘特征。

## 结果与回放

实验保存在 `artifacts/runs/<id>/`。录制完调用 `frames`、`s1-replay`、`s2-replay`、`tgm verify` 或 `tgm versus-frames` 复验，成功才进入索引。目录包含原始 game.tmr、game.json 或 game.jsonl，供页面使用的 frames.json 和带命令、版本、SHA-256 及配置说明的 run.json。实际耗时为录制命令的墙钟毫秒，含进程启动和写记录，另行复验与渲染未计入。模拟时间按裁判时钟计算，TETR.IO 两季和 TGM 使用 60 帧每秒。

`GET /api/catalog` 返回引擎、可用配置、最近实验和已完成的批量报告。向 `POST /api/runs` 提交同源 JSON `{"game":"jstris","profile":"beam","seed":42}` 创建一次实验。响应与 `GET /api/runs/<id>` 都含 run 和 frames。访问 `GET /api/runs/<id>/replay` 下载原件。目录的 verified 表示录制后通过裁判检查，读取详情与下载时另核对所需文件指纹。

每一步为一次实际锁定，同一时刻可有两步。棋盘按从上到下 20 行显示，堆高指标包含可见区域以上的格子。TETR.IO 两季和 TGM 依据实际锁定及清行重建颜色，以记录的占格为准，灰色表示垃圾或未能确定的颜色。TGM 路径保留 Hold、入场（横移、预旋）、空帧 `·`、方向、旋转及落下输入。相邻两次同向旋转标在同一帧时表示输入了两次旋转。客户端按键生效与官方评级不在本地复验范围。

构建后用 `python3 -B -m unittest discover -s tools/lab` 验证录制、回放、服务及异常路径。测试使用独立临时目录和随机回环端口。

## 逐手调试

[12.9 使用说明](../../docs/stage12/12.9/README.md)介绍三套对战规则的预判、搜索区间和日志。对上面采集到的单局执行 `python3 -B -m tools.lab.debug RUN_ID --out target/debug-run`，在新目录里分开查看实走、两席建议和候选分数。附加 `--current-only` 只过滤候选表。
