# Jstris 对战实力复盘

保留 `tactics` 为默认。先看会造成死亡、又还有时间换招的局面。半转作为合法操作继续支持，全消作为可能性提示继续保留。两者的权重和响应阈值暂缓调整。

## 哪些证据改变了优先级

| 观察 | 影响 | 还缺什么 |
|---|---|---|
| [关掉半转的同供给对战](jstris-rotation-results.md) | 130716 手中，挖掘或续连有半转独有机会的 164 个时点只占 0.125%。采纳和放弃各有反例，整局配对得分差 +0.001953，95% 区间 [−0.023438, +0.029297]。保留按键，不再单独给半转加分 | 发现同一类漏解，或在独立等时强敌样本上出现明确收益再查 |
| [全消预警](jstris-rotation-results.md) | 静态求解不计到期垃圾，清空原挂包才能解释 131 窗差异。能更早获得警告并不说明应立刻打掉一个高连机会 | 有效干预要有能及时行动的公开信息、真实压顶风险和更安全的替代首手 |
| [512 局防守](jstris-rotation-results.md) | 仅 31 个窗口同时有高位风险和零攻单消，20 个满足预测要求，但原路线都过了安全检查。暂停放宽防守阈值 | 用有真实压力的独立败局验证可逆性，不能从不同结果反选预警条件 |
| [原单消分叉](jstris-results.md) | 留下的普通单消常用于挖掘、阻挡、接连或保留后续全消。用反事实看是否错过机会，不按总次数处罚 | 需要比较连续来包时清障、换洞、续连和净送的实际成本 |

## 外部资料怎样落到验证上

