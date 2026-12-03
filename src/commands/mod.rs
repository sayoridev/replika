use std::ffi::OsStr;
use std::io;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchEngine {
    pub prefix: String,
    pub label: String,
    pub url_template: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemCommandKind {
    Lock,
    Sleep,
    Restart,
    Shutdown,
    Settings,
    OpenConfig,
    ReloadIndex,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickAction {
    CopyText {
        title: String,
        description: String,
        value: String,
    },
    OpenUrl {
        title: String,
        description: String,
        url: String,
    },
    SystemCommand {
        title: String,
        description: String,
        kind: SystemCommandKind,
    },
}

impl QuickAction {
    pub fn title(&self) -> &str {
        match self {
            Self::CopyText { title, .. }
            | Self::OpenUrl { title, .. }
            | Self::SystemCommand { title, .. } => title,
        }
    }

    pub fn description(&self) -> &str {
        match self {
            Self::CopyText { description, .. }
            | Self::OpenUrl { description, .. }
            | Self::SystemCommand { description, .. } => description,
        }
    }
}

struct SystemCommandSpec {
    name: &'static str,
    aliases: &'static [&'static str],
    label: &'static str,
    description: &'static str,
    kind: SystemCommandKind,
}

const SYSTEM_COMMANDS: &[SystemCommandSpec] = &[
    SystemCommandSpec {
        name: "lock",
        aliases: &["lockworkstation"],
        label: "Lock Workstation",
        description: "System · Lock Windows session",
        kind: SystemCommandKind::Lock,
    },
    SystemCommandSpec {
        name: "sleep",
        aliases: &["suspend", "standby"],
        label: "Sleep",
        description: "Power · Suspend system to RAM",
        kind: SystemCommandKind::Sleep,
    },
    SystemCommandSpec {
        name: "settings",
        aliases: &["prefs"],
        label: "Windows Settings",
        description: "System · Open ms-settings:",
        kind: SystemCommandKind::Settings,
    },
    SystemCommandSpec {
        name: "config",
        aliases: &["cfg"],
        label: "Edit Config File",
        description: "System · Open %APPDATA%\\replika\\config",
        kind: SystemCommandKind::OpenConfig,
    },
    SystemCommandSpec {
        name: "reload",
        aliases: &["refresh", "rescan"],
        label: "Reload Config & Index",
        description: "System · Reload config and rescan apps [F5]",
        kind: SystemCommandKind::ReloadIndex,
    },
    SystemCommandSpec {
        name: "restart",
        aliases: &["reboot"],
        label: "Restart PC",
        description: "Power · Reboot Windows immediately",
        kind: SystemCommandKind::Restart,
    },
    SystemCommandSpec {
        name: "shutdown",
        aliases: &["poweroff", "halt"],
        label: "Shut Down PC",
        description: "Power · Power off Windows immediately",
        kind: SystemCommandKind::Shutdown,
    },
];

pub fn resolve_command_with_web(
    query: &str,
    custom_web: &[WebSearchEngine],
) -> Option<QuickAction> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(action) = resolve_system_commands(trimmed).into_iter().next() {
        return Some(action);
    }

    if let Some(action) = parse_web_search(trimmed, custom_web) {
        return Some(action);
    }

    parse_calculator(trimmed)
}

pub fn resolve_system_commands(query: &str) -> Vec<QuickAction> {
    let trimmed = query.trim();
    let Some(rest) = trimmed
        .strip_prefix(':')
        .or_else(|| trimmed.strip_prefix('!'))
    else {
        return Vec::new();
    };

    let prefix_char = trimmed.chars().next().unwrap_or(':');
    let needle = rest.trim().to_lowercase();

    let mut exact = Vec::new();
    let mut prefix_matches = Vec::new();
    let mut other_matches = Vec::new();

    for spec in SYSTEM_COMMANDS {
        let action = QuickAction::SystemCommand {
            title: format!("{prefix_char}{} — {}", spec.name, spec.label),
            description: spec.description.to_string(),
            kind: spec.kind,
        };

        if needle.is_empty() {
            other_matches.push(action);
            continue;
        }

        if spec.name == needle || spec.aliases.contains(&needle.as_str()) {
            exact.push(action);
        } else if spec.name.starts_with(&needle)
            || spec.aliases.iter().any(|alias| alias.starts_with(&needle))
        {
            prefix_matches.push(action);
        } else if spec.label.to_lowercase().contains(&needle)
            || spec.description.to_lowercase().contains(&needle)
        {
            other_matches.push(action);
        }
    }

    exact.extend(prefix_matches);
    exact.extend(other_matches);
    exact
}

