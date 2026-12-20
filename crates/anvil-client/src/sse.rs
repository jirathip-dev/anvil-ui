//! Bounded Server-Sent Events (SSE) parser and live connection state types for `/api/v1/stream`.

/// Default maximum buffered bytes per line or frame (256 KiB).
pub const DEFAULT_MAX_FRAME_BYTES: usize = 256 * 1024;

/// Connection health of Anvil's live `/api/v1/stream` SSE subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnectionState {
    Off,
    Live,
    Reconnecting,
    Offline,
}

/// Typed update emitted by Anvil's `/api/v1/stream`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamUpdate {
    /// Initial frame sent right after connecting (`event: update`, `data: init`).
    Init,
    /// Server-side mutation occurred (`event: update`, `data: tick`).
    Tick,
    /// Unrecognized SSE event kept for forward-compatibility.
    Unknown { event: String, data: String },
}

/// One decoded SSE frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseFrame {
    pub id: String,
    pub event: String,
    pub data: String,
}

impl SseFrame {
    /// Converts a raw frame into an Anvil [`StreamUpdate`].
    #[must_use]
    pub fn into_update(self) -> StreamUpdate {
        if self.event == "update" {
            if self.data == "init" {
                StreamUpdate::Init
            } else {
                StreamUpdate::Tick
            }
        } else {
            StreamUpdate::Unknown {
                event: self.event,
                data: self.data,
            }
        }
    }
}

/// Incremental, memory-bounded WHATWG SSE parser supporting `\n`, `\r\n`, and bare `\r` line endings.
#[derive(Debug, Clone)]
pub struct SseParser {
    limit: usize,
    buffer: Vec<u8>,
    last_id: String,
    pending_id: Option<String>,
    event: String,
    data: Vec<String>,
    frame_bytes: usize,
    pending_lf: bool,
    skipping_line: bool,
    broken_frame: bool,
}

impl SseParser {
    /// Creates a parser resuming after `last_id` with [`DEFAULT_MAX_FRAME_BYTES`].
    #[must_use]
    pub fn new(last_id: &str) -> Self {
        Self::with_limit(last_id, DEFAULT_MAX_FRAME_BYTES)
    }

    /// Creates a parser with an explicit byte ceiling per line and per frame.
    #[must_use]
    pub fn with_limit(last_id: &str, limit: usize) -> Self {
        Self {
            limit: limit.max(16),
            buffer: Vec::new(),
            last_id: last_id.to_owned(),
            pending_id: None,
            event: String::new(),
            data: Vec::new(),
            frame_bytes: 0,
            pending_lf: false,
            skipping_line: false,
            broken_frame: false,
        }
    }

    /// Current last event ID seen on the stream (empty string when unset or reset via `id:`).
    #[must_use]
    pub fn last_id(&self) -> &str {
        &self.last_id
    }

