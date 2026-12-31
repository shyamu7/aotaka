# TGM3 Ti 独立引擎 · Windows 开发交接

2026-12-31 · R20 验收快照 · tgm 0.1.0 · Rust 1.88.0 · MIT

**下载并解压 [TGM3-R20-Windows.zip](TGM3-R20-Windows.zip)，从包内 `tgm/Cargo.toml` 开始。** 这是 Steam TGM4 EXTRA 中 TGM3 Ti 的离线 Bot，支持 MASTER、SHIRASE 各自的 CLASSIC（ARS）和 WORLD（SRS）。四个研发会话已完成 R18–R20 并待命。Windows 下一步是先复现离线结果，再确认同机游戏状态和按键时序。尚未接入 Steam 客户端，也没有证明 Windows 可以实时稳定交付。

## 1. 拿对版本

R20 已通过提交 `9c2101a` 合入主分支。可以直接用[仓库源码](../../tgm/README.md)，按[仓库版 Windows 指南](../../tgm/WINDOWS.md)运行。下面的命令按独立 ZIP 目录编写，适合复现历史实验。包内原始文档提到的未提交状态仅适用于打包时。迁移包不带 Git 历史、Mac 构建产物、账户、OMX 状态或真实游戏文件。

| 目录 | 内容 |
|---|---|
| [tgm](../../tgm/README.md) | 可独立构建的 Rust 工作区。包含源码、测试、例程、Cargo.lock 和许可证。直接依赖 serde、serde_json，无 Aotaka 路径依赖 |
| 包内的 fixtures | 80 份离线回放。base 为 731058 的 8 条，三个 tgm-9176203x 目录合计 24 条，pairs 为 24 对共 48 条 |
| 包内的 evidence | 版本摘要、五例定位、配对结果、超时原始记录和复验摘要。完整迁移清单见 [SHA256SUMS.txt](SHA256SUMS.txt) |
| [研发记录](omx-r18/REPORT.md) | 历史结论和样本边界。包内保留精选证据，分轮结果见[研发索引](README.md) |

解压到新目录，保留同级的 `tgm` 和 `fixtures`。先留一份只读基线，后续修改在独立工作副本进行。若纳入已有 Git 仓库，遵循该仓库的分支和工作树约定。

## 2. Windows 首次启动

