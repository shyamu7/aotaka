//! Native-only TOML input. No files are opened by a decision or by a replay.
use super::*;
use serde::de::DeserializeOwned;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub(super) const MAX_FILE: u64 = 256 * 1024;
const MAX_DEPTH: usize = 16;
pub(super) type Patch = BTreeMap<String, BTreeMap<String, Value>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MatchFile {
    schema_version: u32,
    kind: String,
    pub game: Game,
    #[serde(default)]
    pub limits: Limits,
    pub left: Seat,
    pub right: Seat,
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Seat {
    pub bot: Option<String>,
    pub style: Option<BotFile>,
    #[serde(default, rename = "override")]
    pub patch: Patch,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evaluation {
    weights: Option<String>,
    inline: Option<BTreeMap<String, i32>>,
}

#[derive(Deserialize)]
pub(super) struct BotFile {
    for_rules: Option<Rules>,
    schema_version: u32,
    kind: String,
    extends: Option<String>,
    base: Option<String>,
    evaluation: Option<Evaluation>,
    #[serde(flatten)]
    patch: Patch,
}

pub(super) struct Layer {
    pub source: String,
    pub patch: Patch,
    pub weights: Option<(String, Weights)>,
}
pub(super) struct Chain {
    pub base: String,
    pub layers: Vec<Layer>,
}

pub(super) struct Files {
    root: PathBuf,
    pub entry: PathBuf,
    // A shared parent or weight file is read only once for both seats.
    contents: BTreeMap<PathBuf, String>,
}

impl Files {
    pub fn new(file: &str) -> Result<Self, String> {
        let file = Path::new(file);
        let direct = std::path::absolute(file).map_err(|e| e.to_string())?;
        let parent = direct.parent().ok_or("配置文件路径无效")?;
        let root = if matches!(
            parent.file_name().and_then(|s| s.to_str()),
            Some("matches" | "styles")
        ) {
            parent.parent().ok_or("配置根目录无效")?
        } else {
            parent
        };
        let root = root
            .canonicalize()
            .map_err(|e| format!("配置目录不可用 {e}"))?;
        let entry = direct
            .canonicalize()
            .map_err(|e| format!("配置文件不可用 {e}"))?;
        if !entry.starts_with(&root) {
            return Err("入口超出配置根目录".into());
        }
        Ok(Self {
            root,
            entry,
            contents: BTreeMap::new(),
        })
    }
    pub fn label(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .expect("checked path")
            .to_string_lossy()
            .replace('\\', "/")
    }
    pub fn resolve(&self, from: &Path, reference: &str) -> Result<PathBuf, String> {
        let p = Path::new(reference);
        if p.is_absolute() || reference.is_empty() {
            return Err(format!("{} 中引用必须是非空相对路径", self.label(from)));
        }
        let target = from
            .parent()
            .ok_or("配置引用没有父目录")?
            .join(p)
            .canonicalize()
            .map_err(|e| format!("{} 引用 {reference} 无效 {e}", self.label(from)))?;
        if !target.starts_with(&self.root) {
            return Err(format!(
                "{} 引用 {reference} 超出配置根目录",
                self.label(from)
            ));
        }
        Ok(target)
    }
    fn read(&mut self, path: &Path) -> Result<&str, String> {
        if !self.contents.contains_key(path) {
            let load = || -> Result<String, String> {
                let meta = fs::metadata(path).map_err(|e| e.to_string())?;
                if !meta.is_file() || meta.len() > MAX_FILE {
                    return Err("需要不超过 256 KiB 的常规文件".into());
                }
                let mut text = String::new();
                fs::File::open(path)
                    .and_then(|f| f.take(MAX_FILE + 1).read_to_string(&mut text))
                    .map_err(|e| e.to_string())?;
                if text.len() as u64 > MAX_FILE {
                    return Err("文件超过 256 KiB".into());
                }
                Ok(text)
            };
            let text = load().map_err(|e| format!("{} {e}", self.label(path)))?;
            self.contents.insert(path.to_owned(), text);
        }
        Ok(&self.contents[path])
    }
    fn parse<T: DeserializeOwned>(&mut self, path: &Path) -> Result<T, String> {
        let name = self.label(path);
        toml::from_str(self.read(path)?).map_err(|e| format!("{name} TOML {e}"))
    }
    pub fn game(&mut self) -> Result<MatchFile, String> {
        let path = self.entry.clone();
        let cfg: MatchFile = self.parse(&path)?;
        if cfg.schema_version != 1 || cfg.kind != "match" {
            return Err(format!(
                "{} 需要 schema_version = 1、kind = match",
                self.label(&path)
            ));
        }
        Ok(cfg)
    }
    pub fn seat(
        &mut self,
        bot: Option<String>,
        style: Option<BotFile>,
        rules: Rules,
    ) -> Result<Chain, String> {
        match (bot, style) {
            (Some(reference), None) => self.chain(self.resolve(&self.entry, &reference)?, rules),
            (None, Some(style)) => {
                if style.extends.is_some() {
                    return Err("内嵌 style 不接受 extends".into());
                }
                let (base, layer) = self.layer(style, "style".into(), None, rules)?;
                Ok(Chain {
                    base,
                    layers: vec![layer],
                })
            }
            _ => Err("每席需要且只能选择 bot 文件或内嵌 style".into()),
        }
    }

    fn layer(
        &mut self,
        bot: BotFile,
        source: String,
        path: Option<&Path>,
        rules: Rules,
    ) -> Result<(String, Layer), String> {
        if bot.schema_version != 1 || bot.kind != "bot" {
            return Err(format!("{source} 需要 schema_version = 1、kind = bot"));
        }
        if bot.for_rules.is_some_and(|target| target != rules) {
            return Err(format!("{source} for_rules 与当前规则不符"));
        }
        let weights = match bot.evaluation {
            None => None,
            Some(Evaluation {
                weights: Some(file),
                inline: None,
            }) => {
                let path = path.ok_or("内嵌 style 不接受 evaluation.weights 文件")?;
                let asset = self.resolve(path, &file)?;
                let weights = Weights::parse(self.read(&asset)?)
                    .map_err(|e| format!("{source} evaluation.weights {e}"))?;
                Some((self.label(&asset), weights))
            }
            Some(Evaluation {
                weights: None,
                inline: Some(values),
            }) => {
                let weights = Weights::parse(&json!(values).to_string())
                    .map_err(|e| format!("{source} evaluation.inline {e}"))?;
                Some((format!("{source}#inline"), weights))
            }
            _ => return Err(format!("{source} evaluation.weights 和 inline 必须二选一")),
        };
        let base = bot.base.unwrap_or_else(|| "native".into());
        Ok((
            base,
            Layer {
                source,
                patch: bot.patch,
                weights,
            },
        ))
    }

    pub fn chain(&mut self, mut path: PathBuf, rules: Rules) -> Result<Chain, String> {
        let mut paths = std::collections::BTreeSet::new();
        let mut layers = vec![];
        loop {
            let source = self.label(&path);
            if !paths.insert(path.clone()) {
                return Err(format!("{source} extends 循环继承"));
            }
            if paths.len() > MAX_DEPTH {
                return Err("extends 继承超过 16 层".into());
            }
            let mut bot: BotFile = self.parse(&path)?;
            if bot.base.is_some() && bot.extends.is_some() {
                return Err(format!("{source} 仅根选手可声明 base"));
            }
            let parent = bot.extends.take();
            let (base, layer) = self.layer(bot, source, Some(&path), rules)?;
            layers.push(layer);
            if let Some(parent) = parent {
                path = self.resolve(&path, &parent)?;
            } else {
                layers.reverse();
                return Ok(Chain { base, layers });
            }
        }
    }
}

pub(super) fn overrides(values: &[String], paired: bool) -> Result<[Patch; 2], String> {
    let mut result: [Patch; 2] = Default::default();
    for item in values {
        let (path, raw) = item.split_once('=').ok_or("--set 需要 字段=值")?;
        let (seat, key) = if paired {
            if let Some(rest) = path.strip_prefix("left.") {
                (0, rest)
            } else if let Some(rest) = path.strip_prefix("right.") {
                (1, rest)
            } else {
                return Err(format!("--set {path} 需要 left. 或 right. 前缀"));
            }
        } else {
            (0, path)
        };
        let (group, leaf) = key
            .split_once('.')
            .ok_or_else(|| format!("--set {path} 需要完整字段路径"))?;
        let raw = raw.trim();
        let value = if !raw.is_empty()
            && raw.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
            && !matches!(raw, "true" | "false")
        {
            Value::String(raw.to_owned())
        } else {
            let mut doc: BTreeMap<String, Value> = toml::from_str(&format!("value = {raw}"))
                .map_err(|e| format!("--set {path} {e}"))?;
            if doc.len() != 1 {
                return Err(format!("--set {path} 只允许一个值"));
            }
            doc.remove("value").ok_or("缺少覆盖值")?
        };
        if result[seat]
            .entry(group.to_owned())
            .or_default()
            .insert(leaf.to_owned(), value)
            .is_some()
        {
            return Err(format!("--set 重复字段 {path}"));
        }
    }
    Ok(result)
}
