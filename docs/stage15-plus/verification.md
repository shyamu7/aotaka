# 15.I · 验收记录

工作树 `stage15-plus` 从 `stage15` 的完整未提交实现继续，两者 Git 基点都是 `5deb72a19c66`。比较基线使用初版第十五阶段的独立 Release 程序。仅比较 Git 提交无法看到两个工作树之间的差异。

## 构建与回归

| 检查 | 本次结果 |
|---|---|
| Rust 格式、工作区全部目标严格 Clippy、默认 Release 构建 | 通过 |
| 工作区 Release | 679 通过，16 个标记为忽略。另行运行其中 3 个本地对局与 2 个 Jstris 落点测试，全部通过 |
| 根包 `attack` 特性，独立目标目录 | 247 通过，5 个忽略。此构建与默认构建存在重复用例 |
| Python | scripts 131、browser 5、研究台 51，全部通过 |
| Web | 25 项通过，类型检查和生产构建通过 |
| Worker | 默认、原战术模板及六手模板均与原生对照。覆盖握手、出招、确认、余袋、晚到预览及单线程限制 |
| 本地浏览器 | 通过研究台新建 Jstris 180°、S1 和 S2 三局，种子 42。三局均显示已复验，点击逐手记录可见四宽及转型、并行 PC 等信息 |

首次工作区运行的文档测试遇到同一目标目录并发重编后依赖文件缺失。重编结束后复跑全工作区，含文档测试，退出码 0。六手 Worker 最初对空 Hold、未知余袋也要求六层。核对[可见深度](../../crates/engine/src/preview.rs)后拆成三例，分别验明未知袋五手、已有 Hold 六手和唯一袋末六手。未用隐藏块补足深度。

```sh
cargo fmt --all --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
cargo build --release --offline --locked
cargo test --release --workspace --offline --locked --no-fail-fast
cargo test --release --offline --locked --test local -- --ignored
cargo test --release --offline --locked -p aotaka-jstris --lib -- moves::tests:: --ignored
cargo test --release --offline --locked --features attack --target-dir target/offense
python3 -B -m unittest discover -s scripts
python3 -B -m unittest discover -s browser
python3 -B -m unittest discover -s tools/lab -t .
npm --prefix web test
npm --prefix web run build
python3 -B browser/build.py
node browser/test-worker.cjs
python3 -B browser/build.py --bot-config config/styles/campaign.toml
node browser/test-configured-worker.cjs --campaign
python3 -B browser/build.py --bot-config config/styles/campaign-deep.toml
node browser/test-configured-worker.cjs --campaign-deep
```

## 回放证据

[补充验证脚本](verify.py)生成独立临时目录。每套跑双线程、单线程、双线程且限一个父节点三局，每局双方共 36 次锁定。左席设置 `tactics.pc="force"`，用来覆盖 PC 路径。Jstris 每方 0.1 PPS，S1 和 S2 每方 3 PPS、360 帧。表中单、双线程的 PC 时点按左方第 1 手开始计。

| 套件 | 种子 | 双线程派发 | 产生重置估计的手数 | 实走全消 |
|---|---|---|---|---|
| Jstris | 2 | 14 | 2 | 第 13 手 |
| Jstris 180° | 2 | 14 | 2 | 第 13 手 |
| TETR.IO S1 | 1 | 10 | 1 | 第 10 手 |
| TETR.IO S2 | 1 | 9 | 2 | 第 10 手 |

- 默认构建 12 局、432 次锁定。单线程与双线程的 Jstris 回放帧、两季动作和事件、重置估计及 PC 时点一致。单线程和限一个父节点时均未派发额外线程。限额各局没有在该时间内完成 PC，不要求与不限额时选招一致。
- 可选 ZXCL 构建对相同用例再跑 12 局，只有允许 180° 的 Jstris 非限额局产生值表结果，每局两手。普通 Jstris 和两季配置摘要与未装表程序相同。两季记录还由未装表程序交叉复验。值表只参与比较候选，未要求装表前后选招永远一致。
- [初版战术验证](../stage15/verify.py)覆盖三规则下正常、单父节点和关闭战术三组，共 9 局、816 次锁定。核对首步确认、实走结算与关闭项。
- [兼容性脚本](../stage14/verify.py)对照 7 套未开启多手战术的配置，双方每个版本各 816 次锁定。核对配置摘要、对战结果和实际操作轨迹。这些固定输入的结果一致，不能外推所有种子，也不要求开启战术后复刻初版行为。

```sh
python3 -B docs/stage15-plus/verify.py
python3 -B docs/stage15/verify.py
PYTHONPATH=. python3 -B docs/stage14/verify.py ../stage15/target/release/aotaka
# 仅有权使用固定值表且已按资源专题准备文件时执行以下两行
AOTAKA_ZXCL_VALUES="$PWD/target/zxcl.local" cargo build --locked --release --offline --target-dir target/zxcl
python3 -B docs/stage15-plus/verify.py target/zxcl/release/aotaka
```

测试基于指定位置、种子与模板。没有做同预算强敌配对、延迟分位统计或线上对战。11 个其余忽略用例未运行，涉及旧策略专项、离线导出及其他模式。
