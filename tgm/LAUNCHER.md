# Aotaka Launcher · TGM3 Ti

在 Windows 上双击 `target/desktop/AotakaLauncher/AotakaLauncher.exe`，保留旁边的 `_internal` 目录。游戏可先开或后开。支持本机验证过的 Steam TGM4 2.6.0.0、1P。WORLD 与 CLASSIC 均可选择 MASTER 或 SHIRASE。需要 ViGEmBus 和安装在 Program Files 的 PowerShell 7。不要同时开旧的手柄脚本。

1. 选择 TTT 或访客。TTT 的六个本地档案按键在窗口内输入，Xbox A 对应 A，Xbox B 对应 C。只在当前进程内使用，退出后需要重新输入。访客不加载档案。访客成绩进入 NAME ENTRY 时不发送按键，等待约 30 秒自动跳过，不主动提交 AAA。连续模式等到返回外层菜单才开始下一局。
2. 分别选择「操作规则」（WORLD / CLASSIC）和「游戏模式」（MASTER / SHIRASE）。旧配置没有规则字段时沿用 WORLD。点击「一键开始」，窗口会尝试把游戏切到前台。从标题、主菜单或「开始游戏」子菜单均可启动。不要在运行中切出游戏。
3. 取消「Aotaka 自动接管」可只开局。「仅接管」不走菜单，用于已在所选模式的普通主局，中途接管不能恢复此前的 COOL、垃圾上涨计数和预输入历史。不要从片尾接管。
4. 「连续对局」在本局结束并返回外层菜单后重复相同配置。每次启动程序都默认关闭。「停止」、F12、失焦会取消后续输入，游戏照常运行，倒计时也会继续。停止不等于暂停或退局。
5. 最小化可收至系统托盘。关闭窗口或托盘退出才断开手柄。游戏重启时等待新窗口，再手动点击开始。单实例锁仅涵盖此启动器。

配置在 `%LOCALAPPDATA%/Aotaka/launcher.json`，只保存档案类型、操作规则、游戏模式和自动接管。逐块记录在同目录的 `runs/<日期-时间>/game.jsonl`。启动器不保存游戏登录按键。没有修改游戏内存或使用 OCR。

## 模块和检查

- `launcher.py` 负责窗口、托盘、单实例、任务互斥和用户停止操作。空闲时只更新游戏状态。
- `launcher_core.py` 校验程序 SHA-256，以查询和只读权限打开进程。按模块基址加 0x1CC000 定位数据区。第 28120 个 32 位字段（从零计）可以直接指向当前场景。若对象类型为 0x18DF68，则从 +4 读取管理器（0x18CE48），再取管理器 +8 的当前场景，核对场景 +4 回指及读取前后的指针一致性。场景对象首字段减去模块基址后，0x18DFB0 为外层，0x18E428 为 Ti。外层 +44 标题对象为 0x1A38AC，+60 主菜单为 0x191200，主菜单 +16 子菜单为 0x192044。两个菜单 +21 为光标，子菜单 +28 取值依次为 1、2、5。跨页重新读取指针，过场或不匹配时不盲按。
- `ti_navigation.py` 独立处理账户、资料、规则和模式。进入额外模式时会开始限时选择。账户不符、时间不足或页面异常时检查窗口日志。未实现从错误档案或已开始的其他模式强制退局。
- `ti_frames.ps1` 只创建一次 Xbox 360 手柄。切换游戏进程时重新绑定，任务结束后回到中立。停止事件和前台检查独立于 Bot 回应。
- `ti_live.py` 和 `examples/live.rs` 沿用 Ti 实机接管器和决策引擎。只有需要接管才启动引擎进程。旧 CLI 单独使用，参考 [TI-PROBE](TI-PROBE.md)。

## MASTER 升段考试

游戏出现黄金边框和 QUALIFY 提示时，仍选 MASTER。启动器显示「MASTER 升段考试」，自动开局、仅接管和片尾都使用 MASTER 的控制流程。实机 WORLD 考试局观测到模式值 5，日志保留原值。菜单仍选择普通 MASTER（3）。规则不匹配或选择 SHIRASE 时拒绝接管。未实测 CLASSIC 考试局。

## CLASSIC 实机适配

