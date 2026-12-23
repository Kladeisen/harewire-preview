//! Which of the ideas helped, by passed tries and nothing else. Pure arithmetic.

use crate::compare::chance;
use serde::Serialize;

/// How one setup did in all its tries.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Tally {
    pub name: String,
    pub passed: u32,
    pub counted: u32,
    pub wanted: u32,
    /// Per counted try.
    pub usd: Option<f64>,
    pub seconds: f64,
    /// Bytes of its notes and scripts.
    pub size: usize,
    /// Files that a check names and that a try which passed has changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub touched: Vec<String>,
}

impl Tally {
    pub fn of(&self) -> String {
        format!("{} of {}", self.passed, self.counted)
    }
    /// The tries of the same thing under another name.
    pub(super) fn add(&mut self, more: &Tally) {
        let (a, b) = (self.counted as f64, more.counted as f64);
        let mean = |x: f64, y: f64| if a + b > 0.0 { (x * a + y * b) / (a + b) } else { 0.0 };
        self.usd = match (self.counted, more.counted) {
            (_, 0) => self.usd,
            (0, _) => more.usd,
            _ => self.usd.zip(more.usd).map(|(x, y)| mean(x, y)),
        };
        self.seconds = mean(self.seconds, more.seconds);
        self.passed += more.passed;
        self.counted += more.counted;
        self.wanted += more.wanted;
        self.touched.extend(more.touched.iter().filter(|t| !self.touched.contains(t)).cloned().collect::<Vec<_>>());
    }
    /// All its tries say something, and none of them could have changed what passing means.
    pub(super) fn sound(&self) -> bool {
        self.counted > 0 && self.counted == self.wanted && self.touched.is_empty()
    }
}

/// The best of `others` against plain: who, by what luck at most, and whether that is more than luck.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Choice {
    pub name: Option<String>,
    pub proven: bool,
    /// If none of them made a difference: how often would the luckiest of them look at least this good?
    pub odds: f64,
}

/// Most passes, then the smallest. Plain is one of the choices, and has nothing to be read.
pub fn choose(plain: &Tally, others: &[Tally]) -> Choice {
    let mut best: Vec<&Tally> = others.iter().filter(|t| t.sound()).collect();
    best.sort_by_key(|t| (std::cmp::Reverse(t.passed), t.size));
    let Some(best) = best.first().filter(|b| b.passed * plain.counted > plain.passed * b.counted) else {
        return Choice::default();
    };
    // The best of several has more chances to be lucky than one that was named beforehand.
    let (it, bare) = ((best.passed, best.counted), (plain.passed, plain.counted));
    let proven = chance(it, bare) * others.len() as f64 <= 0.05;
    Choice { name: Some(best.name.clone()), proven, odds: luck(it, bare, others.len()) }
}

/// If none of `ideas` made a difference: how often would the luckiest of them look at least this good against plain? Nobody
/// knows how often plain is right in the long run, so this is for the case in which luck does the most.
pub(super) fn luck((a, n): (u32, u32), (b, m): (u32, u32), ideas: usize) -> f64 {
    let seen = chance((a, n), (b, m)) + 1e-9;
    let as_good = |b: u32| (0..=n).find(|a| chance((*a, n), (b, m)) <= seen).unwrap_or(n + 1);
    let from: Vec<u32> = (0..=m).map(as_good).collect();
    let ways = |n: u32, k: u32| (0..k).fold(1.0, |c, i| c * (n - i) as f64 / (i + 1) as f64);
    let exactly = |n: u32, k: u32, p: f64| ways(n, k) * p.powi(k as i32) * (1.0 - p).powi((n - k) as i32);
    let at = |p: f64| {
        let one = |b: u32| (from[b as usize]..=n).map(|a| exactly(n, a, p)).sum::<f64>().min(1.0);
        (0..=m).map(|b| exactly(m, b, p) * (1.0 - (1.0 - one(b)).powi(ideas as i32))).sum::<f64>()
    };
    (0..=200).map(|i| at(i as f64 / 200.0)).fold(0.0, f64::max).min(1.0)
}

/// The cheapest setting that passed every time and is clearly better than plain.
pub(super) fn enough(plain: &Tally, settings: &[Tally]) -> Option<Tally> {
    let clear = |t: &&Tally| {
        t.sound() && t.passed == t.counted && chance((t.passed, t.counted), (plain.passed, plain.counted)) <= 0.05
    };
    let cost = |t: &Tally| t.usd.unwrap_or(f64::MAX);
    settings.iter().filter(clear).min_by(|a, b| cost(a).total_cmp(&cost(b))).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(name: &str, passed: u32, counted: u32, size: usize) -> Tally {
        Tally { name: name.into(), passed, counted, wanted: 6, size, usd: Some(0.01), ..Tally::default() }
    }

    #[test]
    fn the_best_wins_the_smaller_one_if_equal_and_plain_if_nothing_is_better() {
        let who = |plain: Tally, others: &[Tally]| choose(&plain, others).name;
        assert_eq!(
            who(t("plain", 2, 6, 0), &[t("work", 4, 6, 9), t("field", 1, 6, 1), t("both", 6, 6, 5)]).as_deref(),
            Some("both")
        );
        assert_eq!(
            who(t("plain", 3, 6, 0), &[t("work", 2, 6, 9), t("field", 6, 6, 9), t("both", 3, 6, 5)]).as_deref(),
            Some("field")
        );
        assert_eq!(who(t("plain", 3, 6, 0), &[t("work", 5, 6, 9), t("field", 5, 6, 8)]).as_deref(), Some("field"));
        assert_eq!(who(t("plain", 3, 6, 0), &[t("work", 3, 6, 1), t("both", 2, 6, 1)]), None);
        // Tries that did not count could have been lost, and one that changed the check may have changed what passing means.
        assert_eq!(who(t("plain", 0, 6, 0), &[t("work", 5, 5, 1)]), None);
        assert_eq!(who(t("plain", 0, 6, 0), &[Tally { touched: vec!["check.py".into()], ..t("work", 6, 6, 1) }]), None);
        assert_eq!(who(t("plain", 0, 6, 0), &[]), None);
    }

    #[test]
    fn proven_means_more_than_the_luck_of_the_best_of_three() {
        let three = |passed| [t("work", passed, 6, 1), t("field", 0, 6, 1), t("both", 0, 6, 1)];
        assert!(choose(&t("plain", 1, 6, 0), &three(6)).proven);
        assert!(!choose(&t("plain", 2, 6, 0), &three(6)).proven);
        assert!(choose(&t("plain", 2, 6, 0), &three(6)[..1]).proven);
        assert!(!choose(&t("plain", 0, 6, 0), &three(3)).proven);
    }

    #[test]
    fn a_setting_is_enough_only_if_it_never_failed() {
        let cheap = |usd, tally| Tally { usd: Some(usd), ..tally };
        let plain = t("plain", 1, 6, 0);
        let all =
            [cheap(0.03, t("thinking", 6, 6, 0)), cheap(0.02, t("other", 6, 6, 0)), cheap(0.01, t("less", 5, 6, 0))];
        assert_eq!(enough(&plain, &all).unwrap().name, "other");
        assert!(enough(&plain, &all[2..]).is_none());
        assert!(enough(&t("plain", 4, 6, 0), &all).is_none());
    }
}
