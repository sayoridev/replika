use crate::history::LaunchHistory;
use crate::launcher::LauncherItem;

pub fn rank_items(items: &[LauncherItem], query: &str, history: &LaunchHistory) -> Vec<usize> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        let mut indices: Vec<usize> = (0..items.len()).collect();
        indices.sort_by(|&idx_a, &idx_b| {
            let bonus_a = history.frecency_bonus(&items[idx_a].name);
            let bonus_b = history.frecency_bonus(&items[idx_b].name);
            bonus_b.cmp(&bonus_a).then_with(|| {
                items[idx_a]
                    .name
                    .to_lowercase()
                    .cmp(&items[idx_b].name.to_lowercase())
            })
        });
        return indices;
    }

    let mut scored: Vec<(i32, usize)> = items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            score_item(item, trimmed).map(|score| (score + history.frecency_bonus(&item.name), idx))
        })
        .collect();

    scored.sort_by(|(score_a, idx_a), (score_b, idx_b)| {
        score_b
            .cmp(score_a)
            .then_with(|| items[*idx_a].name.len().cmp(&items[*idx_b].name.len()))
            .then_with(|| {
                items[*idx_a]
                    .name
                    .to_lowercase()
                    .cmp(&items[*idx_b].name.to_lowercase())
            })
    });

    scored.into_iter().map(|(_, idx)| idx).collect()
}

fn score_item(item: &LauncherItem, query: &str) -> Option<i32> {
    let name_score = score_field(&item.name, query);
    let desc_score = score_field(&item.description, query).map(|s| s / 2);

    match (name_score, desc_score) {
        (Some(n), Some(d)) => Some(n.max(d) + 5),
        (Some(n), None) => Some(n),
        (None, Some(d)) => Some(d),
        (None, None) => None,
    }
}

fn score_field(text: &str, query: &str) -> Option<i32> {
    let text_lower = text.to_lowercase();
    let query_lower = query.to_lowercase();

    if text_lower == query_lower {
        return Some(1000);
    }

    if text_lower.starts_with(&query_lower) {
        return Some(850 - (text_lower.len() as i32 - query_lower.len() as i32).min(150));
    }

    if let Some(pos) = text_lower.find(&query_lower) {
        let boundary_bonus = if pos == 0 || is_boundary_before(&text_lower, pos) {
            80
        } else {
            0
        };
        return Some(650 + boundary_bonus - (pos as i32 * 2).min(120));
    }

    fuzzy_subsequence_score(&text_lower, &query_lower)
}

fn is_boundary_before(text: &str, byte_idx: usize) -> bool {
    text[..byte_idx]
        .chars()
        .next_back()
        .is_some_and(|c| !c.is_alphanumeric())
}

fn fuzzy_subsequence_score(text: &str, query: &str) -> Option<i32> {
    let text_chars: Vec<char> = text.chars().collect();
    let query_chars: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).collect();
    if query_chars.is_empty() {
        return None;
    }

    let mut score: i32 = 100;
    let mut t_idx = 0;
    let mut prev_match: Option<usize> = None;

    for q_ch in query_chars {
        let mut found = None;
        while t_idx < text_chars.len() {
            if text_chars[t_idx] == q_ch {
                found = Some(t_idx);
                t_idx += 1;
                break;
            }
            t_idx += 1;
        }

        let pos = found?;

        if pos == 0 || !text_chars[pos - 1].is_alphanumeric() {
            score += 35;
        }

        if let Some(prev) = prev_match {
            if pos == prev + 1 {
                score += 25;
            } else {
                score -= ((pos - prev - 1) as i32 * 3).min(30);
            }
        } else {
            score -= (pos as i32 * 2).min(40);
        }

        prev_match = Some(pos);
    }

    Some(score.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::LaunchTarget;

    fn make_item(name: &str, description: &str) -> LauncherItem {
        LauncherItem {
            name: name.to_string(),
            description: description.to_string(),
            target: LaunchTarget::Command {
                program: "noop".to_string(),
                args: Vec::new(),
            },
        }
    }

    #[test]
    fn empty_query_prioritizes_frequently_launched_items() {
        let items = vec![make_item("Alpha", "First"), make_item("Beta", "Second")];
        let mut history = LaunchHistory::default();
        history.record_launch("Beta");
        assert_eq!(rank_items(&items, "", &history), vec![1, 0]);
    }

    #[test]
    fn exact_and_prefix_outrank_substring_and_fuzzy() {
        let items = vec![
            make_item("My Code Editor", "Tools"),
            make_item("Code", "IDE"),
            make_item("Codebase Viewer", "Tools"),
            make_item("C O D E", "Spaced"),
        ];
        let history = LaunchHistory::default();
        let ranked = rank_items(&items, "code", &history);
        assert_eq!(ranked[0], 1); // exact: Code
        assert_eq!(ranked[1], 2); // prefix: Codebase Viewer
        assert_eq!(ranked[2], 0); // substring: My Code Editor
    }

    #[test]
    fn acronym_fuzzy_match_works() {
        let items = vec![
            make_item("Notepad", "Text editor"),
            make_item("Visual Studio Code", "Development"),
        ];
        let history = LaunchHistory::default();
        let ranked = rank_items(&items, "vsc", &history);
        assert_eq!(ranked, vec![1]);
    }
}
