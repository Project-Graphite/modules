use serde::{Deserialize, Serialize};
use serde_json::Value;

const WEEK: u64 = 10_080;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub minutes: u64,
    pub used_percent: f64,
    pub resets_ms: Option<u64>,
    #[serde(default)]
    pub scope: Option<String>,
}

impl Window {
    pub fn label(&self) -> String {
        let span = span(self.minutes);
        match &self.scope {
            Some(scope) => format!("{span}, {scope}"),
            None => span,
        }
    }

    pub fn used_at(&self, now_ms: u64) -> f64 {
        if self.resets_ms.is_some_and(|resets| resets <= now_ms) {
            0.
        } else {
            self.used_percent
        }
    }
}

pub fn span(minutes: u64) -> String {
    match minutes {
        WEEK => "Week".to_owned(),
        40_320..=44_640 => "Month".to_owned(),
        1_440 => "Day".to_owned(),
        minutes if minutes % 1_440 == 0 => format!("{} days", minutes / 1_440),
        minutes if minutes % 60 == 0 => format!("{} hours", minutes / 60),
        minutes => format!("{minutes} minutes"),
    }
}

pub fn claude(utilization: &Value) -> Vec<Window> {
    let mut windows = utilization
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, window)| {
            let (minutes, scope) = match key.as_str() {
                "five_hour" => (300, None),
                "seven_day" => (WEEK, None),
                other => (WEEK, Some(capital(other.strip_prefix("seven_day_")?))),
            };
            Some(Window {
                minutes,
                used_percent: window["utilization"].as_f64()?,
                resets_ms: window["resets_at"].as_str().and_then(iso_ms),
                scope,
            })
        })
        .collect::<Vec<_>>();
    for limit in utilization["limits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|limit| limit["kind"] == "weekly_scoped")
    {
        if let (Some(used_percent), Some(model)) = (
            limit["percent"].as_f64(),
            limit["scope"]["model"]["display_name"].as_str(),
        ) && windows
            .iter()
            .all(|window| window.scope.as_deref() != Some(model))
        {
            windows.push(Window {
                minutes: WEEK,
                used_percent,
                resets_ms: limit["resets_at"].as_str().and_then(iso_ms),
                scope: Some(model.to_owned()),
            });
        }
    }
    windows.sort_by(|a, b| (a.minutes, &a.scope).cmp(&(b.minutes, &b.scope)));
    windows
}

pub fn codex(rate_limits: &Value) -> Vec<Window> {
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let window = &rate_limits[key];
            Some(Window {
                minutes: window["window_minutes"].as_u64()?,
                used_percent: window["used_percent"].as_f64()?,
                resets_ms: window["resets_at"].as_u64().map(|seconds| seconds * 1_000),
                scope: None,
            })
        })
        .collect()
}

pub fn antigravity(reply: &Value) -> Vec<Window> {
    reply["command"]["data"]["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|group| {
            group["buckets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|bucket| bucket["disabled"] != true)
                .filter_map(|bucket| {
                    Some(Window {
                        minutes: match bucket["window"].as_str()? {
                            "weekly" => WEEK,
                            hours => hours.strip_suffix('h')?.parse::<u64>().ok()? * 60,
                        },
                        used_percent: (1.
                            - bucket["remaining_fraction"]
                                .as_f64()
                                .filter(|left| (0. ..=1.).contains(left))?)
                            * 100.,
                        resets_ms: bucket["reset_time"].as_str().and_then(iso_ms),
                        scope: group["name"].as_str().map(|name| {
                            name.strip_suffix(" Models")
                                .or_else(|| name.strip_suffix(" models"))
                                .unwrap_or(name)
                                .to_owned()
                        }),
                    })
                })
        })
        .collect()
}

pub fn iso_ms(text: &str) -> Option<u64> {
    let digits = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (digits(0, 4)?, digits(5, 7)?, digits(8, 10)?);
    let (hour, minute, second) = (digits(11, 13)?, digits(14, 16)?, digits(17, 19)?);
    let rest = text.get(19..)?;
    let fraction = rest.strip_prefix('.').map_or("", |after| {
        &after[..after.bytes().take_while(u8::is_ascii_digit).count()]
    });
    let millis = fraction
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(3)
        .fold(0, |sum, digit| sum * 10 + i64::from(digit - b'0'));
    let offset = match rest.find(['+', '-']).map(|at| rest.split_at(at).1) {
        Some(zone) => {
            let minutes = zone.get(1..3)?.parse::<i64>().ok()? * 60
                + zone
                    .get(3..)?
                    .trim_start_matches(':')
                    .parse::<i64>()
                    .unwrap_or_default();
            if zone.starts_with('-') {
                -minutes
            } else {
                minutes
            }
        }
        None => 0,
    };
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + year_of_era * 365 + year_of_era / 4 - year_of_era / 100
        + day_of_year
        - 719_468;
    u64::try_from((days * 86_400 + hour * 3_600 + (minute - offset) * 60 + second) * 1_000 + millis)
        .ok()
}

