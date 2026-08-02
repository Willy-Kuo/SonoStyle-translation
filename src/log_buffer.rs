use std::sync::{Arc, Mutex};
use tracing_subscriber::Layer;
use tracing::Subscriber;

/// Maximum number of log entries retained in the ring buffer.
const MAX_LOG_ENTRIES: usize = 200;

/// A single captured log entry.
#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: tracing::Level,
    pub target: String,
    pub message: String,
}

/// Thread-safe ring buffer shared between the tracing layer and UI readers.
#[derive(Clone)]
pub struct LogBuffer {
    inner: Arc<Mutex<Vec<LogEntry>>>,
}

impl LogBuffer {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Vec::with_capacity(MAX_LOG_ENTRIES))),
        }
    }

    /// Return a snapshot of all buffered entries.
    pub fn entries(&self) -> Vec<LogEntry> {
        self.inner.lock().unwrap().clone()
    }

    /// Push a new entry, evicting the oldest if the buffer is full.
    fn push(&self, entry: LogEntry) {
        let mut buf = self.inner.lock().unwrap();
        if buf.len() >= MAX_LOG_ENTRIES {
            buf.remove(0);
        }
        buf.push(entry);
    }
}

/// A `tracing_subscriber::Layer` that writes every event into a [`LogBuffer`].
pub struct BufferLayer {
    buffer: LogBuffer,
}

impl BufferLayer {
    pub fn new(buffer: LogBuffer) -> Self {
        Self { buffer }
    }
}

impl<S: Subscriber> Layer<S> for BufferLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        // Extract the formatted message from the event fields.
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);

        let meta = event.metadata();

        // Use a simple monotonic-style timestamp (HH:MM:SS) derived from
        // system clock so we avoid pulling in the `chrono` crate.
        let now = std::time::SystemTime::now();
        let since_epoch = now
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let total_secs = since_epoch.as_secs();
        // Shift to UTC+8 for local display (matches the project locale).
        let local_secs = total_secs + 8 * 3600;
        let h = (local_secs / 3600) % 24;
        let m = (local_secs % 3600) / 60;
        let s = local_secs % 60;
        let timestamp = format!("{:02}:{:02}:{:02}", h, m, s);

        self.buffer.push(LogEntry {
            timestamp,
            level: *meta.level(),
            target: meta.target().to_string(),
            message: visitor.message,
        });
    }
}

/// Visitor that extracts the `message` field from a tracing event.
#[derive(Default)]
struct MessageVisitor {
    message: String,
}

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{:?}", value);
        } else if self.message.is_empty() {
            // Fallback: if no explicit `message` field, capture the first field.
            self.message = format!("{:?}", value);
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else if self.message.is_empty() {
            self.message = value.to_string();
        }
    }
}