    /// Feeds raw bytes from the HTTP response body, returning every completed frame in order.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<SseFrame> {
        let mut frames = Vec::new();
        for &byte in chunk {
            if self.pending_lf {
                self.pending_lf = false;
                if byte == b'\n' {
                    continue;
                }
            }
            if byte == b'\n' || byte == b'\r' {
                if byte == b'\r' {
                    self.pending_lf = true;
                }
                if self.skipping_line {
                    self.skipping_line = false;
                    self.buffer.clear();
                } else {
                    let line = String::from_utf8_lossy(&self.buffer).into_owned();
                    self.buffer.clear();
                    if let Some(frame) = self.process_line(&line) {
                        frames.push(frame);
                    }
                }
                continue;
            }
            if self.skipping_line {
                continue;
            }
            if self.buffer.len() >= self.limit {
                self.buffer.clear();
                self.skipping_line = true;
                self.broken_frame = true;
            } else {
                self.buffer.push(byte);
            }
        }
        frames
    }

    fn process_line(&mut self, line: &str) -> Option<SseFrame> {
        if line.is_empty() {
            let event = std::mem::take(&mut self.event);
            let data = std::mem::take(&mut self.data);
            let pending_id = self.pending_id.take();
            self.frame_bytes = 0;
            if std::mem::take(&mut self.broken_frame) {
                return None;
            }
            if let Some(id) = pending_id {
                self.last_id = id;
            }
            if data.is_empty() {
                return None;
            }
            let event = if event.is_empty() {
                "message".to_owned()
            } else {
                event
            };
            return Some(SseFrame {
                id: self.last_id.clone(),
                event,
                data: data.join("\n"),
            });
        }
        if self.broken_frame || line.starts_with(':') {
            return None;
        }
        let (field, raw_value) = line.split_once(':').unwrap_or((line, ""));
        let value = raw_value.strip_prefix(' ').unwrap_or(raw_value);
        // Count at least 1 byte per line (value + delimiter) so empty `data:` floods stay bounded.
        self.frame_bytes = self
            .frame_bytes
            .saturating_add(value.len().saturating_add(1));
        if self.frame_bytes > self.limit {
            self.broken_frame = true;
            self.data.clear();
            self.pending_id = None;
            return None;
        }
        match field {
            "id" if !value.contains('\0') => self.pending_id = Some(value.to_owned()),
            "event" => value.clone_into(&mut self.event),
            "data" => self.data.push(value.to_owned()),
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_split_chunks_crlf_comments_and_updates() {
        let mut parser = SseParser::new("");
        assert_eq!(parser.feed(b": ping\r\n\r\nevent: upd"), Vec::new());
        let frames = parser.feed(b"ate\r\ndata: init\r\n\r\nid: 9\nevent: update\ndata: tick\n\n");
        let updates: Vec<StreamUpdate> = frames.into_iter().map(SseFrame::into_update).collect();
        assert_eq!(updates, vec![StreamUpdate::Init, StreamUpdate::Tick]);
        assert_eq!(parser.last_id(), "9");
    }

    #[test]
    fn handles_bare_cr_and_split_crlf_cleanly() {
        let mut parser = SseParser::new("");
        let frames = parser.feed(b"event: update\rdata: tick\r\r");
        assert_eq!(frames.len(), 1);
        assert_eq!(parser.feed(b"data: one\r"), Vec::new());
        let frames = parser.feed(b"\ndata: two\r\n\r\n");
        assert_eq!(frames.first().map(|f| f.data.as_str()), Some("one\ntwo"));
    }

    #[test]
    fn drops_overlong_lines_and_frames_without_losing_following_frames() {
        let mut parser = SseParser::with_limit("", 16);
        assert_eq!(parser.feed(b"event: update\ndata: "), Vec::new());
        for _ in 0..20 {
            assert_eq!(parser.feed(&[b'x'; 32]), Vec::new());
            assert!(parser.buffer.len() <= 16);
        }
        let frames = parser.feed(b"\n\nevent: update\ndata: tick\n\n");
        assert_eq!(frames.len(), 1);
        assert_eq!(
            frames
                .into_iter()
                .map(SseFrame::into_update)
                .collect::<Vec<_>>(),
            vec![StreamUpdate::Tick]
        );
    }

    #[test]
    fn empty_data_line_flood_respects_frame_byte_cap() {
        let mut parser = SseParser::with_limit("", 16);
        for _ in 0..10_000 {
            assert_eq!(parser.feed(b"data:\n"), Vec::new());
            assert!(parser.data.len() <= 16);
        }
        assert_eq!(parser.feed(b"\n"), Vec::new());
        let frames = parser.feed(b"event: update\ndata: tick\n\n");
        assert_eq!(frames.len(), 1);
        assert_eq!(frames.first().map(|f| f.data.as_str()), Some("tick"));
    }

    #[test]
    fn empty_id_resets_last_id_and_broken_frame_does_not_overwrite_it() {
        let mut parser = SseParser::with_limit("initial", 16);
        assert_eq!(parser.feed(b"id: 42\n\n"), Vec::new());
        assert_eq!(parser.last_id(), "42");

        // Oversized broken frame must not clobber last_id.
        assert_eq!(
            parser.feed(b"id: 99\ndata: 0123456789abcdef0123\n\n"),
            Vec::new()
        );
        assert_eq!(parser.last_id(), "42");

        // Empty `id:` resets last_id per WHATWG SSE spec.
        let frames = parser.feed(b"id:\ndata: ok\n\n");
        assert_eq!(parser.last_id(), "");
        assert_eq!(frames.first().map(|f| f.id.as_str()), Some(""));
    }

    #[test]
    fn drops_frames_with_event_but_no_data_without_leaking_event_type() {
        let mut parser = SseParser::new("");
        let frames = parser.feed(b"id: 42\nevent: update\n\ndata: hello\n\n");
        assert_eq!(parser.last_id(), "42");
        assert_eq!(
            frames,
            vec![SseFrame {
                id: "42".into(),
                event: "message".into(),
                data: "hello".into(),
            }]
        );
    }

    #[test]
    fn delivers_frame_with_explicit_empty_data_field() {
        let mut parser = SseParser::new("");
        let frames = parser.feed(b"event: ping\ndata:\n\n");
        assert_eq!(
            frames,
            vec![SseFrame {
                id: String::new(),
                event: "ping".into(),
                data: String::new(),
            }]
        );
    }
}
