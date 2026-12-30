//! Resolve once, at the host boundary. Old commands never discover a file
//! implicitly. Only the typed, immutable per-seat policies enter a game.
mod files;
mod portable;
mod run;
pub use run::dispatch;

use aotaka::{
    Weights,
    engine::{
        exploration,
        policy::{Mode, Policy, Response, Rules, Tactic, Visibility},
        resources,
    },
    games::{jstris, tetrio},
};
use files::{Chain, Files, Patch, overrides};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Context {
    Standard,
    Offline,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Game {
    rules: Rules,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    allow_180: bool,
    context: Context,
    visibility: Visibility,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Limits {
    workers: usize,
    budget_us: u64,
    #[serde(skip_serializing_if = "zero_limit")]
    max_expansions: u32,
}
fn zero_limit(limit: &u32) -> bool {
    *limit == 0
}

fn exploration_fields(settings: exploration::Settings) -> Value {
    let mut value = json!(settings);
    value["sampling"] = json!(settings.sampling);
    value["memory_kib"] = json!(settings.memory_kib);
    value["persistent"] = json!(settings.persistent);
    value["ponder"] = json!(settings.ponder);
    value["ponder_expansions"] = json!(settings.ponder_expansions);
    value
}

// Optional fields are omitted at their defaults to keep old policy headers
// byte-compatible. Materialize them when applying overrides or comparing seats.
fn strategy_fields(strategy: &aotaka::engine::strategy::Strategy) -> Value {
    let mut fields = json!(strategy);
    fields.as_object_mut().unwrap().remove("campaign");
    fields["pc_overlap"] = json!(strategy.pc_overlap);
    fields["pc_four_line"] = json!(strategy.pc_four_line);
    fields["pc_samples"] = json!(strategy.pc_samples);
    fields["pc_expectimax"] = json!(strategy.pc_expectimax);
    fields["pc_chain"] = json!(strategy.pc_chain);
    fields["book_mirror"] = json!(strategy.book_mirror);
    fields
}

// Keep file/CLI keys two levels deep. The frozen policy owns the options
// inside strategy so existing seat bindings and replay checks include them.
fn decode_fields(mut v: Value) -> Result<Policy, serde_json::Error> {
    let campaign = v.as_object_mut().unwrap().remove("campaign").unwrap();
    v["strategy"]["campaign"] = campaign;
    serde_json::from_value(v)
}

fn editable_group(group: &str) -> bool {
    matches!(
        group,
        "tactics"
            | "pc"
            | "opening"
            | "four_wide"
            | "search"
            | "scoring"
            | "campaign"
            | "strategy"
            | "decision"
            | "exploration"
            | "forecast"
            | "opponent"
    )
}

fn editable(policy: &Policy) -> Value {
    let mut value = json!(policy);
    value["scoring"] = json!(policy.scoring);
    value["strategy"] = strategy_fields(&policy.strategy);
    value["campaign"] = policy.strategy.campaign.expanded();
    value["decision"] = policy.decision.expanded();
    value["exploration"] = exploration_fields(policy.exploration);
    value["search"]["max_expansions"] = json!(policy.search.max_expansions);
    value["search"]["initial_width"] = json!(policy.search.initial_width);
    value
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            workers: 1,
            budget_us: 0,
            max_expansions: 0,
        }
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn openings(rules: Rules) -> Vec<&'static str> {
    let native: &[&str] = match rules {
        Rules::Jstris => jstris::configured::FAMILIES,
        Rules::TetrioS1 | Rules::TetrioS2 => &tetrio::configured::OPENINGS,
    };
    native.iter().chain(resources::FAMILIES).copied().collect()
}

struct Bound {
    policy: Policy,
    weights: Weights,
    asset: Value,
    sources: BTreeMap<String, String>,
    layers: Vec<Value>,
    warnings: Vec<String>,
}

impl Bound {
    fn bind(
        chain: Chain,
        game: Game,
        limits: Limits,
        seat: &Patch,
        cli: &Patch,
    ) -> Result<Self, String> {
        let mut policy = if game.rules == Rules::Jstris {
            if chain.base != "native" {
                return Err("Jstris 配置仅支持 base = native".into());
            }
            Policy::new(game.rules)
        } else {
            tetrio::configured::defaults(&chain.base, game.rules)?
        };
        policy.offline = game.context == Context::Offline;
        policy.visibility = game.visibility;
        let mut bound = Self {
            policy,
            weights: Weights::default(),
            asset: Value::Null,
            sources: BTreeMap::new(),
            layers: Vec::new(),
            warnings: Vec::new(),
        };
        let base = format!("base:{}", chain.base);
        for (group, data) in editable(&bound.policy).as_object().unwrap() {
            if let Some(fields) = data.as_object() {
                for key in fields.keys() {
                    bound.sources.insert(format!("{group}.{key}"), base.clone());
                }
            }
        }
        bound
            .sources
            .insert("base".into(), chain.layers[0].source.clone());
        let mut implicit_response = bound.policy.opponent.response != Response::Off;
        for layer in chain.layers {
            if let Some((name, weights)) = layer.weights {
                if game.rules != Rules::Jstris {
                    return Err(format!("{} evaluation.weights 仅限 Jstris", layer.source));
                }
                bound.weights = weights;
                bound.sources.insert("evaluation.weights".into(), name);
            }
            implicit_response &= !has(&layer.patch, "opponent", "response");
            bound.apply(&layer.source, &layer.patch)?;
        }
        for (source, patch) in [("override", seat), ("--set", cli)] {
            implicit_response &= !has(patch, "opponent", "response");
            bound.apply(source, patch)?;
        }
        if implicit_response && !bound.policy.opponent.enabled {
            bound.policy.opponent.response = Response::Off;
            bound
                .sources
                .insert("opponent.response".into(), "opponent.enabled".into());
            bound
                .warnings
                .push("关闭敌情，同时撤销 base 隐含的应手策略".into());
        }
        bound.apply_limits(limits);
        bound.validate_backend(game)?;
        bound.warn_pc();
        bound.warn_ponder(limits);
        bound.warn_campaign();
        bound.warn_decision();
        bound.warn_observation();
        bound.warn_tactics();
        Ok(bound)
    }

    fn apply_limits(&mut self, limits: Limits) {
        let search = &mut self.policy.search;
        let cap = u64::from(limits.max_expansions);
        if cap != 0 && (search.max_expansions == 0 || cap < search.max_expansions) {
            search.max_expansions = cap;
            self.sources.insert(
                "search.max_expansions".into(),
                "limits.max_expansions".into(),
            );
        }
        if limits.budget_us != 0 && (search.budget_us == 0 || limits.budget_us < search.budget_us) {
            search.budget_us = limits.budget_us;
            self.sources
                .insert("search.budget_us".into(), "limits.budget_us".into());
        }
    }

    fn validate_backend(&mut self, game: Game) -> Result<(), String> {
        if game.rules == Rules::Jstris {
            jstris::configured::validate(&self.policy)?;
            let data = self.weights.json();
            self.asset = json!({"weights":data,"sha256":digest(data.to_string().as_bytes())});
        } else {
            tetrio::configured::validate(&self.policy)?
        }
        Ok(())
    }

    fn warn_pc(&mut self) {
        let strategy = &self.policy.strategy;
        let continuation = self.policy.tactics.pc.enabled() && self.policy.pc.allow_continuation;
        if strategy.pc_chain && !continuation {
            self.warnings
                .push("连续全消比较需要开启 PC 和 pc.allow_continuation".into());
        }
        if (strategy.pc_expectimax || strategy.pc_overlap) && !strategy.pc_chain {
            self.warnings
                .push("全消预求与后续期望需要 strategy.pc_chain".into());
        }
        if strategy.pc_overlap && !self.policy.tactics.pc.enabled() {
            self.warnings.push("全消已关闭，不能提前求解".into());
        }
        if strategy.pc_four_line && (!strategy.pc_chain || !continuation) {
            self.warnings
                .push("四行全消需要开启 PC、strategy.pc_chain 和 pc.allow_continuation".into());
        }
        if strategy.pc_four_line
            && (self.policy.search.budget_us != 0 || self.policy.search.max_expansions != 0)
        {
            self.warnings
                .push("每手硬预算下不启动额外四行全消规划".into());
        }
    }

    fn warn_ponder(&mut self, limits: Limits) {
        if self.policy.exploration.ponder {
            if self.policy.search.budget_us != 0 || self.policy.search.max_expansions != 0 {
                self.warnings.push("每手硬预算下不追加跨手探索工作".into());
            } else if self.policy.offline && limits.workers < 2 {
                self.warnings
                    .push("离线持续搜索需要至少两个线程，本席保留同步搜索".into());
            } else if !self.policy.offline && !self.policy.exploration.background {
                self.warnings
                    .push("原生 TBP 持续搜索需要同时开启 exploration.background".into());
            }
        }
    }

    fn warn_campaign(&mut self) {
        let strategy = &self.policy.strategy;
        let campaign = &strategy.campaign;
        if !campaign.enabled && (campaign.donation > 0 || campaign.finisher > 0) {
            self.warnings
                .push("捐献与收尾评价需要 campaign.enabled".into());
        }
        if strategy.book_mirror && !self.policy.tactics.opening.enabled() {
            self.warnings
                .push("定式专项已关闭，镜像图谱不会生效".into());
        }
        if strategy.campaign.enabled && strategy.campaign.reserve >= self.policy.search.width {
            self.warnings
                .push("战术预留数量受束宽约束，保留原首选和必需项后才分配其余位置".into());
        }
    }

    fn warn_decision(&mut self) {
        let d = self.policy.decision;
        use aotaka::engine::decision::Safety;
        let no_opponent = !self.policy.binding().opponent;
        if d.last_stand && (!d.adaptive || d.safety == Safety::Off) {
            self.warnings
                .push("极限反击需要动态决策和中央安全筛选".into());
        }
        if d.conditioning > 0 && no_opponent {
            self.warnings
                .push("敌情条件权重需要双方公开信息和对手观测，本席使用基础评价".into());
        }
        if d.prediction > 0 && (!d.adaptive || no_opponent) {
            self.warnings
                .push("预测需要动态决策、双方公开信息和对手观测".into());
        }
        if no_opponent && self.needs_rival() {
            self.warnings
                .push("对手决策需要双方可见并开启对手信息，缺少观测时不使用敌情改选".into());
        }
    }

    fn needs_rival(&self) -> bool {
        use aotaka::engine::decision::AfterPc;
        let d = self.policy.decision;
        let needs_response = d.gate != 0 || d.belief != 0 || (d.adaptive && d.scouting > 0);
        let needs_rival =
            d.wide_response || matches!(d.after_pc, AfterPc::Plain | AfterPc::NoRival);
        needs_response || needs_rival
    }

    fn warn_observation(&mut self) {
        use aotaka::engine::decision::{AfterPc, Safety};
        let d = self.policy.decision;
        if !self.policy.binding().meter
            && (d.adaptive || d.safety != Safety::Off || d.solvency || d.topout)
        {
            self.warnings
                .push("本席来袭不可见，安全筛选只能使用可观察的棋盘和搜索结果".into());
        }
        if d.after_pc == AfterPc::Seed
            && (!self.policy.tactics.four_wide.enabled() || d.intent == 0)
        {
            self.warnings
                .push("全消后种子井需要允许四宽并设置非零 decision.intent".into());
        }
        if d.book_first && !self.policy.tactics.opening.enabled() {
            self.warnings
                .push("定式专项已关闭，定式优先不会开启该专项".into());
        }
        if self.policy.scoring.rush_sent != 0 && !self.policy.binding().opponent {
            self.warnings
                .push("scoring.rush_sent 需要双方可见且开启对手信息，本席该项不计分".into());
        }
        if self.policy.scoring.counter_cancel != 0 && !self.policy.binding().meter {
            self.warnings
                .push("scoring.counter_cancel 需要来袭可见，本席该项不计分".into());
        }
    }

    fn warn_tactics(&mut self) {
        for tag in Tactic::ALL {
            match self.policy.tactics.get(tag) {
                Mode::Off if tag == Tactic::Pc && self.policy.tactics.opening.enabled() => self
                    .warnings
                    .push("PC 专项关闭，依赖 PC 的定式会被过滤，自然清空照常结算".into()),
                Mode::Force => self.warnings.push(format!(
                    "{} 使用离线强制偏好，仍须通过合法性与生存检查",
                    tag.as_str()
                )),
                _ => {}
            }
        }
    }

    fn require_synchronous(&self) -> Result<(), String> {
        if self.policy.exploration.background {
            return Err("exploration.background 仅支持原生 Jstris TBP".into());
        }
        Ok(())
    }

    /// Fields are typed by Policy itself. Check every layer, including values
    /// overwritten later, and check combinations only after all overrides.
    fn apply(&mut self, source: &str, patch: &Patch) -> Result<(), String> {
        let mut value = editable(&self.policy);
        for (group, fields) in patch {
            if !editable_group(group) {
                return Err(format!("{source} 未知或禁止覆盖的字段 {group}"));
            }
            if group == "forecast" && self.policy.rules != Rules::TetrioS2 {
                return Err(format!("{source} forecast 仅适用于 tetrio-s2"));
            }
            for (name, data) in fields {
                let key = format!("{group}.{name}");
                if value[group].get(name).is_none() || data.is_null() {
                    return Err(format!("{source} 未知或无效字段 {key}"));
                }
                value[group][name] = data.clone();
                self.policy =
                    decode_fields(value.clone()).map_err(|e| format!("{source} {key} {e}"))?;
                if group == "exploration" {
                    // A later layer may still supply the algorithm for background mode.
                    self.policy
                        .exploration
                        .validate_ranges()
                        .map_err(|e| format!("{source} {key} {e}"))?;
                }
                if group == "decision" {
                    self.policy
                        .decision
                        .validate(self.policy.rules)
                        .map_err(|e| format!("{source} {key} {e}"))?;
                }
                if matches!(group.as_str(), "strategy" | "campaign") {
                    self.policy
                        .strategy
                        .validate()
                        .map_err(|e| format!("{source} {key} {e}"))?;
                }
                if group == "scoring" {
                    self.policy
                        .scoring
                        .validate()
                        .map_err(|e| format!("{source} {key} {e}"))?;
                }
                if key == "opening.allowed" {
                    let family = openings(self.policy.rules);
                    let names = self.policy.opening.allowed.as_ref().unwrap();
                    if names.len() > family.len() {
                        return Err(format!("{source} {key} 定式数量超出范围"));
                    }
                    for (i, name) in names.iter().enumerate() {
                        if !family.contains(&name.as_str()) || names[..i].contains(name) {
                            return Err(format!("{source} {key} 未知或重复定式 {name}"));
                        }
                    }
                }
                let search = self.policy.search;
                if !(1..=256).contains(&search.width)
                    || !(1..=6).contains(&search.depth)
                    || search.initial_width > 256
                    || search.max_expansions > u64::from(u32::MAX)
                    || search.budget_us > 60_000_000
                {
                    return Err(format!(
                        "{source} {key} 超出范围，width 1..256、depth 1..6、initial_width 0..256、max_expansions 0..4294967295、budget_us 0..60000000"
                    ));
                }
                self.sources.insert(key, source.to_owned());
            }
        }
        if !patch.is_empty() {
            self.layers.push(json!({"source":source,"values":patch}))
        }
        Ok(())
    }
}

fn has(patch: &Patch, group: &str, name: &str) -> bool {
    patch.get(group).is_some_and(|f| f.contains_key(name))
}

struct Resolved<const N: usize> {
    snapshot: Value,
    seats: [Bound; N],
    limits: Limits,
    allow_180: bool,
}

fn freeze<const N: usize>(
    seats: [Bound; N],
    game: Game,
    limits: Limits,
    names: [&str; N],
    entry: String,
) -> Resolved<N> {
    // Rule semantics are fixed by the judge. Include them in the preview
    // digest without turning them into seat-level overrides.
    let mut ruleset = match game.rules {
        Rules::Jstris => jstris::configured::ruleset(),
        Rules::TetrioS1 => tetrio::configured::ruleset(tetrio::Season::S1),
        Rules::TetrioS2 => tetrio::configured::ruleset(tetrio::Season::S2),
    };
    if game.allow_180 {
        ruleset["motion"]["allow_180"] = json!(true);
    }
    let mut cfg = json!({
        "schema_version":1,"game":game,"limits":limits,"ruleset":ruleset,
        "build":{"version":env!("CARGO_PKG_VERSION"),"attack":cfg!(feature="attack")},
        "resources":{
            "book_sha256":resources::BOOK_SHA256,
            "book_records":resources::BOOK_RECORDS,
            "cold_clear_records":resources::COLD_CLEAR_RECORDS,
            "kasugai_templates_sha256":resources::KASUGAI_SHA256,
            "pcf":"64cd95557f3cf56e11e4c91a963fce9700d85325",
            "cold_clear":"279edd7c3177ff8077f6a930193397814b281f27"
        }
    });
    let mut warnings = vec![];
    let mut sources = json!({});
    let mut layers = json!({});
    let mut assets = json!({});
    for (name, seat) in names.iter().copied().zip(&seats) {
        cfg[name] = json!(seat.policy);
        assets[name] = seat.asset.clone();
        sources[name] = json!(seat.sources);
        layers[name] = json!(seat.layers);
        let label = match name {
            "left" => "P1",
            "right" => "P2",
            _ => "本席",
        };
        warnings.extend(seat.warnings.iter().map(|w| format!("{label} {w}")));
    }
    if game.allow_180
        && let Some(hash) = resources::ZXCL_SHA256
    {
        cfg["resources"]["zxcl_sha256"] = json!(hash);
    }
    cfg["assets"] = assets;
    // Paths and attribution must not change a behavior digest.
    cfg["digest"] = json!(digest(cfg.to_string().as_bytes()));
    // Derived from the already hashed policies, like capabilities.
    let mut bindings = json!({});
    for (name, seat) in names.iter().zip(&seats) {
        bindings[*name] = json!(seat.policy.binding());
    }
    cfg["bindings"] = bindings;
    cfg["entry"] = json!(entry);
    cfg["sources"] = sources;
    cfg["layers"] = layers;
    cfg["warnings"] = json!(warnings);
    cfg["capabilities"] = json!({
        "openings":openings(game.rules),"tactics":Tactic::ALL,"force":game.context==Context::Offline,
        "opponent":game.visibility==Visibility::Both,"forecast":game.rules==Rules::TetrioS2,
        "portable":true,"weights":game.rules==Rules::Jstris,"max_workers":worker_cap(game),
        "scoring_defaults":aotaka::engine::scoring::Scoring::default(),
        "strategy_defaults":strategy_fields(&Default::default()),
        "campaign_defaults":aotaka::engine::campaign::Options::default().expanded(),
        "decision_defaults":aotaka::engine::decision::Settings::default().expanded(),
        "exploration_defaults":exploration_fields(exploration::Settings::default()),
        "max_depth":6,"max_width":256
    });
    if N == 2 {
        let mut differences = vec![];
        let left = editable(&seats[0].policy);
        let right_seat = editable(&seats[1].policy);
        for (group, data) in left.as_object().unwrap() {
            if let Some(fields) = data.as_object() {
                for (key, left) in fields {
                    let right = &right_seat[group][key];
                    if left != right {
                        differences.push(
                            json!({"field":format!("{group}.{key}"),"left":left,"right":right}),
                        )
                    }
                }
            } else if *data != cfg["right"][group] {
                differences.push(json!({"field":group,"left":data,"right":cfg["right"][group]}));
            }
        }
        if cfg["assets"]["left"] != cfg["assets"]["right"] {
            differences.push(json!({"field":"evaluation.weights","left":cfg["assets"]["left"]["sha256"],"right":cfg["assets"]["right"]["sha256"]}));
        }
        cfg["differences"] = json!(differences);
    }
    Resolved {
        snapshot: cfg,
        allow_180: game.allow_180,
        seats,
        limits,
    }
}

fn worker_cap(game: Game) -> usize {
    match (game.rules, game.context) {
        (Rules::Jstris, Context::Offline) => 2,
        (Rules::Jstris, _) => 1,
        _ => 8,
    }
}

fn resolve_match(path: &str, options: &[String]) -> Result<Resolved<2>, String> {
    let mut files = Files::new(path)?;
    let spec = files.game()?;
    let limits = spec.limits;
    if spec.game.allow_180
        && (spec.game.rules != Rules::Jstris || spec.game.context != Context::Offline)
    {
        return Err("game.allow_180 仅限 Jstris 离线双席".into());
    }
    let cap = worker_cap(spec.game);
    if !(1..=cap).contains(&limits.workers) || limits.budget_us > 60_000_000 {
        return Err(format!(
            "limits.workers 需为 1..{cap}，limits.budget_us 需为 0..60000000"
        ));
    }
    let cli = overrides(options, true)?;
    let mut bind = |seat: files::Seat, index| {
        let bound = Bound::bind(
            files.seat(seat.bot, seat.style, spec.game.rules)?,
            spec.game,
            limits,
            &seat.patch,
            &cli[index],
        )?;
        if bound.policy.exploration.background && spec.game.rules != Rules::Jstris {
            if !bound.policy.exploration.persistent || limits.workers < 2 {
                return Err("两季 exploration.background 要求驻留 DAG 和至少两个线程".to_owned());
            }
        } else {
            bound.require_synchronous()?;
        }
        Ok::<_, String>(bound)
    };
    let left = bind(spec.left, 0).map_err(|e| format!("left {e}"))?;
    let right = bind(spec.right, 1).map_err(|e| format!("right {e}"))?;
    Ok(freeze(
        [left, right],
        spec.game,
        limits,
        ["left", "right"],
        files.label(&files.entry),
    ))
}

fn resolve_bot(path: &str, options: &[String], duel: bool) -> Result<Resolved<1>, String> {
    let mut files = Files::new(path)?;
    let game = Game {
        rules: Rules::Jstris,
        context: Context::Standard,
        allow_180: false,
        visibility: if duel {
            Visibility::Own
        } else {
            Visibility::Meter
        },
    };
    let cli = overrides(options, false)?;
    let limits = Limits::default();
    let seat = Bound::bind(
        files.chain(files.entry.clone(), game.rules)?,
        game,
        limits,
        &Patch::new(),
        &cli[0],
    )?;
    Ok(freeze(
        [seat],
        game,
        limits,
        ["policy"],
        files.label(&files.entry),
    ))
}
