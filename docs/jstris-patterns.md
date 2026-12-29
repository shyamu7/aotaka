# 旋消、捐赠与连击的实战选择

图鉴从本地裁判逐手重放的结果生成，可比较同一供块下的 Spin 或 Tdpc 与 Power。运行 `python3 -B browser/patterns.py`，打开生成的 `target/watch/patterns.html`。切换镜像会同时镜像初盘、J/L、S/Z 和 Hold，再让两种策略各自决策。页面显示这一次实走的按键、落点、消行和攻击。没有实际来袭，练习局的供块不代表整场成功概率。

下列资料用来设计局面和检验候选。文中“试题”表示在该类局面上实际检查决策，“目标”表示有对应的占位约束，“调研”表示尚未实现专用路线。任何一次模板选择只返回当前这手，后面有新信息仍可换路。常规束搜索也可能自行找到同类走法。

## 看井口，决定要不要捐赠

捐赠会暂时把下一步需要的区域盖住。它的代价是多走几手和暂时封井，收益取决于旋消后能否恢复入口。只在空中做出槽，未必发生捐赠。参照 [FOUR 的对照例子](https://four.lol/mid-game/donation/) 和 [Galactoid 的安全堆叠与时机](https://galactoidtetris.wordpress.com/2020/10/04/safe-building-and-timing/)。

| 观察 | 行动和退出条件 | 本轮覆盖 |
| --- | --- | --- |
| 井的两侧能撑住 T 的横臂，T 的下端下面仍有空间 | [STMB](https://four.lol/methods/stmb/) 可从一侧加顶。要有旋转入口，不能把向下悬空误判成必然掉落 | 地形评分和镜像试题 |
| 同一列连续四行各缺一格，井上堆有短平台 | [Parapet](https://four.lol/methods/parapet/) 先封井做双消再收 I。能让 I 真正竖入的路线优先 | 捐赠求解和试题 |
| 井旁有一级台阶或一高一低的边 | [Kaidan](https://four.lol/methods/kaidan/) 借高差做檐，检查双消后是否还压住入口 | 试题及临时封井评价 |
| 首块是 S 或 L，短平台能跨住缺口 | [SJ、LS](https://eight04.github.io/fancy-t-spin/donation/sl/) 可在相同地形交换盖顶顺序。第二颗 T 晚到时要留补形空间 | 两组试题，TSD、TSD、四消 |
| 井多出一行且横 I 可以伸出 | [IJ](https://eight04.github.io/fancy-t-spin/donation/il/) 利用多出的一行造槽。注意横 I 和收井用的竖 I 要分别有来源 | 试题，TSD 后四消 |
| 双槽共享侧边，或者两颗 T 隔一个补块 | [Cut Copy](https://howtotetris.com/11-cut-copy/) 和[社畜列车](https://four.lol/methods/shachiku-train/) 可在消行后复用屋檐 | 两组试题分别检查立即连打、补形后连打 |
| 上下两层连续凹槽 | [Fractal](https://four.lol/methods/fractal/)、[STSD](https://four.lol/methods/stsd/)、[帝王十字](https://four.lol/methods/imperial-cross/) 都要检查第一颗 T 后的空位与入口 | 连续双消试题。只把可用 T 计入投影 |
| 屋檐高、深槽已成且有下一颗 T | [TST](https://four.lol/methods/tspin-triple/) 后用 [Triple Double](https://four.lol/methods/triple-double/) 收掉悬空结构。入口位于来袭洞位上方时需先确保能解 | 三消接双消试题 |
| 低盘遇到两颗 T，或者局部需要修复奇偶 | 用 [TSS](https://howtotetris.com/vital-t-spin-principles/) 调整高差、续 B2B、解入口。Hold 与当前同为 T 时不能再靠交换拖一手 | 按下一颗 T 的距离和挖掘状况区分 TSS 与无消行放 T |

[捐赠求解器](../crates/games/jstris/src/search/spin.rs)先用按列位运算找到四行同洞，再按实际可见块证明一至两次 TSD 和最后的竖 I。已有第五行、多个连续候选井口及不同洞位要分开处理。预算内未证明、正在高连、堆高超过十行、已有来袭或三手预测非零，都会把决定交给常规策略。这个限制保留了可退路的短程捐赠，长程多层捐赠仍需专门的生存检验。

## 把场地当作下一次攻击的准备

| 地形 | 机会 | 风险与验证 |
| --- | --- | --- |
| 9–0、8–1 | 边井容易观察，I 能直接收四消 | 窄边缺口会和原井竞争 I。调研，尚无强制保持边井策略 |
| 7–2、6–3、5–4 | 中井两边可以互相供屋檐，6–3 窄侧可容纳三格宽的补形 | 7–2、6–3 有试题。5–4 可由通用落点得到，未强制保形。参见[堆叠分区](https://howtotetris.com/12-the-stacking-blueprint-bookd/) |
| [LST](https://four.lol/stacking/lst/) 与 [ST](https://a10.tetris.wiki/ST_Stacking) | J/L、S/Z 交替填台阶和造檐，T 到得晚可先搭上层 | LST 有第二袋目标。长期 ST 循环尚未接入，需比较断供时的换井和顶出 |
| 垃圾两个洞段错开 | 清上段再转下段。区分不可避免的覆盖与额外压在洞上的格子 | [视差](https://howtotetris.com/23-the-law-of-parallax/)和[挖掘](https://howtotetris.com/advanced-downstacking/)提供对照。评价入口、首次挖到的手数、换洞和实际挖出量 |
| [四列连击](https://tetris.wiki/4-Wide) | 高连时一次单消也可能比低连四消有价值。先检查下一手能否接上 | 试题覆盖已有四手连击的中四列残局。额外奖励连击容易空耗消行，暂不强行从平地垒高墙 |

## 开局先看能否赶上第一波

| 方向 | 关键选择 | 实现与边界 |
| --- | --- | --- |
| [TKI](https://four.lol/openers/tki/)、[开幕 TSD](https://shiwehi.com/tetris/template/tsdopener.php) | 对手会早攻时，先识别第六或第七块能完成的双消。第二袋可接 [Mechanical TSD](https://shiwehi.com/tetris/template/mechanicaltsdv3.php)、Castle、LST | Spin 的首袋与第二袋目标。看到确定的收尾后可以跳出模板 |
| [MKO](https://four.lol/openers/mko/)、[SDPC](https://four.lol/openers/sd-pc/) | MKO 留多出口，SDPC 首袋的 TSS 为下次双消保留结构 | Spin 有起手和续接目标。高压时由通用搜索提前消行 |
| [迷走炮](https://shiwehi.com/tetris/template/meisou.php)、[蜂蜜杯](https://shiwehi.com/tetris/template/honeycup.php) | 第 14 块的 TST 可接下一颗 TSD，再尝试第 20 块 PC。蜂蜜杯补充首袋不可达的排列 | Tdpc 的主线和互补线。前十三块没有攻击，遇到对手抢攻会中断 |
| [Stickspin](https://shiwehi.com/tetris/template/stickspin.php)、[Hachispin](https://four.lol/openers/hachispin/)、[Albatross Special](https://shiwehi.com/tetris/template/albatrossspecial.php)、[Mr. T-Spin's STD](https://shiwehi.com/tetris/template/mrtspinsstd.php) | TSS 的价值取决于第二、三袋能否尽快转 TST 或 TD，比较第一次攻击与垃圾到期的先后 | 调研。首袋 TSS 已能转 SDPC，尚无这些专用分支的有来袭对照 |
| [DT](https://four.lol/methods/dt-cannon/)、[新 DT](https://four.lol/openers/new-dt-cannon/)、[BT](https://four.lol/methods/bt-cannon/) | 先确认第二颗 T 的踢入空间，比较高屋檐的剩余出口和首发时机 | 有通用 TST 和双槽搜索。未为这些高位定式锁定第一袋 |
| [山岳积 2 号](https://shiwehi.com/tetris/template/mountainous2.php)、[Gamu](https://shiwehi.com/tetris/template/gamushiro.php)、[其他 TD 候选](https://w.atwiki.jp/sioyakitetrisopener/pages/103.html) | 终形相同也可能需要不同的供块顺序。以第二袋覆盖率和第三袋可用 T 评价 | 调研。当前迷走炮理想形与山岳积 2 号共享第三袋入口 |
| [合掌 SD](https://shiwehi.com/tetris/template/gasshotsd.php)、[其他实用起手](https://four.lol/openers/practical-openers/)、[中四列起手](https://shiwehi.com/tetris/template/center4wideopener.php) | 分别关注早攻、转形与连击蓄力。对手第一包会影响窗口 | 调研。需先在交换种子下比较被中断后的存活与第二次攻击 |

[迷走炮分支资料](https://w.atwiki.jp/tetriskaisetsu/pages/37.html)给理想形的第三袋 PC 率 97.94%，其中要求 TSD 的 PC 率为 70.63%，其他分支明显不同。不能把条件数字乘在所有对局上。[S1 开局盘点](https://www.iverhang.com/articles/top-openers-for-tetr-io-s1)也提到对手接住第一波后反打的风险。对局中应同时比较对手高度、抵消、原始攻击与净送出。

## 全消后还剩哪些块

标准十列空盘每块四格。没有新垃圾时，十、十五、二十、三十五块分别合计四、六、八、十四行。锁块数不等于揭示块数，第一次使用空 Hold 会多揭示一块。阶段按已知的袋余量和 Hold 占用重建。缺少袋信息时，只尝试完全由当前块、预览和 Hold 证明的六块速攻，不猜跨袋路线。

蜂蜜杯优先试插入变体，再试普通形和迷走炮。插入变体的第二袋理想形在空场、无时间限制时可以覆盖 4,704 种排列，普通形为 4,284 种。分母均为 5,040。前者与 [蜂蜜杯图谱](https://w.atwiki.jp/sasasa123/pages/30.html)的 93.33% 变体互为镜像。第二袋覆盖率还要乘上成功启动、未被来袭打断等条件，不能视为对战全消率。

| 路线 | 关键问题 | 本地处理 |
| --- | --- | --- |
| [PCO](https://four.lol/perfect-clears/opener/) 与 [Grace System](https://four.lol/perfect-clears/grace-system/) | 相同目标矩形，保留哪颗块会改变余下成功率 | 有常规和留 I 的 PCO 入口。Grace 仅调研，不能把留 T 的条件成功率当成普遍概率 |
| [二次全消](https://four.lol/perfect-clears/2nd/) | 第十块后接另十块，第二次清空后剩一个第三袋块 | 在可证明的末段求解。尚无完整的第二次 PC 分型表 |
| [DD 六行全消](https://shiwehi.com/tetris/template/aftertsdop6lpc.php) 与 [TPC](https://shiwehi.com/tetris/template/tpc.php) | 六行全消可能带两次、一次或零次 TSD。第十五块后剩六个第三袋块 | 区分 DDPC 与普通 PC15，按余量选择后续双消或三消目标。另见[六行全消后分型](https://note.com/sacred48222323/n/n3d5290d302d1) |
| [DPC](https://four.lol/perfect-clears/dpc/) 与[残块分类](https://shiwehi.com/tetris/template/dpc.php) | 第 20 块 PC 后，以残块加第四袋，在第 28 块做 TSD，再争取第 35 块 PC | 七种残块均有目标，空 Hold 的两个未知尾序必须有相同首手。第四袋完成双消和第五袋能否清空分别验证 |

[精确收尾](../crates/games/jstris/src/search/pc.rs)会尝试保留双消、单消，再放宽旋消要求。只用已经知道的块。奇偶列格子数量之差不会因消行改变，棋盘格双色奇偶会受中途消行翻转，参照[全消规则](https://howtotetris.com/advanced-perfect-clear-rules-of-thumb/)。永久隔断两边的空格各自都要能被四格块填满。通过剪枝只表示可以继续搜索。

## 旋转必须能走

- 首层要能从出生点重放按键，后续层要能枚举相同落点和旋消分类。同一组四格从不同方向进入，最后一转和踢墙序号可能不同，保留分类差异。参照 [Fin、Neo 等踢法](https://four.lol/srs/t-kicks/)及[本地差分用例](../crates/games/jstris/src/moves/tests.rs)。
- J/L/S/Z/I 的横移和翻入可用来补洞。能转入的块不一定有攻击加成，本地只结算 T 旋。网站可配置[旋消选项](https://github.com/jezevec10/jstris-guide/blob/4ff736eb77bd9af8a4bd39c5814f416ac053a087/usermode.md#L1368-L1379)。
- [Jstris 操作指南](https://github.com/jezevec10/jstris-guide/blob/4ff736eb77bd9af8a4bd39c5814f416ac053a087/guide.md#L67-L75)列有 180°。[社区求解器的 Jstris 表](https://github.com/knewjade/solution-finder/blob/0e7c935a5399159a3d9c42fb8721e3c6842ae17d/kicks/jstris180.properties#L13-L91)不足以证明目标房间的实际判定。保留 90° 路径，接入 180° 仍要验证房间、动作重放和 TBP 对手兼容。
