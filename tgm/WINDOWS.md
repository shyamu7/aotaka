# TGM3 Ti R20 · Windows 开发与复验

从仓库根目录进入 `tgm`。这是 Steam TGM4 EXTRA 中 TGM3 Ti 的独立离线引擎。它不依赖 Aotaka 主工作区，不需要 Mac 上的 OMX 会话。引擎目前不读取 Steam 状态，也不发送系统按键。以下流程用于 Windows 接手开发，实际验收环境为 macOS、Rust 1.88.0。

已有仓库可直接按下文构建。需要历史对照时，解压[迁移包](../docs/tgm3/TGM3-R20-Windows.zip)，将 TGM_R15 指向解压后的 TGM3-R20/fixtures。另见[完整交接](../docs/tgm3/WINDOWS-HANDOFF.md)和[分轮研究记录](../docs/tgm3/README.md)。

## 构建和冒烟测试

安装 [Rust 1.88 或更新版本及 MSVC 构建工具](https://rust-lang.org/tools/install/)。以下使用 PowerShell 和 Cargo 默认输出目录。首次构建需要下载锁文件中的依赖。

```powershell
Set-Location .\tgm
cargo build --release --locked --bins --examples
if ($LASTEXITCODE -ne 0) { throw "Build failed" }
$bot = '.\target\release\tgm.exe'
$delivery = '.\target\release\examples\delivery.exe'
& $bot run ti-master srs 42 3000 --gm-exam | & $bot verify
& $delivery --check-fresh shirase srs 91762031 replan 0 2> .\target\check-fresh.log | & $bot verify
```

两局离线参考结果分别是 `phase=Complete grade=GM` 和 `phase=Complete grade=S13`。第一局为模拟考试。verify 只检查回放一致性，顶出或中途结束也可能通过。模式、策略和参数见 [README](README.md)。

## 重建五个跨块按键回归用例

在同一个 PowerShell 窗口、仍在 tgm 目录下，先用未改动的 R20 生成基线，再开始开发。也可以将环境变量 TGM_R15 指向迁移包内的 fixtures 目录，跳过生成。保留基线，避免用待测改动重新生成对照。

```powershell
$env:TGM_R15 = Join-Path $PWD 'target\r20-fixtures'
New-Item -ItemType Directory -Path "$env:TGM_R15\tgm-91762031","$env:TGM_R15\tgm-91762032" -ErrorAction Stop | Out-Null
$cases = @(
    'shirase-srs-91762031 shirase srs 91762031 3000'
    'exam-srs-91762032 ti-master srs 91762032 3000 --gm-exam'
    'normal-srs-91762032 ti-master srs 91762032 3000'
    'shirase-ars-91762032 shirase ars 91762032 3000'
    'shirase-srs-91762032 shirase srs 91762032 3000'
)
foreach ($case in $cases) {
    $name, $params = $case -split ' ', 2
    $seed = ($name -split '-')[-1]
    $file = Join-Path $env:TGM_R15 "tgm-$seed\$name.json"
    $arguments = $params.Split(' ')
    $json = & $bot run @arguments
    if ($LASTEXITCODE -ne 0) { throw "Generation failed for $name" }
    [IO.File]::WriteAllText($file, ($json -join "`n"), [Text.UTF8Encoding]::new($false))
}
```

```powershell
cargo test --release --locked -- --include-ignored
if ($LASTEXITCODE -ne 0) { throw "Tests failed" }
cargo test --release --locked --examples
if ($LASTEXITCODE -ne 0) { throw "Example tests failed" }
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
```

R20 共 73 个库及集成测试、1 个示例测试和 1 个文档测试。[probe_edges](tests/replan.rs) 先检查原拒发和改道结果，再报告计时探针。五处零入场等待冲突均可改道，三次 BIG 保留完整锁定结果，两次 MASTER 同格但多用一帧。逻辑通过不保证全部探针准时。

## 下一步验证

1. **先测本机时限。** 将上面的 --check-fresh 换成 --fresh，分别用 strict、replan、sprint 和预留 0，按局记录退出码、失败帧及耗时。每手 16667 微秒只覆盖 deliver，不含设备传输。R20 终审修复前交叉测试 replan 为 22/24，sprint 为 23/24，三次超时约 17、29 和 132 毫秒。终审后仅做定向复验，根因仍未定位。
2. **再做同机只读观测。** 记录 Steam Build、模式、规则、速度段、COOL、设备和同步设置。先确认可用的非 OCR 数据源。按普通入场、消行、跨段和 BIG 分开核对 DAS、ARR、方向预充、旋转边沿和 Hold。缺可靠观测时用回放驱动适配器，保持停发。
3. **按锁定边界验证交付。** 从 [delivery 示例](examples/delivery.rs) 和 [DeliverySession](src/runtime/session.rs) 开始。每局独立会话，使用真实 held、当前块和三个可见预览。规划前后重新采样，同一帧也要增加 serial。计划外按键须更新 history_epoch。仅在整批含尾部松键都已接受时确认队列。失焦、漏帧、超时或失配时停发并取消旧队列，确认清空后从可靠新观测重新规划。分开记录排队时间和游戏实际采纳帧。
4. **最后再评估策略。** 改道、提前截止和 Sprint 均为可选项。种子 384715921–923 上 SHIRASE 的 12 对离线样本平均缩短 228.4 个主游戏帧，MASTER 的 12 对逐手一致。三种种子重复用于不同场景，后续应另取未参与开发的种子，同预算比较评级、片尾、游戏帧和超时率。
