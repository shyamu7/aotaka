# 本地实验台

从仓库根目录运行。Python 3.10+，只调用本机可信的标准 release 引擎。命令行可独立使用。网页需要先在 web 目录执行 `npm ci`、`npm run build`。

```sh
cargo build --release --locked
python3 -B -m tools.lab catalog
python3 -B -m tools.lab run jstris beam 42
python3 -B -m tools.lab run tetrio allspin 42 43
python3 -B -m tools.lab run tgm shirase 42
python3 -B -m tools.lab import tgm benchmarks/regression/fixtures/tgm-v1.jsonl
python3 -B -m tools.lab reports
python3 -B -m tools.lab list
python3 -B -m tools.lab serve --port 8765
```

打开 [实验台](http://127.0.0.1:8765/)。服务只监听 127.0.0.1，校验 Host 和浏览器 Origin。开发时 Vite 通过同源代理访问 API。服务只允许固定配置及 0–2147483647 整数种子，不接受任意参数、路径、外部程序或回放上传。一次仅运行一个网页实验，每个引擎子命令限时 30 秒。

| 游戏 | 可选配置 | 固定条件 |
|---|---|---|
| jstris | beam、greedy | 单线程，2 PPS，P1 束搜索 8 × 2 或贪心，P2 贪心 |
| jstris | cover | 3.25 PPS，spin-180-cover 对 spin，单线程，双方按各自策略使用旋转权限 |
| tetrio | tactical、allspin | 单线程，3.25 PPS，600 帧，6 × 2 对 Surge |
| tgm | shiranui | ARS、按键约束、target 对 safe，6 × 2，每局 600 帧，交换供给的两场 BO3 |
| tgm | shirase、ti-master、ae-master | 按键约束，目标策略 6 × 2，64 块上限，Ti MASTER 用 SRS，其余用 ARS |

`run` 对每个种子输出一行 JSON 摘要。批量运行按顺序执行，失败时终止并保留之前已验证的实验。Python 可使用 `Lab().batch(game, profile, seeds)` 迭代摘要。这里的短局用于复现实验和联调，实力比较仍按各游戏配对工具的规范执行。

配置来源为 [local.json](../../profiles/local.json)。通过 CLI 的 `import` 可以导入可信的本地 TMR、S2 JSON、TGM 单人或对战 JSONL。复制后在隔离目录调用本机裁判，保留原件。导入记录中的 engine 标记复验构建，原始耗时为 null。大于 2147483647 的历史种子以十进制字符串传给网页。

## 结果与回放

实验保存在 `artifacts/runs/<id>/`。录制完调用 `frames`、`s2-replay`、`tgm verify` 或 `tgm versus-frames` 复验，成功才进入索引。目录包含原始 game.tmr、game.json 或 game.jsonl，供页面使用的 frames.json 和带命令、版本、SHA-256 及配置说明的 run.json。实际耗时为录制命令的墙钟毫秒，含进程启动和写记录，另行复验与渲染未计入。模拟时间按裁判时钟计算，S2、TGM 使用 60 帧每秒。

`GET /api/catalog` 返回引擎、可用配置、最近实验和已完成的批量报告。向 `POST /api/runs` 提交同源 JSON `{"game":"jstris","profile":"beam","seed":42}` 创建一次实验。响应与 `GET /api/runs/<id>` 都含 run 和 frames。访问 `GET /api/runs/<id>/replay` 下载原件。目录的 verified 表示录制后通过裁判检查，读取详情与下载时另核对所需文件指纹。

每一步为一次实际锁定，同一时刻可有两步。棋盘按从上到下 20 行显示，堆高指标包含可见区域以上的格子。S2 和 TGM 依据实际锁定及清行重建颜色，以记录的占格为准，灰色表示垃圾或未能确定的颜色。TGM 路径保留 Hold、入场（横移、预旋）、空帧 `·`、方向、旋转及落下输入。相邻两次同向旋转标在同一帧时表示输入了两次旋转。客户端按键生效与官方评级不在本地复验范围。

构建后用 `python3 -B -m unittest discover -s tools/lab` 验证录制、回放、服务及异常路径。测试使用独立临时目录和随机回环端口。
