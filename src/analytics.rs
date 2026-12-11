//! Aggregated usage analytics, stored as `analytics.json`.

use crate::config;
use crate::date::LocalDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const KEEP_DAYS: i64 = 120;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Analytics {
    /// `YYYY-MM-DD` -> command trigger -> number of uses.
    #[serde(default)]
    pub days: BTreeMap<String, BTreeMap<String, u64>>,
}

impl Analytics {
    pub fn load() -> Self {
        let path = config::paths().analytics;
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let text = text.trim_start_matches('\u{feff}');
        match serde_json::from_str(text) {
            Ok(v) => v,
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config::paths().analytics;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, text + "\n").map_err(|e| e.to_string())
    }

    pub fn record(&mut self, command: &str, day: LocalDate) {
        let key = day.key();
        *self
            .days
            .entry(key)
            .or_default()
            .entry(command.to_string())
            .or_insert(0) += 1;
        self.prune(day);
    }

    pub fn prune(&mut self, today: LocalDate) {
        let cutoff = today.to_days() - KEEP_DAYS;
        self.days.retain(|key, _| {
            LocalDate::parse_key(key)
                .map(|d| d.to_days() >= cutoff)
                .unwrap_or(false)
        });
    }

    pub fn day(&self, day: LocalDate) -> BTreeMap<String, u64> {
        self.days.get(&day.key()).cloned().unwrap_or_default()
    }

    pub fn last_days(&self, today: LocalDate, n: i64) -> Vec<(LocalDate, BTreeMap<String, u64>)> {
        (0..n)
            .rev()
            .map(|offset| {
                let day = today.add_days(-offset);
                (day, self.day(day))
            })
            .collect()
    }

    pub fn total_in(&self, days: &[(LocalDate, BTreeMap<String, u64>)]) -> u64 {
        days.iter().flat_map(|(_, m)| m.values()).sum()
    }

    pub fn month_total(&self, today: LocalDate) -> u64 {
        let prefix = today.month_key();
        self.days
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .flat_map(|(_, m)| m.values())
            .sum()
    }

    pub fn previous_month_total(&self, today: LocalDate) -> u64 {
        let first = LocalDate {
            year: today.year,
            month: today.month,
            day: 1,
        };
        let prev = first.add_days(-1);
        let prefix = prev.month_key();
        self.days
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .flat_map(|(_, m)| m.values())
            .sum()
    }

    pub fn top_this_month(&self, today: LocalDate) -> Option<(String, u64)> {
        let prefix = today.month_key();
        let mut totals: BTreeMap<String, u64> = BTreeMap::new();
        for (key, commands) in &self.days {
            if key.starts_with(&prefix) {
                for (command, count) in commands {
                    *totals.entry(command.clone()).or_insert(0) += count;
                }
            }
        }
        totals
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
    }

    /// Commands seen in the window, most used first.
    pub fn commands_in(&self, days: &[(LocalDate, BTreeMap<String, u64>)]) -> Vec<(String, u64)> {
        let mut totals: BTreeMap<String, u64> = BTreeMap::new();
        for (_, commands) in days {
            for (command, count) in commands {
                *totals.entry(command.clone()).or_insert(0) += count;
            }
        }
        let mut rows: Vec<(String, u64)> = totals.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        rows
    }

    pub fn last_used(&self) -> Option<(LocalDate, String, u64)> {
        let (key, commands) = self.days.iter().next_back()?;
        let (command, count) = commands
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))?;
        Some((LocalDate::parse_key(key)?, command.clone(), *count))
    }
}