建议使用 x64 Windows、[Rust 官方安装器](https://rust-lang.org/tools/install/) 和 MSVC C++ 构建工具。首测优先用 1.88.0，锁文件随附，首次构建需要联网下载依赖。以下在 **PowerShell、解压后的包根目录** 运行，假设 Cargo 使用默认 target 目录。

### 校验与构建

```powershell
Get-Content .\SHA256SUMS.txt | ForEach-Object {
    $hash, $file = $_ -split '  ', 2
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256 -ErrorAction Stop).Hash -ne $hash) {
        throw "Checksum mismatch $file"
    }
}
Set-Location .\tgm
rustc --version
cargo --version
cargo build --locked --release --bins --examples
if ($LASTEXITCODE -ne 0) { throw "Build failed" }
$env:TGM_R15 = (Resolve-Path ..\fixtures).Path
cargo test --locked --release -- --include-ignored
if ($LASTEXITCODE -ne 0) { throw "Tests failed" }
cargo test --locked --release --examples
if ($LASTEXITCODE -ne 0) { throw "Example tests failed" }
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
```

首次缺少检查工具可执行 `rustup component add rustfmt clippy`。迁移副本已在 macOS 上用新构建目录跑通 73 个库和集成测试、1 个文档测试及 1 个示例测试，80 份回放均已复验。Windows 和 PowerShell 命令尚未实机执行。若 `probe_edges` 报找不到文件，检查 `$env:TGM_R15` 是否直接包含 `tgm-91762031` 与 `tgm-91762032`。

### 最小复验

下面仍在 `tgm` 目录。给原生程序传 JSON 时用管道，避免 Windows PowerShell 5.1 的文件重定向编码差异。

```powershell
$bot = '.\target\release\tgm.exe'
$delivery = '.\target\release\examples\delivery.exe'
& $bot run ti-master srs 42 3000 --gm-exam | & $bot verify
& $delivery --check-fresh shirase srs 91762031 replan 0 2> .\check-fresh.log | & $bot verify
& .\target\release\examples\pair.exe ..\fixtures\pairs\shirase-srs-384715921-replan.json ..\fixtures\pairs\shirase-srs-384715921-sprint.json
```

本次 Mac 实测第一条为 `phase=Complete grade=GM`，第二条为 `phase=Complete grade=S13`，第三条为 `delta_frames=-191`。这是模拟考试和离线片尾结果。回放可通过校验但停在中途或顶出，必须另看 phase、grade、level。管道末端只反映 verify 的退出状态，生成端异常还要查日志。

### 复现五处冲突与实时窗口

```powershell
cargo test --locked --release --test replan -- --include-ignored --nocapture
& $delivery --fresh shirase srs 91762031 replan 0 1> $null 2> .\timed-replan.log
$LASTEXITCODE
Get-Content .\timed-replan.log -Tail 5
```

`--check-fresh` 用宽限窗口验证逻辑。`--fresh` 每手限制 16,667 微秒，失败时保留首个失败现场。用新日志名重复，分别跑 strict、replan、sprint。最后的 0 是首搜提前截止预留微秒数。普通 CLI 的 `run` 不设墙钟上限，不能替代这项测试。CLI 用 ti-master / shirase 和 --gm-exam / --race，delivery 用 normal / exam / shirase / race。完整参数见 [引擎 README](../../tgm/README.md)。

## 3. 已完成的研发和结论

- **R14** 完成独立逐帧引擎、回放和输入日程。R11 的 800 局里 799 局达到对应目标，731058 的 SHIRASE ARS 在 999 级顶出。此批是历史基线，不代表 R20 的成功率。
- **R15–R17** 增加严格交付会话。旧回放 24/24 可复验，连续输入只有 19/24 全程可发。其余五处在零入场等待时仍按着同向旋转键，没有新的按下边沿。部分 DAS 预充与多井惩罚均未证明稳定收益，保留为实验选项。
- **R18–R20** 五处冲突都找到合法改道。3 次 BIG 保留完整锁定结果，2 次 MASTER 保留格子但多用一帧。宽限下新局 32/32 走到终局，含一次顶出。终审后复验 188 条记录，包含重复场景。原始轨迹不改写，改道后从实际执行的动作继续新局。
- **默认行为** 保持保守。严格会话用 `DeliverySession::new`，改道用 `with_replan`。Sprint 仅对 SHIRASE 主游戏、无洞且最高不超过 8 的局面计入路径与下次入场成本。Sprint、改道、提前截止都需要显式选择。旧版本无法解析新策略名。

### 同预算结果

[24 对原始结果](omx-r18/r19/00/hold/pairs) 中双方都开改道、预留为 0，单线程，当前块加三个可见预览，自适应搜索上限 12×5，最多 3000 手。表中为主游戏平均帧数，越低越快，另有 3238 帧片尾。

| 场景 | CLASSIC 对照 → Sprint | WORLD 对照 → Sprint | 两侧结果 |
|---|---:|---:|---|
| MASTER 普通 | 14442.3 → 14442.3 | 14103.3 → 14103.3 | MM |
| MASTER 模拟考试 | 14442.3 → 14442.3 | 14103.3 → 14103.3 | GM |
| SHIRASE | 10810.3 → 10544 | 10296 → 10081.3 | S13 + BIG |
| SHIRASE 竞速 | 10758 → 10524 | 10283.7 → 10085 | S13 + BIG |

SHIRASE 12 对均缩短，平均少 228.4 帧，只有 384715921–923 三个独立种子。它们现在属于已知回归样本。MASTER 12 对逐手一致，竞速优化仍待做。731058 的 ARS 在 Sprint 下完成 S13，单例不证明稳定性。

### 还没解决的实时问题

[交叉测试](omx-r18/r20/00/cross/status) 中 replan 跑完 22/24，sprint 跑完 23/24。三次超时约 17.11、28.55、132.38 ms。交叉批次使用终审修复前的版本。终审修复了出生前到期的处理，随后原八条、八条定向改道和一条 Sprint 均跑完，见[定向结果](omx-r18/r20/00/post/status)。这不等于最终版本已重新通过完整交叉测试。

计时只覆盖 `deliver` 调用，包括模拟采样和校验，不含外部传输或游戏实际采纳。提前预留 500 或 2000 微秒均未显示稳定收益，默认 0。超时根因尚未定位，不能仅凭最大值判断是搜索还是系统调度。

## 4. Windows 接入顺序

**先在同一台 Windows 机器上做只读观测，暂不发键。** 当前没有经过验证的 Steam 状态来源，沿用此前不依赖 OCR 的方向。若无可靠、获授权的状态来源，先用离线回放驱动适配器，明确标记缺失字段，不从下一个画面猜测已执行动作。

| 阶段 | 工作 | 验收与停止条件 |
|---|---|---|
| W1 离线复现 | 记录 Windows 版本、CPU、电源设置、Rust 版本、引擎摘要。先顺序跑上面的测试，再复跑原八条和 24 对 | 区分失败、顶出和完成。记录每手耗时与首次失败，不以重跑成功覆盖原失败 |
| W2 只读观测 | 记录 Steam Build、模式、规则、等级、速度段、COOL、设备、刷新率及 V-Sync。每次锁定生成同局标识、采样序号、绝对帧、完整局面和键位 | 用真实锁定结果检查预测，首次分歧时保留前后输入与局面。无法确认同局、同帧轴或键史就停在观测阶段 |
| W3 输入校准 | 分普通锁定、消行、跨段、零 ARE 和 BIG 测 DAS、ARR、松键、反向、IRS、IHS、Hold、旋转边沿及延迟 | 重点查消行动画哪些帧能蓄力、同键需否松开、可否跨锁继承。MASTER 按 COOL 后速度段记录，不能只看显示等级 |
| W4 受控交付 | 先做不发键的对照，再在可控环境小范围验证输入，单独记录采样、搜索、排队、送出、采纳时间和实际锁点 | 失焦、换局、漏帧、人工插入按键、超时、批次部分接受或局面不符时停发。撤销外部队列并确认清空，取得新可靠观测后再规划 |
| W5 策略评估 | 时间稳定后再用未见种子跑配对。MASTER 单独优化竞速，SHIRASE 复查 Sprint 稳定性 | 固定可见信息、预算与线程，分别报告评级、片尾完成率、游戏帧、拒发、超时、p50/p95/p99 和最大耗时 |

### 适配器最小约定

1. 用 [Observation](../../tgm/src/runtime.rs) 表达锁定边界的完整 Position、当前块与三个可见预览、真实 held。模拟供给和隐藏块只能用于裁判与回放。按键必须区分独立旋转键。
2. 每局一个 [DeliverySession](../../tgm/src/runtime/session.rs)。`Sample.session` 不跨局复用，`serial` 同帧复查也严格增加，`frame` 与引擎用同一绝对帧轴。计划外按键即使最后恢复原状也要推进 `history_epoch`。
3. 规划前与交付前各采样一次。仅在确认队列清空时用 `Queue::Empty`，整批含尾部松键全部接受才用 `Queue::Accepted(batch.id)`。引擎无法替外部适配器撤回按键。不能补发错过的帧，不能放宽截止条件换成功率。
4. 用 [QueryPerformanceCounter](https://learn.microsoft.com/en-us/windows/win32/sysinfo/acquiring-high-resolution-time-stamps) 等单调时钟测量各段耗时，分开记录游戏帧号。若使用 [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)，返回值只反映插入输入流的事件数，仍须通过下一次真实观测核对游戏实际采纳情况。

### 代码入口

| 要看什么 | 从哪里开始 |
|---|---|
| 对接样例与日志格式 | [examples/delivery.rs](../../tgm/examples/delivery.rs) 的 fresh、step、accept，先替换模拟观测和外部队列这一层 |
| 零 ARE 改道 | [replan.rs](../../tgm/src/runtime/session/replan.rs)、[五例回归](../../tgm/tests/replan.rs)、[历史冲突](omx-dev/r17/00/edges.txt) |
| 状态、时序与输入 | [position.rs](../../tgm/src/position.rs)、[ti.rs](../../tgm/src/ti.rs)、[timing.rs](../../tgm/src/timing.rs)、[controls.rs](../../tgm/src/controls.rs)、[motion.rs](../../tgm/src/motion.rs) |
| 搜索、策略、落点 | [search.rs](../../tgm/src/search.rs)、[ti_policy.rs](../../tgm/src/ti_policy.rs)、[routes.rs](../../tgm/src/motion/routes.rs) |
| 失配与回放 | [交付测试](../../tgm/tests/delivery_session.rs)、[replay.rs](../../tgm/src/replay.rs)、[pair.rs](../../tgm/examples/pair.rs) |

## 5. 给 Windows 新会话的首条任务

> 先读 WINDOWS-HANDOFF.md 和 tgm/README.md。以迁移包 R20 为基线，先校验 SHA256SUMS.txt，在 Windows 本机做 W1。保留原件和所有失败日志，分别报告构建、五例重规划、原八条连续交付及同预算配对结果。先确认能否通过可靠的非 OCR 方式得到 W2 必需的字段，列出证据和缺口。未确认状态与按键采纳前保持只读，不改默认策略，不把离线成绩当作实机结论。
