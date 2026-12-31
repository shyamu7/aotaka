# 02 deadline
假设搜索尾部挤占校验时间。先核对计时范围并重复测两处，再对照 R17 原版与可选预留方案。开发样本用 731058 双规则 MASTER/SHIRASE 及原考试、竞速，固定 16667µs，报告失败、分位、原动作差异与确定性时钟测试。任何越时交付或非法动作立即弃用，连续两轮无明确收益换方向。01 改道须沿用同一起点和剩余窗口。

接口协调（供 01/00）：DeliverySession::new(id).with_search_reserve_us(2000)，默认 0。session.rs 的 prepare 调用替换为 prepare_with_reserve(obs,cfg,deadline,self.search_reserve_us)，保留原硬截止。01 若需第二次搜索须传原 deadline，重读剩余时间，不能重开窗口。2000 为开发探针，非默认建议。
