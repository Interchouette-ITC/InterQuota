use std::{
    collections::VecDeque,
    fmt::Write,
    sync::{Arc, Mutex},
};

use jiff::Timestamp;
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context, prelude::*};

const CAPACITY: usize = 3_000;
const MAX_TEXT: usize = 2_048;
const MAX_FIELDS: usize = 8;
const MAX_FIELD_TEXT: usize = 256;

/// One captured diagnostic log entry.
pub struct Entry {
    pub sequence: u64,
    pub timestamp: Timestamp,
    pub level: Level,
    pub target: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub source: Option<(String, u32)>,
}

impl Entry {
    /// An empty `levels` shows every event; Debug also shows Trace.
    pub fn matches(&self, levels: &[Level], query: &str) -> bool {
        (levels.is_empty()
            || levels.iter().any(|&level| {
                level == self.level || (level == Level::DEBUG && self.level == Level::TRACE)
            }))
            && (query.is_empty()
                || [
                    self.message.as_str(),
                    self.target.as_str(),
                    self.level.as_str(),
                ]
                .into_iter()
                .chain(
                    self.fields
                        .iter()
                        .flat_map(|(key, value)| [key.as_str(), value.as_str()]),
                )
                .any(|value| value.to_lowercase().contains(query)))
    }

    pub fn details(&self) -> String {
        let local = self
            .timestamp
            .to_zoned_datetime(jiff::tz::TimeZone::system());
        self.details_with_timestamp(local.strftime("%Y-%m-%d %H:%M:%S%.6f %:z"))
    }

    pub fn details_with_timestamp(&self, timestamp: impl std::fmt::Display) -> String {
        let mut lines = vec![format!(
            "{timestamp}  {}  {}  #{}",
            self.level, self.target, self.sequence
        )];
        if !self.message.is_empty() {
            lines.push(self.message.clone());
        }
        lines.extend(
            self.fields
                .iter()
                .map(|(key, value)| format!("{key}: {value}")),
        );
        if let Some((file, line)) = &self.source {
            lines.push(format!("Source: {file}:{line}"));
        }
        lines.join("\n")
    }
}

struct History {
    revision: u64,
    evicted: u64,
    entries: VecDeque<Arc<Entry>>,
}

impl History {
    fn push(&mut self, mut entry: Entry) {
        self.revision += 1;
        entry.sequence = self.revision;
        if self.entries.len() >= CAPACITY {
            self.entries.pop_front();
            self.evicted += 1;
        }
        self.entries.push_back(Arc::new(entry));
    }
}

static HISTORY: Mutex<History> = Mutex::new(History {
    revision: 0,
    evicted: 0,
    entries: VecDeque::new(),
});

/// Returns a snapshot of recent diagnostic entries.
pub fn snapshot(after: u64) -> Option<(u64, u64, Vec<Arc<Entry>>)> {
    let history = HISTORY.lock().expect("diagnostics history");
    (history.revision != after).then(|| {
        (
            history.revision,
            history.evicted,
            history.entries.iter().cloned().collect(),
        )
    })
}

/// Clears the in-memory diagnostic buffer.
pub fn clear() {
    let mut history = HISTORY.lock().expect("diagnostics history");
    history.revision += 1;
    history.evicted = 0;
    history.entries.clear();
}

fn app_target(target: &str) -> bool {
    ["interquota_ui", "interquota_core"]
        .into_iter()
        .any(|prefix| {
            target
                .strip_prefix(prefix)
                .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with("::"))
        })
}

fn captures(level: Level, target: &str) -> bool {
    level <= Level::WARN || app_target(target)
}

const SECRET_PREFIXES: [&str; 8] = [
    "sk-",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "github_pat_",
    "xoxb-",
    "eyj",
];

fn sensitive_key(key: &str) -> bool {
    let key = key
        .trim_matches(|ch: char| !ch.is_alphanumeric())
        .to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "api-key",
        "cookie",
        "authorization",
        "credential",
        "credentials",
    ]
    .iter()
    .any(|marker| key.ends_with(marker))
        || [
            "code",
            "device_code",
            "user_code",
            "auth_code",
            "authorization_code",
        ]
        .contains(&key.as_str())
}