pub fn execute_system_command(kind: SystemCommandKind) -> io::Result<()> {
    match kind {
        SystemCommandKind::Lock => lock_workstation(),
        SystemCommandKind::Sleep => suspend_system(),
        SystemCommandKind::Restart => run_windows_command("shutdown", &["/r", "/t", "0"]),
        SystemCommandKind::Shutdown => run_windows_command("shutdown", &["/s", "/t", "0"]),
        SystemCommandKind::Settings => open_url("ms-settings:"),
        SystemCommandKind::OpenConfig => {
            let path = crate::config::AppConfig::ensure_config_file()?;
            open_shell_target(path.as_os_str())
        }
        SystemCommandKind::ReloadIndex => Ok(()),
    }
}

#[cfg(target_os = "windows")]
fn lock_workstation() -> io::Result<()> {
    let ok = unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "windows"))]
fn lock_workstation() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "LockWorkStation is only supported on Windows",
    ))
}

#[cfg(target_os = "windows")]
fn suspend_system() -> io::Result<()> {
    let ok = unsafe { windows_sys::Win32::System::Power::SetSuspendState(0, 0, 0) };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "windows"))]
fn suspend_system() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "SetSuspendState is only supported on Windows",
    ))
}

fn run_windows_command(program: &str, args: &[&str]) -> io::Result<()> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn().map(|_| ())
}

pub fn open_url(url: &str) -> io::Result<()> {
    open_shell_target(OsStr::new(url))
}

fn open_shell_target(target: &OsStr) -> io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", ""]).arg(target);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.spawn().map(|_| ())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("xdg-open").arg(target).spawn().map(|_| ())
    }
}

fn parse_web_search(query: &str, custom_web: &[WebSearchEngine]) -> Option<QuickAction> {
    let (prefix, rest) = query.split_once(' ')?;
    let term = rest.trim();
    if term.is_empty() {
        return None;
    }

    let prefix_lower = prefix.to_ascii_lowercase();
    let encoded = percent_encode(term);

    if let Some(custom) = custom_web.iter().find(|e| e.prefix == prefix_lower) {
        let url = format_search_url(&custom.url_template, &encoded);
        return Some(QuickAction::OpenUrl {
            title: format!("Search {}: {term}", custom.label),
            description: "Web Search · Enter to open".to_string(),
            url,
        });
    }

    let (engine, url) = match prefix_lower.as_str() {
        "g" => (
            "Google",
            format!("https://www.google.com/search?q={encoded}"),
        ),
        "gh" => ("GitHub", format!("https://github.com/search?q={encoded}")),
        "yt" => (
            "YouTube",
            format!("https://www.youtube.com/results?search_query={encoded}"),
        ),
        "ddg" => ("DuckDuckGo", format!("https://duckduckgo.com/?q={encoded}")),
        _ => return None,
    };

    Some(QuickAction::OpenUrl {
        title: format!("Search {engine}: {term}"),
        description: "Web Search · Enter to open".to_string(),
        url,
    })
}

fn format_search_url(template: &str, encoded_query: &str) -> String {
    if template.contains("{query}") {
        template.replace("{query}", encoded_query)
    } else if template.contains("%s") {
        template.replace("%s", encoded_query)
    } else {
        format!("{template}{encoded_query}")
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn parse_calculator(query: &str) -> Option<QuickAction> {
    let (expr, explicit) = match query.strip_prefix('=') {
        Some(rest) => (rest.trim(), true),
        None => (query, false),
    };

    if expr.is_empty() {
        return None;
    }

    let has_operator = expr
        .chars()
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '%'));
    if !explicit && !has_operator {
        return None;
    }

    let value = eval_expression(expr)?;
    if !value.is_finite() {
        return None;
    }

    let formatted = format_number(value);
    Some(QuickAction::CopyText {
        title: format!("= {formatted}"),
        description: "Calculator · Enter to copy".to_string(),
        value: formatted,
    })
}

