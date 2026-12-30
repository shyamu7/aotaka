# 16.9 · 验收与复现

`stage16` 由 `stage15-plus` 完整工作目录继续开发。两者 Git 基点同为 `5deb72a19c66`，上一阶段实现仍在独立工作树。兼容性比较使用上一阶段的 Release 程序。

## 逐手核对

[验证脚本](verify.py)只写入 `target` 下的新目录。三套模板均取种子 42，Jstris 左右席为 0.5、0.4 PPS，两季为 3、4 PPS，上限 480 帧。每套各跑双方可见、仅来袭、仅己方。仅来袭的用例再限制为一个父节点。右席沿用六手战术模板。

| 规则与视野 | 双席落锁 | 左席完成仲裁 | 改首手 | 仅改后续 |
|---|---:|---:|---:|---:|
| Jstris 双方 | 162 | 90 | 3 | 0 |
| Jstris 来袭 | 66 | 36 | 1 | 0 |
| Jstris 己方 | 128 | 71 | 5 | 0 |
| S1 双方 | 51 | 22 | 1 | 2 |
| S1 来袭 | 56 | 24 | 2 | 0 |
| S1 己方 | 51 | 22 | 1 | 2 |
| S2 双方 | 56 | 24 | 0 | 2 |
| S2 来袭 | 56 | 24 | 1 | 0 |
| S2 己方 | 56 | 24 | 2 | 2 |
| 合计 | 682 | 337 | 16 | 8 |

每次检查原排名、唯一选中项、否决原因、加权和、首手输入、裁判确认及可见权限。136 次有对手观测，其中 130 次有可用速度估计。Jstris 限额局另有一次降级，未把应急操作当作正常仲裁。所有仅己方及仅来袭局都没有对手画像，单父节点时没有后两手奖励。

S2 双方可见局第 460 帧选择动作时，当前来袭为 1 行。候选预计攻击 5、抵消 1、送出 4。第 465 帧对手新增 1 行，至第 480 帧实际抵消 2、送出 3。脚本确认决策时的抵消不超过当时可见包，并按实走期间发生的对方送出解释差额。仅己方可见时，隐藏垃圾可能改变净送出，脚本只核对可知的输入和原始攻击等事实。

## 兼容与界面

- [兼容脚本](parity.py)用两版程序各跑 14 个旧模板，每版 1,526 次锁定。配置摘要、结果和动作轨迹一致，覆盖既有决策配置、六手战术与双席 180°。另跑第十五阶段补充版的 12 局求解与回放验证。
- 研究台浏览器另跑三局种子 42 的模板对战。Jstris 把左席进攻权重从 5 覆盖为 9，两季使用模板值。全部显示已复验。使用“改选首手”筛选，三局分别有 24、2、3 次。S2 还验证了“改选后续”和重新打开回放。
- S1 动作序列第 27 项从挖掘改为四宽，两者原始分都是 92。四宽少 12 分地形评价，多 6 分防守、1 分操作和 12 分后续，最终 84 比 77。S2 第 53 项从堆叠转入全消路线，得分 276 比 274，标签不表示当前手已经全消。
- 默认 Worker 检查通过。自适应 Worker 与原生 TBP 核对出招、首手确认、预览补全、18 行来袭的保命模式和不可见对手。

## 命令与结果

工作区 Release 702 项通过，16 项按标记忽略，另行运行其中 3 个本地对局用例全部通过。根包 `attack` 构建 247 项通过、5 项忽略。特性构建和默认构建的测试有重复。格式、严格 Clippy、Release 构建、Python 189 项、前端 28 项和生产构建通过。

```sh
cargo fmt --all --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
cargo build --release --offline --locked
cargo test --release --workspace --offline --locked --no-fail-fast
cargo test --release --offline --locked --test local -- --ignored
cargo test --offline --locked --release --features attack --target-dir target/offense
python3 -B -m unittest discover -s scripts
python3 -B -m unittest discover -s browser
python3 -B -m unittest discover -s tools/lab -t .
npm --prefix web test
npm --prefix web run build
python3 -B browser/build.py
node browser/test-worker.cjs
python3 -B browser/build.py --bot-config config/styles/adaptive.toml
node browser/test-configured-worker.cjs --adaptive
python3 -B docs/stage16/verify.py
PYTHONPATH=. python3 -B docs/stage16/parity.py ../stage15-plus/target/release/aotaka
python3 -B docs/stage15-plus/verify.py
```

配置与种子是功能验收样本。没有训练模型、做强敌配对评估或测量延迟分布。改选次数只能说明决策实际生效。