fn redact_url(word: &str) -> String {
    let Some(scheme) = word.find("://") else {
        return word.to_owned();
    };
    let rest = &word[scheme + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let mut url = word[..scheme + 3].to_owned();
    match rest[..authority_end].rfind('@') {
        Some(at) => {
            url.push_str("[redacted]@");
            url.push_str(&rest[at + 1..authority_end]);
        }
        None => url.push_str(&rest[..authority_end]),
    }
    let tail = &rest[authority_end..];
    match tail.find(['?', '#']) {
        Some(query) => {
            url.push_str(&tail[..query]);
            url.push_str("?[redacted]");
        }
        None => url.push_str(tail),
    }
    url
}

/// Redacts secret values while keeping the surrounding diagnostic text readable.
fn redact(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut secret_next = false;
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let space = &piece[word.len()..];
        let lower = word.to_ascii_lowercase();
        let bare = lower.trim_start_matches(|ch: char| !ch.is_alphanumeric());
        if word.is_empty() {
        } else if secret_next && matches!(bare, "bearer" | "basic" | "token") {
            output.push_str(word);
        } else if secret_next {
            output.push_str("[redacted]");
            secret_next = false;
        } else if matches!(bare, "bearer" | "basic") {
            output.push_str(word);
            secret_next = true;
        } else if word.contains("://") {
            output.push_str(&redact_url(word));
        } else if SECRET_PREFIXES
            .iter()
            .any(|prefix| bare.starts_with(prefix) && bare.len() >= 16)
        {
            output.push_str("[redacted]");
        } else if let Some(split) = word.find(['=', ':'])
            && sensitive_key(&word[..split])
        {
            output.push_str(&word[..=split]);
            if word[split + 1..]
                .trim_matches(|ch: char| !ch.is_alphanumeric())
                .is_empty()
            {
                secret_next = true;
            } else {
                output.push_str("[redacted]");
            }
        } else {
            output.push_str(word);
        }
        output.push_str(space);
    }
    output
}

fn bounded(text: &str, max: usize) -> String {
    let truncated = text.len() > max;
    let text = &text[..text.floor_char_boundary(max)];
    let mut safe: String = text
        .chars()
        .map(|ch| {
            if ch.is_control() && ch != '\n' {
                ' '
            } else {
                ch
            }
        })
        .collect();
    if truncated {
        safe.push_str("...");
    }
    safe
}

fn sanitize(text: &str) -> String {
    bounded(&redact(text), MAX_TEXT)
}

fn new_entry(level: Level, target: &str, file: Option<&str>, line: Option<u32>) -> Entry {
    Entry {
        sequence: 0,
        timestamp: Timestamp::now(),
        level,
        target: bounded(target, MAX_FIELD_TEXT),
        message: String::new(),
        fields: Vec::new(),
        source: file
            .zip(line)
            .map(|(file, line)| (bounded(file, MAX_FIELD_TEXT), line)),
    }
}

impl Visit for Entry {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.record_str(field, &format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = sanitize(value);
        } else if self.fields.len() < MAX_FIELDS {
            let value = if sensitive_key(field.name()) {
                "[redacted]".to_owned()
            } else {
                bounded(&redact(value), MAX_FIELD_TEXT)
            };
            self.fields
                .push((bounded(field.name(), MAX_FIELD_TEXT), value));
        }
    }
}

fn record(entry: Entry) {
    if entry.level <= Level::WARN {
        let fields = entry
            .fields
            .iter()
            .fold(String::new(), |mut output, (key, value)| {
                let _ = write!(output, " {key}={value}");
                output
            });
        eprintln!(
            "{} {}: {}{fields}",
            entry.level, entry.target, entry.message
        );
    }
    HISTORY.lock().expect("diagnostics history").push(entry);
}

struct Sink;

impl<S: Subscriber> Layer<S> for Sink {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let meta = event.metadata();
        if captures(*meta.level(), meta.target()) {
            let mut entry = new_entry(*meta.level(), meta.target(), meta.file(), meta.line());
            event.record(&mut entry);
            record(entry);
        }
    }
}

