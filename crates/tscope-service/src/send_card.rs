//! 发给模型之前 (design/v4 b3-dialogs): the one box every send shows first — how many, how many
//! tokens and how much at most, where it goes — then what each request carries and the first
//! one as it will go. Both ends draw it from this.
use serde::Serialize;

/// One of the three big figures: "465" over "条轨迹" over "swe-mini 全部".
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Fig {
    pub big: String,
    pub label: String,
    pub sub: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SendCard {
    /// 条数, token, 发到.
    pub figures: Vec<Fig>,
    /// "每条发：问题和整条轨迹。第一条是这样：".
    pub each: String,
    /// The first request, a few short lines.
    pub first: Vec<String>,
    /// What is left out or can't go ("40 条已经有回答，不再发").
    pub note: String,
    /// The "这个项目以后不用再问" box, ticked or not; None where it is not offered.
    pub remember: Option<bool>,
    /// What 发送 does when it can't go (too big): empty when it can.
    pub blocked: String,
}

/// "1.7 M", "352 K", "26,700" → as the big token figure.
pub fn tokens_big(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1} M", n as f64 / 1e6)
    } else if n >= 100_000 {
        format!("{} K", n / 1000)
    } else {
        tscope_analysis::llm::thousands(n)
    }
}

/// "最多 $3.80", or "价格未知".
pub fn cost_sub(cost_max: Option<f64>) -> String {
    match cost_max {
        Some(c) if c < 0.01 => format!("最多 ${c:.4}"),
        Some(c) => format!("最多 ${c:.2}"),
        None => "价格未知".into(),
    }
}

/// The three figures in order.
pub fn figures(count: (String, &str, String), tokens: u64, cost_max: Option<f64>, host: &str, model: &str) -> Vec<Fig> {
    vec![
        Fig { big: count.0, label: count.1.into(), sub: count.2 },
        Fig { big: tokens_big(tokens), label: "token".into(), sub: cost_sub(cost_max) },
        Fig { big: host.into(), label: "发到".into(), sub: model.into() },
    ]
}

/// A line of the first request, cut to fit the box.
pub fn short(s: &str, n: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= n { one } else { format!("{}…", one.chars().take(n).collect::<String>()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_big_figures_read_short() {
        assert_eq!(tokens_big(1_712_000), "1.7 M");
        assert_eq!(tokens_big(352_514), "352 K");
        assert_eq!(tokens_big(26_700), "26,700");
        assert_eq!(cost_sub(Some(3.8)), "最多 $3.80");
        assert_eq!(cost_sub(Some(0.0031)), "最多 $0.0031");
        assert_eq!(cost_sub(None), "价格未知");
        assert_eq!(short("问题：这条  轨迹\n有没有", 6), "问题：这条 …");
        let f = figures(("465".into(), "条轨迹", "swe-mini 全部".into()), 1_712_000, Some(3.8), "api.x", "m");
        assert_eq!(f[1].big, "1.7 M");
        assert_eq!(f[2].label, "发到");
    }
}
