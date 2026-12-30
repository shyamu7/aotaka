# 21.3 离线标注拟合

[拟合器](../../tools/lab/condition.py)读取已经公开且授权的条件评分行，比较同一决策中两条不同首手。固定 `decision.conditioning` 总强度和 Nana 的输入矩阵，只拟合 `condition_term1`、`condition_term2`、`condition_attack`、`condition_terrain` 四个整数。无需对局、网络或神经网络。总强度必须大于零，左席须开启对手观测，模板须允许双方可见。

## 输入

JSONL 文件每行对应一次偏好标注。Jstris 从 `diagnostics.left[i].decision.conditioning` 取得完整对象。两季使用相应左席决策的 `decision.conditioning`。研究台在条件评分明细里显示从 0 开始的行号。只用当时真实保留的候选行，不能将未来供给回填到特征。

| 字段 | 约束 |
| --- | --- |
| digest | 原始对局配置的完整摘要，必须与待拟合模板一致 |
| seat | `"left"` |
| group | 同源观测使用同一非空字符串，相关的连续局面放在同一组 |
| split | `"train"` 或 `"holdout"`，两边均要有样本 |
| preferred、alternative | `conditioning.rows` 的两个不同下标。优先推荐的走法在前，两行的 input 必须不同 |
| conditioning | 保留原始 active、strength、weights 和 rows。每条入选行需能由 base、basis 和模板权重复算 delta、score |

程序拒绝配置不符、未激活观测、原始分数不一致和相同分组或相同候选对跨集合的输入。数据分组仍由标注者负责，不能仅靠换一个编号保证独立。

## 操作

```sh
./dev condition --match-config config/matches/jstris-continuous.toml \
  --labels "$LABELS" --out "$NEW_DIRECTORY"
```

`LABELS` 指向标注文件，`NEW_DIRECTORY` 必须尚不存在。可用 [联合验证程序](verify.py)输出目录下的 `jstris.jsonl`、`s1.jsonl` 或 `s2.jsonl` 查看格式。它们使用人为指定的偏好测试接线，不能用来推荐参数。若运行时用了 `--all-draws`，使用同目录下对应的 `jstris.toml`、`s1.toml` 或 `s2.toml` 作为输入，保证摘要一致。

每轮固定其余三项，对一个权重逐个比较 0 到 100。目标为训练集上 `max(0, 1 - (优先分 - 备选分))` 的总和，同损失时优先保留接近输入模板的值。整轮不变或完成八轮即停。留出集仅在拟合后独立报告。输出 `fit.json` 含两个集合的拟合前后正确数、同分数、损失和文件摘要。`candidate.toml` 经过原生引擎重新解析和摘要检查，保留另一席、规则、预算及其他配置，原始文件不变。

此方法只复算固定候选集。重新搜索可能改变剪枝、候选和最终取舍。原有 `./dev optimize` 也已识别这五项字段，使用该入口需要单独安排对局评估，本阶段没有启动。