impl log::Log for Sink {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        captures(level(metadata.level()), metadata.target())
    }

    fn log(&self, event: &log::Record<'_>) {
        if !log::Log::enabled(self, event.metadata()) {
            return;
        }
        let message = event.args().to_string();
        let level = level(event.level());
        let mut entry = new_entry(level, event.target(), event.file(), event.line());
        entry.message = sanitize(&message);
        record(entry);
        #[cfg(target_os = "linux")]
        if level == Level::ERROR {
            crate::renderer::backend_error(event.target(), &message);
        }
    }

    fn flush(&self) {}
}

const fn level(level: log::Level) -> Level {
    match level {
        log::Level::Error => Level::ERROR,
        log::Level::Warn => Level::WARN,
        log::Level::Info => Level::INFO,
        log::Level::Debug => Level::DEBUG,
        log::Level::Trace => Level::TRACE,
    }
}

/// Installs the diagnostics tracing layer.
pub fn init() -> Result<(), Box<dyn std::error::Error>> {
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(Sink))?;
    log::set_logger(&Sink)?;
    log::set_max_level(log::LevelFilter::Trace);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(mut history) = HISTORY.try_lock() {
            let location = info.location();
            let mut entry = new_entry(
                Level::ERROR,
                "interquota_ui::panic",
                location.map(std::panic::Location::file),
                location.map(std::panic::Location::line),
            );
            let payload = info.payload();
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("Rust panic");
            entry.message = sanitize(message);
            history.push(entry);
        }
        previous(info);
    }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_app_trace_and_dependency_warnings_but_not_dependency_info() {
        assert!(captures(Level::TRACE, "interquota_core::usage"));
        assert!(!captures(Level::TRACE, "interquota_core_extra"));
        assert!(captures(Level::WARN, "wgpu_core"));
        assert!(!captures(Level::INFO, "wgpu_core"));
    }

    #[test]
    fn tracing_and_facade_events_share_one_history() {
        init().unwrap();
        tracing::trace!(target: "interquota_ui::test", provider = "codex", "tracing event");
        log::info!(target: "dependency", "filtered");
        log::warn!(target: "dependency", "facade event");
        let (_, _, rows) = snapshot(0).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0].fields,
            [("provider".to_owned(), "codex".to_owned())]
        );
        assert_eq!(rows[1].target, "dependency");
        assert_eq!(rows[1].message, "facade event");
    }

    #[test]
    fn evicts_oldest_and_keeps_sequence_order() {
        let mut history = History {
            revision: 0,
            evicted: 0,
            entries: VecDeque::new(),
        };
        for _ in 0..=CAPACITY {
            history.push(new_entry(Level::INFO, "interquota_ui", None, None));
        }
        assert_eq!(history.evicted, 1);
        assert_eq!(history.entries.len(), CAPACITY);
        assert_eq!(history.entries.front().unwrap().sequence, 2);
        assert_eq!(history.entries.back().unwrap().sequence, history.revision);
    }

    #[test]
    fn redacts_sensitive_text_before_search_and_copy() {
        let mut entry = new_entry(Level::ERROR, "interquota_ui", None, None);
        entry.message = sanitize("failed at https://localhost/?code=private-value");
        entry
            .fields
            .push(("provider".to_owned(), "Codex".to_owned()));
        assert!(!entry.details().contains("private-value"));
        assert!(entry.matches(&[Level::WARN, Level::ERROR], "codex"));
        assert!(!entry.matches(&[Level::WARN], "codex"));
        assert!(!entry.matches(&[], "private-value"));
        let trace = new_entry(Level::TRACE, "interquota_ui", None, None);
        assert!(trace.matches(&[Level::DEBUG], ""));
        assert_eq!(sanitize(&"é".repeat(MAX_TEXT)).len(), MAX_TEXT + 3);
    }

    #[test]
    fn redacts_only_secret_values() {
        assert_eq!(
            redact("GET https://user:pw@api.example.com/v1/usage?key=abc failed"),
            "GET https://[redacted]@api.example.com/v1/usage?[redacted] failed"
        );
        assert_eq!(
            redact("Authorization: Bearer abc.def access_token=xyz \"password\": \"hunter2\""),
            "Authorization: Bearer [redacted] access_token=[redacted] \"password\": [redacted]"
        );
        assert_eq!(
            redact("task-runner exited with code 1 and status_code=500"),
            "task-runner exited with code 1 and status_code=500"
        );
        assert_eq!(redact("key sk-0123456789abcdef"), "key [redacted]");
    }
}
