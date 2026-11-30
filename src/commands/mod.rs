use std::io;
use std::process::Command;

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
}

impl QuickAction {
    pub fn title(&self) -> &str {
        match self {
            Self::CopyText { title, .. } | Self::OpenUrl { title, .. } => title,
        }
    }

    pub fn description(&self) -> &str {
        match self {
            Self::CopyText { description, .. } | Self::OpenUrl { description, .. } => description,
        }
    }
}

pub fn resolve_command(query: &str) -> Option<QuickAction> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(action) = parse_web_search(trimmed) {
        return Some(action);
    }

    parse_calculator(trimmed)
}

pub fn open_url(url: &str) -> io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("xdg-open").arg(url).spawn().map(|_| ())
    }
}

fn parse_web_search(query: &str) -> Option<QuickAction> {
    let (prefix, rest) = query.split_once(' ')?;
    let term = rest.trim();
    if term.is_empty() {
        return None;
    }

    let encoded = percent_encode(term);
    let (engine, url) = match prefix.to_lowercase().as_str() {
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
            resolve_command("= 12 * 7"),
            Some(QuickAction::CopyText {
                title: "= 84".to_string(),
                description: "Calculator · Enter to copy".to_string(),
                value: "84".to_string(),
            })
        );

        assert_eq!(
            resolve_command("gh rust egui"),
            Some(QuickAction::OpenUrl {
                title: "Search GitHub: rust egui".to_string(),
                description: "Web Search · Enter to open".to_string(),
                url: "https://github.com/search?q=rust+egui".to_string(),
            })
        );

        assert_eq!(resolve_command("notepad"), None);
    }
}
