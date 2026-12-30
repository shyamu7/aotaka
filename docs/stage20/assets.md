# 第 20 阶段 A · 定式和连续全消的本机资源

[导入工具](../../tools/versus_assets.py) 将本机许可范围内的两份资源放在 `target/assets/inputs/`，不从网络下载、不运行上游代码、不改变普通 release。新构建、模板与回放同在 `target/assets/`。图表和含数据的二进制留在本机。KasugAI 的[生成器](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/tools/export_td_templates.py#L1-L16)说明图源来自 TBA 和テトリス堂。ZXCL 该提交未见根目录再分发许可。分发前请另行核实权利。

## 导入、构建和复验

在仓库根目录执行。先按 README 缓存 Rust 依赖。`SRC` 为本地父目录，内含下表相对路径。程序按资源字节验证，可以用两份合法取得的文件，不要求完整仓库。

```sh
SRC=/path/to/local/sources
python3 -B tools/versus_assets.py --upstream "$SRC" --test
# 此后只用已验证的本机副本重建
python3 -B tools/versus_assets.py --cached --build
python3 -B -m unittest tools.lab.test_versus_assets
```

- 省略 `--test` 和 `--build` 只检查并导入。`--cached` 每次重新算摘要。已有缓存不一致会中止，保留原文件。测试覆盖截断、多段数据、超限解压、错误摘要、软链接和已有缓存冲突。
- `--build` 调用离线 Cargo，在独立目录构建。只对子进程提供 `AOTAKA_KASUGAI_TEMPLATES` 和 `AOTAKA_ZXCL_VALUES`。分别通过 `config --export match` 冻结三局、按原摘要回读并检查实际资源绑定。`--test` 包含这一步，另跑引擎测试和三规则实战及重判。
- 每次构建打印新的 `verified-…` 目录。以存在 `manifest.json` 判断检查完成，`tested` 字段区分是否通过实跑。文件记录引擎、配置、资源和实跑回放摘要。可将下例的 `D` 替换成该次工具输出路径。再次运行请更换输出文件名。

```sh
D=target/assets/verified-XXXX
EXE=target/assets/release/aotaka
"$EXE" config --match-config "$D/jstris-td.toml"
"$EXE" play --match-config "$D/s2-td.toml" --seed 42 --pps 3 --frames 360 --out "$D/s2-42.json"
"$EXE" s2-replay "$D/s2-42.json"
```

| 输入及固定版本 | 校验 | 进入决策的方式 |
| --- | --- | --- |
| [kasugai/crates/engine/data/td_templates.json](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/data/td_templates.json) | 382263 字节，SHA-256 `68d9b054085706a71ca514b1e7e43e196d625dc12d1640d0d058e24310759ba0` | [已有解析器](../../crates/engine/kasugai.rs)检查图形、消行、图内顺序、重复项并保留变式。可见供应、Hold、旋转和执行路径由本地规则再检查 |
| [zxcl/data/values.zlib](https://github.com/muse918/zxcl-pc-jstris-tbp/blob/a4964a36a7cc5b1a54d83c080097b487c880fe48/data/values.zlib) | 单个 zlib 流解压后 1680234 字节，SHA-256 `b85157a00da71ecd6cde5dd3b409bbd46165aa1920eb93941c75419c10604670` | [边界估值](../../crates/engine/src/resources/boundary.rs)仅在 Jstris 离线允许 180° 的接续条件下给可行路线排序。未知块按推断的袋状态处理，分值不能当作攻击、成功率或落点指令 |

## 可用风格及核验结果

[td-chain](../../config/styles/td-chain.toml) 继承六手战术，同时启用 `pc_overlap` 和 `pc_expectimax`，优先通过安全检查的 TD 定式，允许八个家族和 CC DPC。由比赛决定可见性和旋转。需要双方公开观测时可在 `visibility = "both"` 的模板引用 [td-response](../../config/styles/td-response.toml)。它将 [KasugAI 切换次数](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/strategy.rs#L21-L32) 与 [Rydia 全消后对四宽的选择](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/config/weights/rydia.toml#L62) 映射到本地决策器，采用 3 次确认、5 手连击差、`after_pc = "plain"`。这两份风格都需要编入 TD 表，普通构建的对局列表保持原样。

资源分支独立验收时导入八个家族共 622 个图形，开局记录从 3650 增至 36764。数量统计的是去重后的提示记录，不等于完整定式数。Jstris180 种子 2、0.1 PPS，S1/S2 种子 1、3 PPS、360 帧，三套均确认实际使用 `ka-hachimitsu`。J 第 5、16、18 手选中了附有边界分值的 PC 提示，这不表示三手都完成了全消。两季配置没有 ZXCL 标记。额外用种子 42 检查了 td-response 三套规则的公开敌情输入，meter 权限下拒绝对手观测。验收检查绑定与动作，不评估强度。合并后的实际手数和家族以当次 `manifest.json` 为准。

## 八项目其他资源取舍

| 来源 | 可直接使用或保留的边界 |
| --- | --- |
| [Cold Clear](https://github.com/MinusKelvin/cold-clear/tree/279edd7c3177ff8077f6a930193397814b281f27/opening-book/book-builder/openers) | 与[已收录的 20 个源文件](../../third_party/cold-clear/openers)逐文件比较相同，不重复打包。保留 MPL 说明 |
| [Cold Clear 2](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/default.json) | 保留[对照局面](../../tools/s2-debug/fixtures)。浮点评价中的盖洞与行转换定义和本地计分有差异 |
| [Clys](https://github.com/citrus610/clys/blob/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc/config.json) | 可作为独立协议对手。连击和消行权重使用上游量纲，不直接覆盖三规则共用风格 |
| [Nana](https://github.com/Nightcrab/nana/tree/3cb49c6cc680f07282382de2862f1aa656d9afa1/tuner) | 复用[已有优化器](../../tools/lab/optimizers)及[晋升统计函数](../../third_party/nana/gate.py)。上游发布策略和评价参数依赖各自特征顺序 |
| [KasugAI](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/config/weights/styles.toml) | 名单含九种风格，另有多份调参文件。选择与本地语义一致的开关，保留本地评分单位 |
| [Zetris](https://github.com/ZetrisAI/Zetris/blob/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82/Zetris/Zetris.csproj) | 依赖 MisaMinoNET 和 PerfectClearNET 等工程。继续使用本地 Rust 求解与路径校验 |
| [s2-bot-lab](https://github.com/61bi-234469/s2-bot-lab/tree/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85/fixtures/golden) | 复用[现有独立裁判样例](../../crates/games/tetrio/tests/fixtures/sold/README.md)，不把 S2 预期值用于 S1 和 Jstris |
| [ZXCL](https://github.com/muse918/zxcl-pc-jstris-tbp/tree/a4964a36a7cc5b1a54d83c080097b487c880fe48/data) | 只在本机接入上述值表。`proj.zlib`、`proj_ext.zlib` 是可行性过滤数据，不用它们替代实际落点校验或本地 PC 求解 |

整合后使用 `./dev assets --cached --build --test` 重新构建，三套规则重判通过。`manifest.json` 的 `games.jstris.continuations` 还要求同一手有实际并行、已确认选用、正数可解后继和条件边界估值。第 5 手有 1,260 种补全，其中 100 种可接下一轮两行硬降全消，后继条件估值为 4,027,480（`next_boundary_milli`）。这只描述该手在限定几何模型下的后继。
