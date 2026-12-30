# 对战引擎与外部资源

标准构建直接使用 **PCF 求解器、Cold Clear 的 20 份定式源文件和 KasugAI 的四宽判断方法**。另外可在本地编入 KasugAI 的八组 TD 图谱。对手程序、规则测试样例、候选动作三者分开使用。对手程序和研究模型都不参与默认出招。

## 八个项目的使用边界

| 固定源码 | 采用内容 | 使用位置与限制 |
|---|---|---|
| [Cold Clear · 279edd7](https://github.com/MinusKelvin/cold-clear/tree/279edd7c3177ff8077f6a930193397814b281f27) | 原始 Fumen 定式、同版本 PCF 接口、外部对手 | 内建 `cc-` 定式，导入棋盘、方块、镜像、余袋和保留块条件。没有导入上游整张评分图。原始文件保留 [MPL-2.0](cold-clear/LICENSE) |
| [Cold Clear 2 · ed8b193](https://github.com/MinusKelvin/cold-clear-2/tree/ed8b19327b6bd1410ddd873d8611485bd45d8fae) | 本机独立 TBP 对手 | 由对手自己的进程运行搜索。没有把它的估值作为本地攻击结算 |
| [KasugAI · 15b8bae](https://github.com/fiss-vinbows/Tetris-KasugAI/tree/15b8bae28702a2fa03c381ed3cd3e9f948e5378e) | 四宽井壁、井底与连击潜力，TD 模板导入器，外部对手 | [四宽判断](../crates/engine/src/policy.rs) 与 [转换器](../crates/engine/kasugai.rs) 按 [MIT](kasugai/LICENSE) 适配。图谱由本地使用者提供，见下文 |
| [Nana · 3cb49c6](https://github.com/Nightcrab/nana/tree/3cb49c6cc680f07282382de2862f1aa656d9afa1) | 外部 TBP 对手、S1 计分和旋消边界参考 | 同时核对它锁定的 [ShakTrisLib](https://github.com/Nightcrab/ShakTrisLib/blob/d8093fa9a592a3b5b2cc0daf1d9dde34a31bf49c/src/engine/modes/TetrioS1.hpp)。Nana 的评估特征与本机不同，未套用权重 |
| [s2-bot-lab · 21cf3aa](https://github.com/61bi-234469/s2-bot-lab/tree/21cf3aa54e51ea4efedbecbdff2f31fa001b8d85) | 原样使用 21 个 S2 规则样例 | [样例、MIT 许可与差异](../crates/games/tetrio/tests/fixtures/sold/README.md)。全消加成、可达性、涨行上限与倍率取整分别对照，保留本地裁判口径 |
| [clys · ccae45f](https://github.com/citrus610/clys/tree/ccae45fc3e30c3d3432af2b06d5b4f7f2e8dfbcc) | 本机独立 TBP 对手 | 用本机 Jstris 路径生成器重新确认对手建议。在本次 macOS 环境以 x86_64 兼容方式编译 |
| [zxcl · a4964a3](https://github.com/muse918/zxcl-pc-jstris-tbp/tree/a4964a36a7cc5b1a54d83c080097b487c880fe48) | 单独核对上游连续全消条件。可在本地为离线 Jstris180 [编入固定版本的终局值表](../docs/stage15-plus/resources.md) | 空 Hold 加六枚可见块时原版无法起步。已有首枚 Hold、六枚可见时能运行。非空盘重建不支持。当前快照未发现明确的再分发许可，未打包源码、值表、投影表或 WASM |
| [Zetris · f2cfbe1](https://github.com/ZetrisAI/Zetris/tree/f2cfbe17a2c778f8d01e86e06f1fbe2dc8a9df82) | 参考 PC 建议与实走路径分离的做法 | 该版 C# 宿主依赖 MisaMino、PerfectClearNET 等外部组件。未将 Windows 依赖接入 Rust / WASM，也未替代为虚构的兼容接口 |

对手互通的实际结果和参数见[阶段说明](../docs/stage11.md)。表中提交号标明核对过的源码。已有本机二进制另用握手信息和 SHA-256 标识，不能仅靠项目名认定二者相同。

## 12.9 调试资源

- [S2 对照](../docs/stage12/12.9/parity.md)复用 Cold Clear 2 的四组棋盘和 s2-bot-lab 的两份固定测试样例。分别保留 [Cold Clear 2 MIT 许可](../tools/s2-debug/LICENSE-cc2)和 [s2-bot-lab MIT 许可](../tools/s2-debug/LICENSE-sold)。上游原生和 WASM 测试从指定的可信克隆临时构建。
- [投影检查](../tools/lab/projection.py)从本机 zxcl 固定提交临时提取并执行上游 probe。没有打包其源码或表，也没有装进实战引擎。
- [来源对照](../docs/stage12/12.9/coverage.md)逐项标明本地适配。候选表使用 Aotaka 自己的动作和整数评价。Nana 的 eval_dump 从自建模拟局面导出当前块种，不能替换本地双席回放的实走与分值。

## 12.8 离线工具

- [Nana 的优化器接口、PSO、SPSA 和 CMA-ES](../tools/lab/optimizers/optimizer.py)保留 [MIT 许可](../tools/lab/optimizers/LICENSE)，将[接口](../tools/lab/optimizers/contract.py)与工厂分开并调整算法导入路径。[对手拟合和序贯判定](nana/README.md)保留同一提交的必要函数。它们只供本机离线分析。
- [S2 回放来源、移植范围与许可](../tools/replay/vendor/README.md)列出直接使用的解析器和模拟器子集。依赖只装在工具目录。
- [逐项对照](../docs/stage12/12.8/coverage.md)说明 Cold Clear 种群选择、KasugAI 战术检查和标签、clys 长连击统计与本地口径的差异。

## PCF 与 Cold Clear

[PCF · 64cd955](https://github.com/MinusKelvin/pcf/tree/64cd95557f3cf56e11e4c91a963fce9700d85325) 由 [Cargo 清单](../crates/engine/Cargo.toml) 固定到提交，使用 [MIT 许可](pcf/LICENSE)。构建阶段由 [fumen 0.1.2](https://crates.io/crates/fumen/0.1.2) 解码，保留 [MIT 许可](fumen/LICENSE)。两者版权归 MinusKelvin。首次构建需要取得锁定依赖。引擎运行时无需下载表或启动求解服务。

[openers/](cold-clear/openers/) 为 [Cold Clear 原始目录](https://github.com/MinusKelvin/cold-clear/tree/279edd7c3177ff8077f6a930193397814b281f27/opening-book/book-builder/openers) 的逐字节副本，保留原注释和原始链接。上游目录采用 [Mozilla Public License 2.0](cold-clear/LICENSE)。分发含这些图谱的构建时，应保留许可说明，并提供对应版本的源文件获取方式。

> The Cold Clear opening files in `cold-clear/openers/` are unmodified source files from MinusKelvin/cold-clear, revision `279edd7c3177ff8077f6a930193397814b281f27`. They are available under the Mozilla Public License, v. 2.0. The source files and license are provided alongside this notice.

[构建脚本](../crates/engine/build.rs) 解码带动作的 Fumen 页，按原页顺序和左右镜像生成候选。兼容 [book-builder 的袋注释](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/opening-book/book-builder/src/main.rs) 和 [额外保留块语义](https://github.com/MinusKelvin/cold-clear/blob/279edd7c3177ff8077f6a930193397814b281f27/opening-book/src/data.rs)。导入器跳过非落锁页，遇到和余袋不符的后缀即停止该序列。未执行上游全排列、收益回传和无动作的 PC 终点展开。这里的 3,650 条指含供给条件的候选，不能据此推断完整定式数或成功率。

[查询器](../crates/engine/src/resources.rs) 用棋盘列和余袋匹配，核对当前块与 Hold。袋状态未知时不使用要求袋状态的候选。原生端与 Worker 共用同一紧凑表。两套游戏还会验证按键、锁定和来袭影响，命中图谱并不承诺一定走这手。

## 选用 KasugAI 的 TD 图谱

上游 [导出工具](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/tools/export_td_templates.py) 标明图形来自另一项目 TBA 和テトリス堂。代码采用 MIT，图形的独立再分发授权未确认。仓库收录转换器和自造的小型测试输入。原始图谱、编译后的完整数据和对手程序仅留在本地构建目录。请只使用有权使用的本地副本。

在 Aotaka 根目录运行下列命令。`KASUGAI` 指向本地源码目录，`git show` 只读取固定版本。

```sh
mkdir -p target/kasugai
git -C "$KASUGAI" show 15b8bae28702a2fa03c381ed3cd3e9f948e5378e:crates/engine/data/td_templates.json > target/kasugai/td_templates.json
shasum -a 256 target/kasugai/td_templates.json
AOTAKA_KASUGAI_TEMPLATES="$PWD/target/kasugai/td_templates.json" \
  cargo build --release --locked --target-dir target/kasugai
target/kasugai/release/aotaka config --match-config config/matches/s1-pc.toml \
  --set 'left.opening.allowed=["ka-bakery-td"]'
```

核对版本的 JSON 摘要为 `68d9b054085706a71ca514b1e7e43e196d625dc12d1640d0d058e24310759ba0`。八组共 622 张图，转换后新增 33,114 条不同候选，合计 36,764 条。转换处理需最后放置的块、前置占格和跨消行图形，沿用本地对战的可达性与战术权限。没有导入上游的默认跳过名单、神经网络或策略排序。

| 原名 | 配置名 | 原名 | 配置名 |
|---|---|---|---|
| ホットケーキ積み | `ka-hotcake` | くろみつ砲 | `ka-kuromitsu` |
| PC-Spin | `ka-pc-spin` | 皐月積み | `ka-satsuki` |
| ベーカリーTD | `ka-bakery-td` | タンドリーチキン積み | `ka-tandoori` |
| 迷走砲 | `ka-meisou` | はちみつ砲 | `ka-hachimitsu` |

要让研究台使用这份库，在同一条命令中指定 `AOTAKA_KASUGAI_TEMPLATES="$PWD/target/kasugai/td_templates.json" ./dev web`。这会构建默认位置的可选版本。再次运行无此变量的 `./dev build` 即恢复标准版本。无需在运行期访问图谱。标准构建遇到 `ka-` 名称会报错，避免无声退回另一组定式。
