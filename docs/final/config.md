# 对战配置与风格复用

[第二十阶段补充](../stage20/README.md)列出驻留搜索、定式资源、连续全消和战术的新开关及实测范围。

最常改的开关在 [config/default.toml](../../config/default.toml) 的 `[tactics]`。例如 `pc = "off"` 关闭全消专项，`opening = "prefer"` 优先尝试开局定式，`four_wide = "auto"` 允许自动考虑四宽。自然消行、抵消和胜负仍由规则结算。只有显式引用此文件的风格才继承修改，已有回放和导出的独立文件不受影响。

## 保存一次对局

在仓库根目录构建 `cargo build --release --locked` 后运行以下命令。输出目录使用新的临时目录，避免覆盖原始配置。

```sh
engine=target/release/aotaka
source_file=config/matches/s2-adaptive.toml
out=$(mktemp -d)
"$engine" config --match-config "$source_file" --set left.search.width=8 > "$out/preview.json"
digest=$(python3 -c 'import json,sys;print(json.load(open(sys.argv[1]))["digest"])' "$out/preview.json")
for name in match left right; do
  "$engine" config --match-config "$source_file" --set left.search.width=8 \
    --expect-config "$digest" --export "$name" > "$out/$name.toml" || break
done
"$engine" config --match-config "$out/match.toml" --expect-config "$digest"
```

- `match.toml` 固化规则、上下文、可见性、整场上限和两席实际值。两席各自的 `style` 内嵌在文件中，可以直接交给 `play --match-config`。种子、速度、帧数、对手程序和输出路径仍由启动命令指定。
- `left.toml` 和 `right.toml` 是两个独立风格。把它们放入 `config/styles/`，在同规则新对局的 `[left]` 和 `[right]` 分别写 `bot = "../styles/left.toml"`、`bot = "../styles/right.toml"`。替换内嵌席位时须删除该席整棵 `style` 子表。风格不会给新环境授予额外的可见信息、离线权限或线程。
- 单独的 Jstris 引擎也可运行 `"$engine" config --bot-config config/default.toml --host tbp --export bot > "$out/bot.toml"`。两季的风格通过对局绑定，不能作为 Jstris 的 TBP 配置直接使用。
- 默认的 `config` 输出是 JSON，包含 `sources`、`layers`、`warnings`、`bindings` 和 `differences`。导出时仅保存消解后的设置，原来的路径和继承记录不随文件传播。摘要覆盖规则、构建、内置资源、席位、权重和上限。引擎或内置资源改变时请重新校验，摘要相同也不能保证墙钟受限或并行的两局每手相同。

## 从研究台复用

在本地研究台新建实验，选择双席模板，修改 P1 或 P2 后点击「校验并预览」。预览区提供完整对局、P1 风格和 P2 风格三个下载链接。再次修改设置会使旧链接失效。将完整对局放进 `config/matches/` 后刷新页面即可选用。文件名用英数字开头，主体限 96 个英数字、连字符或下划线，扩展名为 `.toml`。浏览器不接收任意服务器路径，也不自动写回文件。

CLI 会把 Jstris 的实际评价权重存进 `[evaluation.inline]`。对局含有非默认权重时，研究台仅允许预览和运行，导出请使用本机 CLI。分享前留意 TOML 里的权重。文件上限为 256 KiB，外部引用受配置根目录约束，继承最多 16 层，内嵌风格不接受外部文件引用。

## 生效顺序与规则差异

解析顺序为 `base` → 继承链的父文件与子文件 → 对局中的席位覆盖 → `--set`。对局 `limits.budget_us` 和 `limits.max_expansions` 只收紧对应的非零上限，席位为零时采用对局上限。例如席位预算 800 微秒，对局上限 400，单席导出后该风格会固定为 400。希望继续跟随父文件变更时应保留 `extends` 文件。

| 位置 | 调整内容 | 适用边界 |
| --- | --- | --- |
| `search`、`exploration` | 束宽、深度、起始宽度、每手预算、探索算法与内存 | 后台搜索只允许原生 Jstris TBP。WASM 不支持墙钟预算 |
| `scoring`、`strategy`、`campaign` | 附加评价、全消顺序、定式镜像、连击与多手计划 | `campaign` 在配置中单独成表，进入策略后归入 `strategy.campaign` |
| `decision`、`opponent` | 动态选招、危险阈值、敌情与应手 | 对手信息要求双方可见并开启敌情。偿付、顶出筛选和 timing、cadence 应手仅限 S2 |
| `game.allow_180`、`forecast` | 180° 旋转、洞位投影 | 前者仅限 Jstris 离线双席，后者仅限 S2。S1 使用自身规则 |
| `for_rules` | 声明当前风格适用的规则 | 导出自动写入，跨规则引用时拒绝。旧通用风格可以不写 |

配置层借鉴 [KasugAI 的风格选择入口](https://github.com/fiss-vinbows/Tetris-KasugAI/blob/15b8bae28702a2fa03c381ed3cd3e9f948e5378e/crates/bot/src/main.rs#L112-L127)。在这里，风格绑定到单个席位，比赛规则和权限由宿主保留。实现可查 [文件解析](../../src/config/files.rs)、[席位绑定](../../src/config/mod.rs)、[导出](../../src/config/portable.rs) 和 [配置回归](../../tests/configuration.rs)。