- [硬降论坛的挖掘指南](https://harddrop.com/wiki/Anonymous%27s_Downstacking_Guide)、[中文实战笔记](https://hackmd.io/yawfzC4mS_SUuI6V0ZqlJQ)、[日文掘削教学](https://tetrisch.github.io/main/dig.html)都提出看下一处洞。结合 [How to Tetris 的换洞示例](https://howtotetris.com/downstacking/)和[半整齐垃圾的取舍](https://howtotetris.com/advanced-downstacking/)，把当前能清多少、是否挖掉真垃圾、上段同洞长度、洞上覆盖、立刻能用的 I 及下一处换洞分开。允许暂时盖住能很快重开的洞。Hard Drop 只取得检索收录的正文，未据其图推算实战结果。
- [FOUR 的 Donation](https://four.lol/mid-game/donation/)提示搭盖有地形成本。[Parapet 的第一幅 TSS 图](https://four.lol/methods/parapet/)给出三行直井上先单消、再四消的反例。[Fancy T-Spin 的 SL 变式](https://eight04.github.io/fancy-t-spin/donation/sl/)作为几何线索，不搬入图集。图示不保证在只有五预览时能作出同一选择。
- [Tetris Wiki 的多人技巧](https://www.tetris.wiki/Multiplayer_techniques)和[玩家的攻防分析](https://galactoidtetris.wordpress.com/2024/03/16/how-to-win-a-tetris-match/)提供抵消与吃包反打的假设。按[站点指南](https://jstris.jezevec10.com/guide)区分阻挡方式。本地采用全阻挡、500 ms、非消行时收齐到期包。双方同刻先各自结算，再交换净送。因此追踪的是每包实际上涨量，不能直接相加攻击与挖掘来替代胜负。
- [Blockfish 739953f](https://github.com/blockfish/blockfish/blob/739953f9331b7648f269fc52cff5aae330108ccd/blockfish-engine/src/ai/eval.rs#L41-L64)从盖洞上方互不相连的空区估算所需块数。[搜索终点](https://github.com/blockfish/blockfish/blob/739953f9331b7648f269fc52cff5aae330108ccd/blockfish-engine/src/ai/b_star.rs#L29-L48)以触及底行为特殊目标。它优化单人挖掘。本项目只借用比较“剩余几手能开洞”的问题，不引入 LGPL-2.1 源码或那套阈值。
- [法政大学的动态评价研究](https://hosei.ecats-library.jp/da/repository/00030747/gradse_65_22R4121.pdf)用双方状态改权重。表 3 的五种方案在各自 100 场复验里最高为 50%，训练时短局组高胜率容易误导。[多智能体学习项目](https://cs224r.stanford.edu/projects/pdfs/224R_Paper__1_.pdf)与单人预训练模型对比，未提供本地同规则同预算对标。保留按对手压力分组、训练与复验分开的做法，不直接套用模型成绩。
- [Cold Clear 2 ed8b193 入口](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/main.rs)默认使用[内建权重](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/default.json)，普通单消代价与完整旋单、连击和全消覆盖分别计算。[实际入口](https://github.com/MinusKelvin/cold-clear-2/blob/ed8b19327b6bd1410ddd873d8611485bd45d8fae/src/lib.rs#L92-L125)用七袋信息推测，创建一个搜索工作线程。只运行项目已有的 [M2 本地对手](m2.md)，不引入对手源码。两个版本的结果和站点上的 Bot 分开。
- [公开的 1v1 逐局表](https://jstris.jezevec10.com/match/b347f54545dcfc2e)收录一场默认规则对 2.5 PPS ColdClear 的长短局。第 8 局负、424 手、攻 315、送 209、挖 101。第 22 局胜、228 手、攻 168、送 128、挖 52。只用于挑选长短对照问题。公开索引可读，直接读取受限，缺逐手操作。[赛事录像](https://www.youtube.com/watch?v=JzEhxHrKJcY)要求登录，未验画面，[赛制](https://liquipedia.net/tetris/Jstris_Cup/XIV)也有开局连击和 B2B 差异。没有取用私有记录或进入房间。
- [两份公开 Cheese 回放](https://github.com/jush0147/jstris-replay-reconstructor/tree/35eb0f574f327bdd939210157088e146eb7af25b/data)之一的[作者测试](https://github.com/jush0147/jstris-replay-reconstructor/blob/35eb0f574f327bdd939210157088e146eb7af25b/tests/test_replay_tool.py#L136-L191)列出 162 手、71 次单消、40 次双消、1 次三消、100 行挖掘。单人模式的补垃圾规则与双人不同，身份和具体选择未独立复核，仓库未见许可，不引入解码器、原始回放或玩家数据。

## 三行井的单消

[测试](../crates/games/jstris/src/search/spin/tests.rs)使用 FOUR 的 TSS 第一幅盘面和水平镜像。用 [tetris-fumen 1.1.3](https://github.com/knewjade/tetris-fumen/tree/4a77d0dc52216432227a43847012deed1b2f4536) 的 MIT 解码器在临时目录只读占格，核对发布包 SHA-512，不运行网页代码。取图中清除后的每列占格，反查本地逐格裁判。Fumen 数据用 FOUR 文章静态数据，SHA-256 前缀 44b7ced188a2。原图没有给出完整供给，以下采用测试用的 T I L S O J，空 Hold，无挂包或连击，之后补 Z，镜像同时交换 J/L 和 S/Z，不推断余袋。

原盘最底三行都缺第八列，第四行在第七列留空。先让 T 左朝向进入上方，清一行，刚好把原井接到第四行。I 随后竖插。镜像做法相反。两次合计攻击 2 + 5。单独发原盘和继盘给原生 TBP，tactics、spin、spin-180 都找到两幅朝向的目标落点。半转版两面都走了先转、软降、再半转的路径，但仅用左右旋也能拿到相同旋消。本地复查文件在 `target/experiments/sources/parapet`。

## 复查败局和对照窗口

```sh
cargo build --offline --release --locked --example jstris
target/release/examples/jstris pressure target/game.tmr
target/release/examples/jstris pressure-p2 target/game.tmr
```

用待查文件替换示意路径。先逐手验证回放。每个观察席在自己的锁定前，若中间四列最高格数加待收至少 16 且待收非零就开始一个窗口，取当前及随后九次该席锁定。下一个窗口从十次锁定后再找。相位、速度、Hold 和半转权限按实录，另一席的独立事件只影响后续状态。死亡窗口计为事件，活着但没走满十手的窗口截尾。另列每个死亡席最后最多十手，不能再加进窗口总数。

[统计器](../crates/games/jstris/src/arena/review/pressure.rs)用裁判颜色检查最上层垃圾行缺口、覆盖格数、向下连续同洞行数和累计换洞次数。安全落点由当前块及 Hold 的各自合法动作重放后检查下一块出生。最高消行、挖掘、攻击各自取最大值，可能来自不同动作。真实垃圾颜色和未涨洞只在事后裁判使用，未进入实战打分。窗口起点可见，窗口结果不能用于当时的选招。

### 固定工作量的发现集

D 为 `target/experiments/turns`。取 D/transfer、D/gate、D/defense 中的 spin-180，一共 640 场。再用 `target/experiments/hold` 中 128 场 spin 对 tdpc。只统计 P1。原盘配对中只取一侧，跨速的七对复用供给仅作描述。另用 `target/experiments/strength/loss.py` 按每局摘要重新验证 35 个败局，追踪实涨包的原始来源。按时间先抵消、再在未清行时插入到期余量、最后接收本时刻的包。

| 来源 | 败局 | 末手前垃圾至少十行 | 末手前至少两次换洞 | 最后十手多次实涨 | 致命涨包含全消 |
| --- | ---: | ---: | ---: | ---: | ---: |
| transfer 对 tactics | 8 | 7 | 7 | 8 | 3 |
| gate 对 tactics | 4 | 4 | 3 | 4 | 1 |
| defense 对 spin | 14 | 12 | 13 | 12 | 2 |
| hold 对 tdpc | 9 | 9 | 9 | 9 | 0 |
| 合计 | 35 | 32 | 32 | 33 | 6 |

等速 19 场，末手前真实垃圾中位数 14 行，换洞 3 次。异速 16 场，中位数 15 行，换洞 4 次。最后一手都没有上涨的有 2 场。多个到期包可以在同一次非消行上升，故表中“多次”按落块计。这里只发现连续上涨很常见，不足以解释原因。

### I 块什么时候该留

35 局的末手只有 1 局可以马上用 I，没有一局 Hold 里有 I。另有 28 局 I 在预览里。查每场最后一次用 I，有 8 局没清行，9 局仅消一行，其中 7 局没有挖掘。其余 18 局消了至少两行。这些数字受“刚用完一根 I 时容易遇到下一根尚未到达”影响，不能据此推断改为囤 I 就会赢。用以下相反的理由确定需要保留的对照。

| 来自哪里 | 作用条件 | 本地检验 |
|---|---|---|
| [Nana 默认值](https://github.com/nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Config.hpp#L64-L65)和[落点评分](https://github.com/nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Eval.cpp#L469-L479) | Hold 留 I 时提高位置分。[TBP 载入](https://github.com/nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/tbp.cpp#L310-L311)会读程序旁的 [nana.json](https://github.com/nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Config.cpp#L219-L227)，无文件才使用内建值 | 看 I 只平铺或救一行时，改用另一块能否安全消行 |
| KasugAI [计算时机](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/search.rs#L611-L622)、[判定及例外](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/eval.rs#L1000-L1014) | [权重结构默认](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/engine/src/eval.rs#L762-L769)关闭。按[作者说明](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/README.md#L105-L111)加载 [Alice](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/config/weights/alice.toml#L23-L28)后，非开局、含来袭的高度至少 8、可用 I 和至少四行井时惩罚等候，白用 I 扣得更多。全消、四消、完整 T 旋双消或三消豁免。不同配置段的系数不同 | 直接枚举两种 Hold 选择，验证确能四消又推迟的频率、后续实涨和受压存活。单凭井深不能确定 I 可以到达 |
| [玩家的安全堆叠与时机](https://galactoidtetris.wordpress.com/2020/10/04/safe-building-and-timing/)第 4、5 节及 [J、L 逐步挖掘](https://howtotetris.com/advanced-downstacking/)图组 11-21 | 井很干净却缺 I 时，用其他块暂时消行，有时要拆掉原来的旋消结构。另有[日文的分包取舍](https://p8g.hatenablog.com/entry/2018/08/14/070957)讨论等大包与抵消小包 | 分开看无 I 可用、可用而保留、确实花掉 I。即使挖掘了垃圾，也要查下一洞和连续受压。不同作品的换洞概率、等待成本和攻击表不可直接迁移 |

两款引擎分别使用 [MIT](https://github.com/nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/LICENSE) 和 [MIT](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/LICENSE) 许可。仅对照决策条件，不嵌入对手或借用权重。本地[原有评分](../crates/games/jstris/src/search/tactics.rs)已经在估算的单段直井至少三行时考虑了下一根 I 的距离，也会在部分低危局面鼓励保留 I。核对候选应先问现有条件在哪里漏掉了有价值的机会。

`pressure` 和 `pressure-p2` 同时列出当前块、Hold、五个预览、实录用块和换成另一种 Hold 选择后的即时上限。两种选择可能同块。空 Hold 要用下一块，消耗的预览数量也会变化。实录的下一块出生判定只供复核，替代落点能活过一手不等于能活过下一包。

### 高盘的对照窗口

`E` 为 `target/experiments`。用 `E/strength/pressure.py dev 1` 读原种子、动作和摘要，校验每份回放的 SHA-256，再用观战帧另核对 35 个败局的窗口位置、动作、堆高、可见队列、垃圾行、到期量和实际涨行。结果在 `dev1.pressure.jsonl`。`E/strength/control.py dev1` 计算下面的对照。

| 速度 | 局 | 压力窗口 | 十手存活 | 十手内死 | 截尾 |
|---|---:|---:|---:|---:|---:|
| 等速 | 576 | 5029 | 4929 | 19 | 81 |
| 异速 | 192 | 1672 | 1611 | 16 | 45 |
| 合计 | 768 | 6701 | 6540 | 35 | 126 |

35 场的最后一手，穷举当前块与 Hold 后，均没有能安全出生下一块的动作。这一手只能当结果。按预先约定的窗口起点，有两场已经到末手，另八场恰好在窗口第二手死亡。应当更早查能改变局势的走法。

35 个死亡窗口中有 23 个能在其他局中找到相同来源、策略、双方速度、中心高度、待收量与到期量的存活窗口。每例有 1–44 个对照，8 例只有一个。计入 219 个对照匹配，来自 133 场。先在各自对照里取均值，再给每个死亡窗口相同权重。另有 12 个未匹配，不能代表所有压力场景。

| 观察量 | 死亡窗口 | 十手存活对照均值 |
|---|---:|---:|
| 当手可用 I | 3/23 | 56.6% |
| 看得到 I 但当手不能用 | 15/23 | 35.9% |
| 当手有安全挖掘手段 | 3/23 | 49.9% |
| 没有安全消行手段 | 10/23 | 1.3% |
| 可以清行却选择直接涨行 | 1/23 | 13.1% |
| 有挖掘选项而没挖 | 0/23 | 9.9% |
| 此后窗口内实际涨行两次以上 | 17/23 | 42.3% |
| 此后窗口内实涨至少十行 | 16/23 | 10.5% |

去掉当手已无安全落点的窗口后，22 个匹配中能马上用 I 仍只有 3 个，对照均值 54.6%。来块、洞位和之前的压制情况仍有差异。同一局的多个时点也不独立。最后两行受提前死亡截断，都是事后观察，不能据此调分。

### 哪些选择能向前追查

回看死亡之前九手，不含死亡手。35 局中有 16 局 18 次用 I 消零或一行，另一种 Hold 选择可以用非 I 安全落地。其中 12 局 13 次替代块能至少消掉原来相同的行数，但有 10 次原手也只是不消行。真正用 I 单消且其他块也能安全消行的只有 3 次。另有 10 局在可清行时直接接下到期垃圾，9 局有一次或多次可以挖而未挖。三类可能重叠。

同一范围内没有一次能安全四消而主动推迟。6540 个普通十手存活窗口的首手却有 434 次能四消而未四消。由此不优先处罚留四消。压力开始时经常已经没有清行退路，优先核对前一步为何消耗 I、能否给别的块留下入口，以及当时有无代价较低的替代走法。一个当前能安全落地的非 I 落点可能破坏后续连消。只有让双方重算后观察真实结算，才有理由讨论采纳。

## 独立对手与实测时间

### 为什么重做了时钟预检

同一份预览发送完毕后，我方在本线程搜索，对手从本地 TBP 进程搜索。名义窗口 50 ms，双方一个搜索线程。默认双向 90°、当前块、五预览、Hold、公开七袋余量，均不发对方状态或来袭表。局内时钟单独按各自 PPS 模拟。对局规则由本地裁判执行。对手自己的预测和评分规则不保证与裁判相同。请求之后的回包耗时另计，我方可以提前结束。无法据此认为实际 CPU 用时相等。

[原等待所在模块](../crates/games/jstris/src/opponent.rs)在本地搜索返回后，按剩余时长一次休眠到期。[Rust 文档](https://doc.rust-lang.org/std/thread/fn.sleep.html)只保证休眠的下限。实测请求时刻比 50 ms 偏晚。改为每次等待余量约三分之二，按同一截止时刻检查，最后半毫秒以内等待整个余量。没有提前请求、忙等或增加线程。没有显式窗口的 TBP 维持原等待。计入本地返回超时与被调度延迟的所有手，不能从均值消去异常。

| CC2 联通预检 | 种子起点 | 局 | 锁数 | 本地返回均值 ms | 发请求均值 ms | 回包均值 ms | 本地 ≥50 ms | 请求 ≥51 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 一次等待 | 633011 | 2 | 121 | 18.431 | 57.893 | 0.078 | 0 | 118 |
| 分段等待 | 633011 | 2 | 319 | 25.111 | 50.242 | 0.536 | 7 | 11 |
| 分段等待 | 633012 | 4 | 319 | 23.979 | 50.079 | 0.131 | 1 | 2 |

记录见 `E/strength/cc2/{check,recheck,stability}`。首轮二进制 SHA-256 前缀 4ea7634da706，修正后 f0868d0409a7，固定对手 4b4aecbf24e2。单次等待第一对逐局请求 P50 的中位数为 59.193 ms，修正后 50.029 ms。复用同一供给时因限时选招改变，对局长短会不同。两组分段等待均未超过预先约定的 5% 诊断线。只作时钟预检，没有将这八局算进正式成绩。
