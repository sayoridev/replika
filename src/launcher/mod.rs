use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LauncherItem {
    pub name: String,
    pub description: String,
    pub command: String,
    pub args: Vec<String>,
}

impl LauncherItem {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        command: impl Into<String>,
        args: &[&str],
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            command: command.into(),
            args: args.iter().map(|a| (*a).to_string()).collect(),
        }
    }

    pub fn matches(&self, query: &str) -> bool {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return true;
        }

        let haystack = format!(
            "{} {} {}",
            self.name.to_lowercase(),
            self.description.to_lowercase(),
            self.command.to_lowercase()
        );

        trimmed
            .split_whitespace()
            .all(|term| haystack.contains(&term.to_lowercase()))
    }
}

pub fn default_items() -> Vec<LauncherItem> {
    vec![
        LauncherItem::new("Notepad", "Windows text editor", "notepad.exe", &[]),
        LauncherItem::new("Calculator", "Windows calculator", "calc.exe", &[]),
        LauncherItem::new("File Explorer", "Browse local files", "explorer.exe", &[]),
        LauncherItem::new(
            "PowerShell",
            "Windows PowerShell terminal",
            "powershell.exe",
            &[],
        ),
        LauncherItem::new("Command Prompt", "Windows CMD shell", "cmd.exe", &[]),
        LauncherItem::new("Task Manager", "System process monitor", "taskmgr.exe", &[]),
        LauncherItem::new("Paint", "Basic image editor", "mspaint.exe", &[]),
    ]
}

pub fn filter_items(items: &[LauncherItem], query: &str) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| item.matches(query).then_some(idx))
        .collect()
}

pub fn launch_item(item: &LauncherItem) -> std::io::Result<()> {
    Command::new(&item.command).args(&item.args).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_matches_all() {
        let items = default_items();
        let filtered = filter_items(&items, "   ");
        assert_eq!(filtered.len(), items.len());
    }

    #[test]
    fn multi_word_case_insensitive_filter() {
        let items = default_items();
        let filtered = filter_items(&items, "file local");
        assert_eq!(filtered.len(), 1);
        assert_eq!(items[filtered[0]].name, "File Explorer");
    }
}
