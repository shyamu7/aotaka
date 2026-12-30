# Nana 离线工具摘录

固定版本 [3cb49c6](https://github.com/Nightcrab/nana/tree/3cb49c6cc680f07282382de2862f1aa656d9afa1)，保留 [MIT 许可](LICENSE)。

- [iohmm.py](iohmm.py) 从 [train_markov_opponent.py](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/scripts/opponent/train_markov_opponent.py) 提取常量、Games、分桶、Model、前向后向计算、参数更新和 fit。省略原始日志读取、平台专用垃圾重演、生成 C++ 头文件和命令行。输入由[本地适配器](../../tools/lab/opponent.py)按判定后的对局建立。
- [gate.py](gate.py) 取自 [tuner/gate.py](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/tuner/gate.py) 前 34 行，保留 sprt 和 score_sprt。种子隔离、换席和截止处理见[晋升工具](../../tools/lab/promote.py)。
- 其余四个优化器模块在 [tools/lab/optimizers](../../tools/lab/optimizers/optimizer.py) 内，来源及用法见[调参说明](../../docs/stage12/12.8/optimize.md)。

## 公开敌情权重

[提取脚本](conditioning.py) 从 [Config.hpp](https://github.com/Nightcrab/nana/blob/3cb49c6cc680f07282382de2862f1aa656d9afa1/cpp/Tetris/bot/Config.hpp#L80) 读取两个方向的 166 个权重。[固化参数](../../crates/engine/src/decision/conditioning/weights.rs)与[特征适配](../../crates/engine/src/decision/conditioning.rs)用于引擎候选评分和回传。Copyright (c) 2026 Paul Anderson，适用同目录 [MIT 许可](LICENSE)。复核命令和适配边界见[条件评价](../../docs/stage21/conditioning.md)。
