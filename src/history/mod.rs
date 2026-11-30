use std::collections::HashMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UsageStats {
    pub count: u32,
    pub last_used: u64,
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

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        save_to_path(path, &self.entries)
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
    let age_secs = now.saturating_sub(stats.last_used);
    let recency_weight = if age_secs < 3_600 {
        4 // ultima ora
    } else if age_secs < 86_400 {
        3 // ultime 24 ore
    } else if age_secs < 604_800 {
        2 // ultima settimana
    } else {
        1
    };

    let raw = (stats.count.min(50) as i32) * 10 * recency_weight;
    raw.min(350)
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

        if let (Ok(count), Ok(last_used)) = (count_str.parse::<u32>(), last_str.parse::<u64>()) {
            map.insert(name.to_string(), UsageStats { count, last_used });
        }
    }
    map
}

fn save_to_path(path: &Path, entries: &HashMap<String, UsageStats>) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut rows: Vec<(&String, &UsageStats)> = entries.iter().collect();
    rows.sort_by_key(|(name, _)| *name);

    let mut out = String::new();
    for (name, stats) in rows {
        let sanitized = name.replace(['\t', '\n', '\r'], " ");
        out.push_str(&format!(
            "{sanitized}\t{}\t{}\n",
            stats.count, stats.last_used
        ));
    }

    fs::write(path, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_tsv_lines_and_skips_malformed() {
        let input = "notepad\t5\t1700000000\nbad_line\ncalc\t2\t1700000500\n";
        let parsed = parse_history(input);
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed.get("notepad"),
            Some(&UsageStats {
                count: 5,
                last_used: 1_700_000_000
            })
        );
    }

    #[test]
    fn recent_launches_score_higher_than_old_ones() {
        let now = 2_000_000;
        let recent = UsageStats {
            count: 3,
            last_used: now - 300,
        };
        let old = UsageStats {
            count: 3,
            last_used: now - 1_000_000,
        };
        assert!(compute_frecency_bonus(recent, now) > compute_frecency_bonus(old, now));
    }
}
