# G004-r14 复验证据

原始审查意见见 r13/team-results.json，修复差异 fix.diff。只改 examples/delivery.rs。按清理计划复用模拟器已经构造的日程，移除重复构建及两处窗口常量，先匹配完整原日程，再核对凭据对应的额外帧恰好一帧、值为中性、绝对时刻为末锁+1。回归覆盖错排+2、尾帧缺失、多余及脏键。依据本地 lead 合约与 [ARE](https://tetris.wiki/Entry_Delay) 规则背景。首次资料复核无法重新访问该页，沿用 R6 已查资料，不据此证明设备行为。

独立目录 tgm/target/r14，仅 Cargo.*、src、examples、tests、README.md。files.sha256 与集成树 20 项一致。cargo build --offline --locked --release --bins --examples，cargo test --offline --locked --release -- --include-ignored 和 cargo test --offline --locked --release --example delivery，合计 50 通过，见 tests.log。cargo fmt --check、cargo clippy --offline --locked --all-targets -- -D warnings 通过，code-guard --files tgm/examples/delivery.rs 0 红黄。R12 库代码与 R14 相同，保留两处单测 panic 提醒。

使用独立 release/examples/delivery --chain，8/8 回放重新 verify 通过。与 r12/chain.csv 比较前 8 列完全相同。8076 手中 2 手片尾到时，8074 有效日程逐手重算并核对事件与输入。8058 手有预排且一帧预留，16 手无入场只验证本地同帧。p99 按从零排序下标 floor((n-1)*0.99) 取值。低于 20G 的 768 手为 3047 微秒，20G 的 7306 手为 1649 微秒，最大值 4002 微秒。完整原始数据 chain.csv、probe.log、stats.txt。样本不代表硬实时，未校准 Windows 或真实游戏。