fn capital(key: &str) -> String {
    let mut letters = key.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect::<String>())
        .unwrap_or_default()
        .replace('_', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(sample: &str) -> Value {
        serde_json::from_str(sample).unwrap()
    }

    fn shown(windows: &[Window]) -> Vec<(String, f64, Option<u64>)> {
        windows
            .iter()
            .map(|window| (window.label(), window.used_percent, window.resets_ms))
            .collect()
    }

    #[test]
    fn claude_gives_its_windows_and_the_week_of_one_model() {
        let config = read(include_str!("../samples/claude.json"));
        assert_eq!(
            shown(&claude(&config["cachedUsageUtilization"]["utilization"])),
            [
                ("5 hours".to_owned(), 17., Some(1_800_009_000_500)),
                ("Week".to_owned(), 24., Some(1_800_432_000_000)),
                ("Week, Fable".to_owned(), 32., Some(1_800_432_000_000)),
            ]
        );
        assert_eq!(claude(&Value::Null), []);
    }

    #[test]
    fn a_model_that_claude_names_twice_counts_once() {
        let windows = claude(&json!({
            "seven_day_opus": {"utilization": 40, "resets_at": null},
            "limits": [{"kind": "weekly_scoped", "percent": 40, "scope": {"model": {"display_name": "Opus"}}}]
        }));
        assert_eq!(shown(&windows), [("Week, Opus".to_owned(), 40., None)]);
    }

    #[test]
    fn codex_gives_its_two_windows() {
        let line = read(include_str!("../samples/codex.jsonl"));
        assert_eq!(
            shown(&codex(&line["payload"]["rate_limits"])),
            [
                ("5 hours".to_owned(), 7., Some(1_800_009_000_000)),
                ("Week".to_owned(), 10., Some(1_800_432_000_000)),
            ]
        );
        assert_eq!(codex(&json!({"primary": null, "secondary": null})), []);
    }

    #[test]
    fn antigravity_gives_what_is_used_of_each_group_that_counts() {
        let reply = read(include_str!("../samples/antigravity.json"));
        assert_eq!(
            shown(&antigravity(&reply)),
            [
                ("Week, Gemini".to_owned(), 25., Some(1_800_432_000_000)),
                ("5 hours, Gemini".to_owned(), 50., Some(1_800_009_000_000)),
                ("Week, Claude and GPT".to_owned(), 0., None),
            ]
        );
        assert_eq!(antigravity(&json!({"status": "ERROR"})), []);
    }

    #[test]
    fn a_window_that_has_reset_is_empty() {
        let window = Window {
            minutes: 300,
            used_percent: 42.,
            resets_ms: Some(10),
            scope: None,
        };
        assert_eq!((window.used_at(9), window.used_at(10)), (42., 0.));
    }

    #[test]
    fn a_window_kept_without_a_scope_is_still_read() {
        let kept = r#"{"minutes":300,"used_percent":1.0,"resets_ms":null}"#;
        assert_eq!(
            serde_json::from_str::<Window>(kept).unwrap().label(),
            "5 hours"
        );
    }

    #[test]
    fn spans_are_named() {
        assert_eq!(
            [90, 300, 1_440, 4_320, 10_080, 43_200].map(span),
            ["90 minutes", "5 hours", "Day", "3 days", "Week", "Month"]
        );
    }

    #[test]
    fn times_are_read_with_their_fraction_and_zone() {
        assert_eq!(iso_ms("1970-01-02T00:00:00.5Z"), Some(86_400_500));
        assert_eq!(
            iso_ms("2026-12-22 12:46:39.8556614+00:00"),
            Some(1_797_943_599_855)
        );
        assert_eq!(iso_ms("2024-02-29T00:00:00Z"), Some(1_709_164_800_000));
        for zone in ["+02:00", "+0200", "+02"] {
            assert_eq!(iso_ms(&format!("1970-01-01T02:00:00{zone}")), Some(0));
        }
        assert_eq!(iso_ms("1970-01-01T00:00:00-01:30"), Some(5_400_000));
        assert_eq!(iso_ms("yesterday"), None);
    }
}
