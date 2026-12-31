# R4 测量说明

以 sources.sha256 固定的 R3 release 程序串行运行。命令为 tgm run <mode> <style> <seed> 3000 [--gm-exam] > traces/<variant>-<style>-<seed>.json，顺序为 seed 101..108、ars/srs、exam/normal/shirase。每局 tgm verify 读取独立 JSON。首次汇总 results.jsonl 的 jq 没有引用三个外部变量，variant、sec、verify 为空，仅保留诊断。正式记录 metrics.jsonl 由文件名、回放及重新执行 verify 取得，summary.json 为分组均值。elapsed_est_s 采用同一新文件的末次写入减创建时间，含启动和序列化，不含复验。并行有 Team 负载，不能作为算法基准。first-input.txt 按首手的 first_change 计数。

[TGM3 评级资料](https://news.tetris.wiki/Tetris_The_Grand_Master_3_Terror-Instinct) 与 [HBM](https://gist.github.com/hebo-MAI/04cef2784552fb7ce084afcc58370def) 提示将 COOL、片尾生存、主计时分开。规则以本地 ti.rs 和 position.rs 为准，保留现有逐帧裁判，外部通用落点工具不能复核 Ti 的判级和按键。