- 规则选择页初始观测到 WORLD 的光标为 0，CLASSIC 为 1，玩家资料倒计时可能为 2。先确认页面、阶段和倒计时，切换后读取 2465855 的 0x1000 位，再确认规则。每次选模式和接管都检查规则与模式，选择错误时停止。访客和 TTT 共用同一路径。
- 参照 [Ti 规则概览](https://tetris.wiki/Tetris_The_Grand_Master_3_Terror-Instinct) 的 Sonic Drop 说明，并以本机实测为准。CLASSIC 使用现有 ARS 搜索、生成位置和旋转表。上推后可能仍有滑移、旋转和松键，最后下压锁定。因此保留整段逐帧路径。实机记录中 Xbox B（内部 C）使归一化方向增加 1，Xbox A 反向。只切换对局旋转映射，选单 A 确认与档案输入保持不变。
- `examples/live.rs` 的 JSON 请求增加可选布尔字段 `classic`，缺省为 false。回复回传规则，避免旧版引擎误用 WORLD。原 `ti_live.py` 命令行仍默认 WORLD，CLASSIC 通过启动器使用。
- 区分窗口配置和实机状态。上方状态行跟随读取的游戏规则，下方两个选项指定下一局。对局日志的 `state.world` 为 false 表示 CLASSIC，`state.mode` 为 3 表示 MASTER，2 表示 SHIRASE。

## 本地构建

从本目录执行。先将已核对的 Nefarius.ViGEm.Client 1.21.256 DLL 放到仓库根目录的 `target/`。构建脚本会核对摘要。使用 Python 3.11 和已就绪的 Rust 环境。本机 GNU Rust 工具链使用 `$env:RUSTFLAGS='-C link-self-contained=yes'`。重打包前先退出启动器。

```powershell
python -m pip install -r launcher-requirements.txt
./build_launcher.ps1
python -B -m unittest test_launcher_ui test_launcher test_ti_live
cargo test --offline --locked --release --test shirase --example live
```

单元测试不会向游戏发按键。实测时先选择访客，检查输入是否落到目标菜单、失焦后是否松键、任务结束后手柄进程是否保持不变。

## 实机验收记录

Windows Steam TGM4 2.6.0.0，访客档案，虚拟 Xbox 360，1P。2026-12-31 的记录以本机 runs 子目录名索引。匹配率只比较能从下一块确认的落点，跨阶段和最后一块不计。以下运行从启动器核心直接调用，非打包窗口点击。

- 223436 从标题进入开始游戏，逐次核对街机、对战、额外模式的光标，进入 Ti。WORLD MASTER 999，主局 642/642，片尾 298/298，片尾 3260 帧，结束阶段 17。
- 224100 等待上局结算返回后，在同一手柄进程上再次调用启动器，WORLD SHIRASE 1300，主局 830/832（n=179、423 不符）。片尾 34 个可核对落点相符后触发失焦或 F12 保护，未完成片尾。此处验证两次不同模式的交接，GUI 的连续对局选项重复同一个配置。
- 224554 开局前使用 XInput 读取测试，右键按住时按键掩码 8，触发停止事件后为 0，同一手柄随后重新绑定并进入访客 WORLD SHIRASE。主局 819/820（n=129 不符），BIG 片尾 129/129，3260 帧，结束阶段 17。游戏时间 02′42″53。结算阶段 10、页面 17 显示 NAME ENTRY，一个 A。未按键，约 30 秒后进入后续结算，随后失焦，独立只读观测确认已返回外层额外模式。
- 225858 访客 CLASSIC MASTER 999，主局 667/668（n=100 不符），片尾 274/274，3260 帧，结束阶段 17。等待访客结算后，同一只手柄继续下一局。
- 230618 访客 CLASSIC SHIRASE 1300，主局 828/832（n=237、505、603、611 不符）。BIG 片尾仅 110 帧，实机初始支点 x=5。修正了只在 WORLD 上启用居中出生的问题，离线未指定 centered_big 时仍维持原出生位置。
- 231029 修正后复测访客 CLASSIC SHIRASE 1300，主局 826/827（n=352 不符），BIG 片尾 130/130，3260 帧，结束阶段 17。

TTT 需在用户本地输入按键，启动器未迁移旧会话凭证。原 TTT 历史结果见 TI-PROBE.md，不能当作此窗口已经验证的结果。
