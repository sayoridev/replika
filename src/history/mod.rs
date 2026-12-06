use std::collections::HashMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const HALF_LIFE_SECS: f64 = 1_209_600.0; // 14 days
const STALE_PRUNE_SECS: u64 = 15_552_000; // 180 days

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageStats {
    pub count: u32,
    pub last_used: u64,
    pub pinned: bool,
}

#[derive(Debug, Default, Clone)]
pub struct LaunchHistory {
    entries: HashMap<String, UsageStats>,
    path: Option<PathBuf>,
}

impl LaunchHistory {
    pub fn load() -> Self {
        let path = default_history_path();
        let entries = path
            .as_deref()
            .and_then(|p| fs::read_to_string(p).ok())
            .map(|content| parse_history(&content))
            .unwrap_or_default();

        Self { entries, path }
    }

    pub fn record_launch(&mut self, item_name: &str) {
        let key = item_name.to_lowercase();
        let now = current_unix_secs();
        let entry = self.entries.entry(key).or_default();
        entry.count = entry.count.saturating_add(1);
        entry.last_used = now;
    }

    pub fn is_pinned(&self, item_name: &str) -> bool {
        let key = item_name.to_lowercase();
        self.entries.get(&key).is_some_and(|stats| stats.pinned)
    }

    pub fn toggle_pin(&mut self, item_name: &str) -> bool {
        let key = item_name.to_lowercase();
        let now_pinned = {
            let entry = self.entries.entry(key.clone()).or_default();
            entry.pinned = !entry.pinned;
            entry.pinned
        };

        if !now_pinned && self.entries.get(&key).is_some_and(|s| s.count == 0) {
            self.entries.remove(&key);
        }

        now_pinned
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        save_to_path(path, &self.entries, current_unix_secs())
    }

    pub fn frecency_bonus(&self, item_name: &str) -> i32 {
        let key = item_name.to_lowercase();
        let Some(stats) = self.entries.get(&key) else {
            return 0;
        };
        compute_frecency_bonus(*stats, current_unix_secs())
    }
}

fn default_history_path() -> Option<PathBuf> {
    env::var_os("APPDATA").map(|base| PathBuf::from(base).join("REPLIKA").join("history.tsv"))
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn compute_frecency_bonus(stats: UsageStats, now: u64) -> i32 {
    if stats.count == 0 || stats.last_used == 0 {
        return 0;
    }

    let age_secs = now.saturating_sub(stats.last_used);
    let decay = 0.5_f64.powf(age_secs as f64 / HALF_LIFE_SECS);
    let effective_count = f64::from(stats.count.min(100)) * decay;

    let recency_weight = if age_secs < 3_600 {
        4.0 // last hour
    } else if age_secs < 86_400 {
        3.0 // last 24 hours
    } else if age_secs < 604_800 {
        2.0 // last week
    } else if age_secs < 2_592_000 {
        1.0 // last 30 days
    } else {
        0.75
    };

    let raw = (effective_count * 10.0 * recency_weight).round() as i32;
    raw.clamp(0, 350)
}

fn parse_history(content: &str) -> HashMap<String, UsageStats> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let mut parts = line.split('\t');
        let (Some(name), Some(count_str), Some(last_str)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };

        let pinned = parts
            .next()
            .is_some_and(|flag| matches!(flag.trim(), "1" | "true" | "pin"));

        if let (Ok(count), Ok(last_used)) = (count_str.parse::<u32>(), last_str.parse::<u64>())
            && (count > 0 || pinned)
        {
            map.insert(
                name.to_string(),
                UsageStats {
                    count,
                    last_used,
                    pinned,
                },
            );
        }
    }
    map
}

fn serialize_history(entries: &HashMap<String, UsageStats>, now: u64) -> String {
    let mut rows: Vec<(&String, &UsageStats)> = entries
        .iter()
        .filter(|(_, stats)| {
            if stats.pinned {
                return true;
            }
            if stats.count == 0 {
                return false;
            }
            if now > 0 && stats.last_used > 0 {
                let age_secs = now.saturating_sub(stats.last_used);
                if age_secs > STALE_PRUNE_SECS && compute_frecency_bonus(**stats, now) == 0 {
                    return false;
                }
            }
            true
        })
        .collect();
    rows.sort_by_key(|(name, _)| *name);

    let mut out = String::new();
    for (name, stats) in rows {
        let sanitized = name.replace(['\t', '\n', '\r'], " ");
        if stats.pinned {
            out.push_str(&format!(
                "{sanitized}\t{}\t{}\t1\n",
                stats.count, stats.last_used
            ));
        } else {
            out.push_str(&format!(
                "{sanitized}\t{}\t{}\n",
                stats.count, stats.last_used
            ));
        }
    }
    out
}

fn save_to_path(path: &Path, entries: &HashMap<String, UsageStats>, now: u64) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serialize_history(entries, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_tsv_lines_and_skips_malformed() {
        let input = "notepad\t5\t1700000000\nbad_line\ncalc\t2\t1700000500\t1\n";
        let parsed = parse_history(input);
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed.get("notepad"),
            Some(&UsageStats {
                count: 5,
                last_used: 1_700_000_000,
                pinned: false,
            })
        );
        assert_eq!(
            parsed.get("calc"),
            Some(&UsageStats {
                count: 2,
                last_used: 1_700_000_500,
                pinned: true,
            })
        );
    }

    #[test]
    fn recent_launches_score_higher_than_old_ones() {
        let now = 2_000_000;
        let recent = UsageStats {
            count: 3,
            last_used: now - 300,
            pinned: false,
        };
        let old = UsageStats {
            count: 3,
            last_used: now - 1_000_000,
            pinned: false,
        };
        assert!(compute_frecency_bonus(recent, now) > compute_frecency_bonus(old, now));
    }

    #[test]
    fn gradual_decay_allows_recent_habits_to_beat_stale_launches() {
        let now = 10_000_000;
        let recent_habit = UsageStats {
            count: 3,
            last_used: now - 600, // 10 minutes ago
            pinned: false,
        };
        let stale_heavy = UsageStats {
            count: 50,
            last_used: now - (60 * 86_400), // 60 days ago
            pinned: false,
        };
        assert!(
            compute_frecency_bonus(recent_habit, now) > compute_frecency_bonus(stale_heavy, now)
        );
    }

    #[test]
    fn toggle_pin_persists_in_tsv_format() {
        let mut history = LaunchHistory::default();
        assert!(!history.is_pinned("Calculator"));

        assert!(history.toggle_pin("Calculator"));
        assert!(history.is_pinned("calculator"));

        let serialized = serialize_history(&history.entries, 2_000_000);
        assert_eq!(serialized, "calculator\t0\t0\t1\n");

        let reloaded = parse_history(&serialized);
        assert_eq!(
            reloaded.get("calculator"),
            Some(&UsageStats {
                count: 0,
                last_used: 0,
                pinned: true,
            })
        );

        assert!(!history.toggle_pin("Calculator"));
        assert!(!history.is_pinned("Calculator"));
        assert!(history.entries.is_empty());
    }
}
