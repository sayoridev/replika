use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const MAX_LOG_ENTRIES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Info => "INF",
            Self::Warn => "WRN",
            Self::Error => "ERR",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: LogLevel,
    pub target: &'static str,
    pub message: String,
}

#[derive(Debug)]
pub struct LogBuffer {
    entries: VecDeque<LogEntry>,
    capacity: usize,
    revision: u64,
}

impl LogBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: VecDeque::with_capacity(capacity),
            capacity: capacity.max(1),
            revision: 0,
        }
    }

    pub fn push(&mut self, entry: LogEntry) {
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn snapshot(&self) -> (u64, Vec<LogEntry>) {
        (self.revision, self.entries.iter().cloned().collect())
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

fn global_store() -> &'static Mutex<LogBuffer> {
    static STORE: OnceLock<Mutex<LogBuffer>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(LogBuffer::new(MAX_LOG_ENTRIES)))
}

fn lock_store() -> MutexGuard<'static, LogBuffer> {
    match global_store().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn current_local_timestamp() -> String {
    let st = unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        st
    };
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
    )
}

fn record(level: LogLevel, target: &'static str, message: impl Into<String>) {
    let entry = LogEntry {
        timestamp: current_local_timestamp(),
        level,
        target,
        message: message.into(),
    };
    lock_store().push(entry);
}

pub fn info(target: &'static str, message: impl Into<String>) {
    record(LogLevel::Info, target, message);
}

pub fn warn(target: &'static str, message: impl Into<String>) {
    record(LogLevel::Warn, target, message);
}

pub fn error(target: &'static str, message: impl Into<String>) {
    record(LogLevel::Error, target, message);
}

pub fn revision() -> u64 {
    lock_store().revision()
}

pub fn snapshot() -> (u64, Vec<LogEntry>) {
    lock_store().snapshot()
}

pub fn clear() {
    lock_store().clear();
}

pub fn format_entries(entries: &[&LogEntry]) -> String {
    entries
        .iter()
        .map(|entry| {
            format!(
                "[{}] [{}] [{}] {}",
                entry.timestamp,
                entry.level.tag(),
                entry.target,
                entry.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(level: LogLevel, msg: &str) -> LogEntry {
        LogEntry {
            timestamp: "12:34:56.789".to_string(),
            level,
            target: "SYS",
            message: msg.to_string(),
        }
    }

    #[test]
    fn ring_buffer_evicts_oldest_when_full() {
        let mut buf = LogBuffer::new(2);
        buf.push(sample_entry(LogLevel::Info, "first"));
        buf.push(sample_entry(LogLevel::Warn, "second"));
        buf.push(sample_entry(LogLevel::Error, "third"));

        let (rev, items) = buf.snapshot();
        assert_eq!(rev, 3);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].message, "second");
        assert_eq!(items[1].message, "third");
    }

    #[test]
    fn clear_empties_buffer_and_advances_revision() {
        let mut buf = LogBuffer::new(4);
        buf.push(sample_entry(LogLevel::Info, "boot"));
        let rev_before = buf.revision();

        buf.clear();
        let (rev_after, items) = buf.snapshot();
        assert!(items.is_empty());
        assert_eq!(rev_after, rev_before + 1);
    }

    #[test]
    fn format_entries_outputs_aligned_lines() {
        let a = sample_entry(LogLevel::Info, "started");
        let b = sample_entry(LogLevel::Error, "boom");
        let formatted = format_entries(&[&a, &b]);

        assert_eq!(
            formatted,
            "[12:34:56.789] [INF] [SYS] started\n[12:34:56.789] [ERR] [SYS] boom"
        );
    }
}