fn format_number(value: f64) -> String {
    if (value - value.round()).abs() < 1e-10 && value.abs() < 1e15 {
        format!("{}", value.round() as i64)
    } else {
        let s = format!("{value:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Option<f64> {
        let mut lhs = self.parse_term()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    lhs += self.parse_term()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    lhs -= self.parse_term()?;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self) -> Option<f64> {
        let mut lhs = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    lhs *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs /= rhs;
                }
                Some(b'%') => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return None;
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Some(lhs)
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let val = self.parse_expr()?;
            if self.peek() != Some(b')') {
                return None;
            }
            self.pos += 1;
            return Some(val);
        }

        self.skip_ws();
        let start = self.pos;
        let mut seen_dot = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                self.pos += 1;
            } else if b == b'.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }

        if self.pos == start {
            return None;
        }

        let slice = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        slice.parse::<f64>().ok()
    }
}

fn eval_expression(input: &str) -> Option<f64> {
    let mut parser = Parser::new(input);
    let result = parser.parse_expr()?;
    parser.skip_ws();
    if parser.pos == parser.bytes.len() {
        Some(result)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_arithmetic_with_precedence_and_parentheses() {
        assert_eq!(eval_expression("2 + 3 * 4"), Some(14.0));
        assert_eq!(eval_expression("(2 + 3) * 4"), Some(20.0));
        assert_eq!(eval_expression("-10 / 4"), Some(-2.5));
        assert_eq!(eval_expression("10 / 0"), None);
    }

    #[test]
    fn resolves_calculator_and_web_commands() {
        assert_eq!(
            resolve_command_with_web("= 12 * 7", &[]),
            Some(QuickAction::CopyText {
                title: "= 84".to_string(),
                description: "Calculator · Enter to copy".to_string(),
                value: "84".to_string(),
            })
        );

        assert_eq!(
            resolve_command_with_web("gh rust egui", &[]),
            Some(QuickAction::OpenUrl {
                title: "Search GitHub: rust egui".to_string(),
                description: "Web Search · Enter to open".to_string(),
                url: "https://github.com/search?q=rust+egui".to_string(),
            })
        );

        assert_eq!(resolve_command_with_web("notepad", &[]), None);
    }

    #[test]
    fn resolves_custom_web_prefixes_and_overrides() {
        let custom = vec![
            WebSearchEngine {
                prefix: "rs".to_string(),
                label: "doc.rust-lang.org".to_string(),
                url_template: "https://doc.rust-lang.org/std/?search={query}".to_string(),
            },
            WebSearchEngine {
                prefix: "g".to_string(),
                label: "Custom Google".to_string(),
                url_template: "https://www.google.com/search?hl=en&q={query}".to_string(),
            },
        ];

        assert_eq!(
            resolve_command_with_web("rs HashMap", &custom),
            Some(QuickAction::OpenUrl {
                title: "Search doc.rust-lang.org: HashMap".to_string(),
                description: "Web Search · Enter to open".to_string(),
                url: "https://doc.rust-lang.org/std/?search=HashMap".to_string(),
            })
        );

        assert_eq!(
            resolve_command_with_web("g rust", &custom),
            Some(QuickAction::OpenUrl {
                title: "Search Custom Google: rust".to_string(),
                description: "Web Search · Enter to open".to_string(),
                url: "https://www.google.com/search?hl=en&q=rust".to_string(),
            })
        );
    }

    #[test]
    fn resolves_system_and_power_commands() {
        assert_eq!(
            resolve_command_with_web(":lock", &[]),
            Some(QuickAction::SystemCommand {
                title: ":lock — Lock Workstation".to_string(),
                description: "System · Lock Windows session".to_string(),
                kind: SystemCommandKind::Lock,
            })
        );

        assert_eq!(
            resolve_command_with_web(":config", &[]),
            Some(QuickAction::SystemCommand {
                title: ":config — Edit Config File".to_string(),
                description: "System · Open %APPDATA%\\replika\\config".to_string(),
                kind: SystemCommandKind::OpenConfig,
            })
        );

        assert_eq!(resolve_system_commands(":").len(), SYSTEM_COMMANDS.len());
        assert_eq!(resolve_system_commands("!sh").len(), 1);
        assert_eq!(resolve_system_commands("!rel").len(), 1);
        assert_eq!(resolve_system_commands("!re").len(), 3);
    }
}
