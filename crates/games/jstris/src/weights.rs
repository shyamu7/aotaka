//! Search preferences only. These numbers never enter the arena's scoring rules.
use serde_json::{Value, json};

macro_rules! weights {
    ($($name:ident = $base:expr),+ ; $($extra:ident = $initial:literal in $lo:literal..=$hi:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct Weights { $(pub(crate) $name: i32),+, $(pub(crate) $extra: i32),+ }

        impl Default for Weights {
            fn default() -> Self { Self { $($name: $base),+, $($extra: $initial),+ } }
        }

        impl Weights {
            pub(crate) fn exploration_key(&self) -> Vec<u8> {
                [$(self.$name),+, $(self.$extra),+].into_iter().flat_map(i32::to_le_bytes).collect()
            }

            pub fn json(&self) -> Value {
                let mut v=json!({$(stringify!($name): self.$name),+});
                // Keep legacy weight files and the original tuning space unchanged.
                $(if self.$extra!=$initial {v[stringify!($extra)]=json!(self.$extra);})+
                v
            }

            pub fn tactics_space() -> Value {
                json!({$(stringify!($extra): [$initial,$lo,$hi]),+})
            }

            pub fn parse(input: &str) -> Result<Self, String> {
                let Value::Object(mut fields) = serde_json::from_str(input).map_err(|e| format!("权重 JSON 无效 {e}"))? else {
                    return Err("权重必须为对象".into());
                };
                let mut result=Self::default();
                $(
                    let key=stringify!($name);
                    let number=fields.remove(key).and_then(|v|v.as_i64())
                        .ok_or_else(||format!("缺少整数权重 {key}"))?;
                    let base=i64::from(result.$name);
                    if !(base/2..=base*2).contains(&number) {
                        return Err(format!("权重 {key} 超出范围"));
                    }
                    result.$name=number as i32;
                )+
                $(
                    let key=stringify!($extra);
                    if let Some(value)=fields.remove(key) {
                        result.$extra=value.as_i64().filter(|x|($lo..=$hi).contains(x))
                            .ok_or_else(||format!("战术参数 {key} 超出范围或不是整数"))? as i32;
                    }
                )+
                if let Some(key)=fields.keys().next(){return Err(format!("未知权重 {key}"));}
                Ok(result)
            }
        }
    };
}

// Keep the optional attack build on its original M4 settings.
const fn strategy(tuned: i32, attack: i32) -> i32 {
    if cfg!(feature = "attack") {
        attack
    } else {
        tuned
    }
}

weights! {
    holes = strategy(101, 172),
    cover = strategy(33, 22),
    rough = strategy(25, 22),
    well = strategy(36, 53),
    height = strategy(55, 36),
    danger = strategy(198, 135),
    quad = strategy(642, 390),
    double_spin = strategy(416, 500),
    b2b = strategy(79, 130),
    combo = strategy(134, 155),
    wasted_t = strategy(91, 200),
    discount = 4;
    stress_start = 8 in 6..=11,
    attack_room = 11 in 8..=14,
    dig_credit = 6 in 0..=40,
    ren_start = 3 in 1..=7,
    burst_credit = 5 in 0..=28,
    pc_timing = 32 in 0..=70,
    ren_priority = 280 in 80..=640,
    dig_priority = 600 in 150..=1200,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(feature = "attack"))]
    #[test]
    fn shipped_profile_matches_validated_candidate() {
        let tested =
            Weights::parse(include_str!("../../../../profiles/selfplay-109.json")).unwrap();
        assert_eq!(Weights::default(), tested);
        assert!(Weights::parse(include_str!("../../../../profiles/m3.json")).is_ok());
    }

    #[test]
    fn strict_profile() {
        let w = Weights::default();
        let mut j = w.json();
        assert_eq!(Weights::parse(&j.to_string()), Ok(w));
        j["invalid"] = json!(1);
        assert!(Weights::parse(&j.to_string()).is_err());
        for v in [json!(0), json!(-1), json!(999999), json!(null), json!(1.5)] {
            let mut j = w.json();
            j["holes"] = v;
            assert!(Weights::parse(&j.to_string()).is_err());
        }
        assert!(Weights::parse("{}").is_err());
    }
}
