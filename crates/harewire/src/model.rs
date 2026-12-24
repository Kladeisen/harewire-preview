//! A model as the config describes it: where it is, what it is called, which key it needs, what it costs.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// Base address of an OpenAI-compatible API, normally ending in `/v1`.
    pub url: String,
    pub model: String,
    /// The NAME of the key: an environment variable, or what it was stored under with `harewire key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_env: Option<String>,
    /// Header that carries one stable id per conversation, for providers that want one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_header: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// Absent means not known, which is shown as such.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
    /// How many tokens a conversation may take before the oldest parts are shortened.
    #[serde(default = "default_context")]
    pub context: u64,
    /// Most tokens in one reply, thinking included. Default: 32,000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u64>,
    /// Sent along in every request as it is, such as `{ reasoning_effort = "low" }`.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub extra: Map<String, Value>,
    /// The words it knows for `reasoning_effort`, if the list of models does not know them or is wrong. Not for the loop, so
    /// the digest of a setup does not change with them.
    #[serde(default, skip_serializing)]
    pub levels: Option<Vec<String>>,
    /// It is not in the config itself: another model of the provider in this section. See `crate::catalogue`.
    #[serde(skip)]
    pub of: Option<String>,
}

impl Model {
    pub fn is_local(&self) -> bool {
        crate::http::Url::parse(&self.url).is_ok_and(|u| u.is_this_pc())
    }
}

fn default_context() -> u64 {
    100_000
}

/// US dollars per million tokens.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub input: f64,
    /// For input the provider had cached. The same as `input` if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<f64>,
    pub output: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak: Option<Peak>,
}

/// Hours when everything costs `times` as much, Monday to Friday.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Peak {
    pub times: f64,
    /// UTC, from the first hour up to the second: `[[1, 4], [6, 10]]`.
    pub utc_hours: Vec<[u64; 2]>,
}

impl Price {
    /// What this many tokens cost at `ms` (Unix milliseconds).
    pub fn cost(&self, input: u64, cached: u64, output: u64, ms: u64) -> f64 {
        let fresh = input.saturating_sub(cached) as f64;
        let plain = fresh * self.input
            + cached.min(input) as f64 * self.cached.unwrap_or(self.input)
            + output as f64 * self.output;
        let hours = ms / 3_600_000;
        let (day, hour) = (hours / 24, hours % 24);
        let weekend = matches!((day + 4) % 7, 0 | 6); // 1 January 1970 was a Thursday
        let times = match &self.peak {
            Some(p) if !weekend && p.utc_hours.iter().any(|[from, to]| (*from..*to).contains(&hour)) => p.times,
            _ => 1.0,
        };
        plain * times / 1e6
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_know_cached_tokens_peak_hours_and_weekends() {
        let peak = Some(Peak { times: 2.0, utc_hours: vec![[1, 4], [6, 10]] });
        let p = Price { input: 0.15, cached: Some(0.003), output: 0.6, peak };
        let at = |day: u64, hour: u64| (day * 24 + hour) * 3_600_000;
        let tuesday = 20_809; // 2026-12-22
        let plain = (400_000.0 * 0.15 + 600_000.0 * 0.003 + 100_000.0 * 0.6) / 1e6;
        for (day, hour, times) in [
            (0, 0, 1.0),
            (0, 1, 2.0),
            (0, 3, 2.0),
            (0, 4, 1.0),
            (0, 9, 2.0),
            (0, 10, 1.0),
            (4, 2, 1.0),
            (5, 7, 1.0),
            (6, 7, 2.0),
        ] {
            let cost = p.cost(1_000_000, 600_000, 100_000, at(tuesday + day, hour));
            assert!((cost - plain * times).abs() < 1e-12, "day +{day} hour {hour}: {cost}");
        }
        let flat = Price { input: 1.0, cached: None, output: 2.0, peak: None };
        assert_eq!(flat.cost(1_000_000, 1_000_000, 500_000, 0), 2.0);
    }
}
