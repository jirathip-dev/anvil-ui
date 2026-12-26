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
    Init,
    Tick,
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

/// Exponential reconnect backoff tracker (milliseconds) shared by SSE transports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconnectBackoff {
    base: u64,
    max: u64,
    current: u64,
}

impl ReconnectBackoff {
    /// Creates a backoff starting at `base_ms` (minimum 50ms) and capping at `max_ms`.
    #[must_use]
    pub fn new(base_ms: u64, max_ms: u64) -> Self {
        let base = base_ms.max(50);
        let max = max_ms.max(base);
        Self {
            base,
            max,
            current: base,
        }
    }

    /// Returns the next delay in milliseconds and doubles the internal delay up to `max_ms`.
    pub fn next_delay_ms(&mut self) -> u64 {
        let delay = self.current;
        self.current = self.current.saturating_mul(2).min(self.max);
        delay
    }

    /// Resets the delay back to `base_ms` after a successful live connection.
    pub const fn reset(&mut self) {
        self.current = self.base;
    }
}

#[derive(Debug, Default)]
pub(crate) struct StateReporter {
    current: Option<ConnectionState>,
    was_live: bool,
}

impl StateReporter {
    pub(crate) const fn start_attempt(&mut self) {
        self.was_live = false;
    }

    pub(crate) const fn was_live(&self) -> bool {
        self.was_live
    }

    pub(crate) fn report(
        &mut self,
        on_state: &mut impl FnMut(ConnectionState),
        next: ConnectionState,
    ) {
        self.was_live |= next == ConnectionState::Live;
        if !self.was_live || self.current != Some(next) {
            self.current = Some(next);
            on_state(next);
        }
    }
}

/// Tracks SSE lifecycle transitions to decide when an incoming [`StreamUpdate`] should trigger a UI data refresh.  - The initial `StreamUpdate::Init` on a healthy first connection does not need a redundant refresh because views have just fetched fresh data. - Every `StreamUpdate::Tick` refreshes data. - Any `StreamUpdate::Init` after a disconnect (`Offline`, a second `Reconnecting`, or a subsequent `Init` after already connecting) refreshes data so mutations missed during the outage are never left stale.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamRefreshTracker {
    connecting: bool,
    connected_once: bool,
    saw_disconnect: bool,
}

impl StreamRefreshTracker {
    /// Records an SSE connection-state transition.
    pub const fn on_state(&mut self, state: ConnectionState) {
        match state {
            ConnectionState::Offline => self.saw_disconnect = true,
            ConnectionState::Reconnecting => {
                self.saw_disconnect |= self.connecting || self.connected_once;
                self.connecting = true;
            }
            ConnectionState::Live | ConnectionState::Off => {}
        }
    }

    /// Returns `true` when the UI should refresh active queries for `update`.
    pub fn should_refresh(&mut self, update: &StreamUpdate) -> bool {
        match update {
            StreamUpdate::Tick => {
                self.connected_once = true;
                self.saw_disconnect = false;
                true
            }
            StreamUpdate::Init => {
                let refresh = self.connected_once || self.saw_disconnect;
                self.connected_once = true;
                self.saw_disconnect = false;
                refresh
            }
            StreamUpdate::Unknown { .. } => false,
        }
    }
}

/// Default idle pause delay (in minutes) when a browser tab is hidden (`0` = never pause).
pub const DEFAULT_IDLE_PAUSE_MINS: u64 = 5;

/// Maximum configurable hidden-tab idle pause delay in minutes (24 hours).
pub const MAX_IDLE_PAUSE_MINS: u64 = 1_440;

/// Clamps hidden-tab idle pause minutes to `0..=1440` (`0` disables idle pausing).
#[must_use]
pub fn clamp_idle_pause_mins(mins: u64) -> u64 {
    mins.min(MAX_IDLE_PAUSE_MINS)
}

/// Converts a hidden-tab idle pause preference in minutes into a timer delay in milliseconds, or `None` when set to `0` (stay connected while hidden).
#[must_use]
pub fn idle_pause_delay_ms(mins: u64) -> Option<u64> {
    let clamped = clamp_idle_pause_mins(mins);
    (clamped > 0).then(|| clamped.saturating_mul(60_000))
}

/// Action to take on the live SSE connection when tab visibility changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisibilityStreamAction {
    KeepAlive,
    SchedulePause { delay_ms: u64 },
    Resume,
}

/// Computes the SSE lifecycle action for a visibility transition given whether the tab is `hidden`, whether the stream is currently `paused`, and the user's `idle_pause_mins` setting.
#[must_use]
pub fn visibility_stream_action(
    hidden: bool,
    paused: bool,
    idle_pause_mins: u64,
) -> VisibilityStreamAction {
    if hidden {
        if paused {
            VisibilityStreamAction::KeepAlive
        } else if let Some(delay_ms) = idle_pause_delay_ms(idle_pause_mins) {
            VisibilityStreamAction::SchedulePause { delay_ms }
        } else {
            VisibilityStreamAction::KeepAlive
        }
    } else if paused {
        VisibilityStreamAction::Resume
    } else {
        VisibilityStreamAction::KeepAlive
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

        assert_eq!(
            parser.feed(b"id: 99\ndata: 0123456789abcdef0123\n\n"),
            Vec::new()
        );
        assert_eq!(parser.last_id(), "42");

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

    #[test]
    fn reconnect_backoff_doubles_caps_and_resets() {
        let mut backoff = ReconnectBackoff::new(1_000, 5_000);
        assert_eq!(backoff.next_delay_ms(), 1_000);
        assert_eq!(backoff.next_delay_ms(), 2_000);
        assert_eq!(backoff.next_delay_ms(), 4_000);
        assert_eq!(backoff.next_delay_ms(), 5_000);
        assert_eq!(backoff.next_delay_ms(), 5_000);
        backoff.reset();
        assert_eq!(backoff.next_delay_ms(), 1_000);
    }

    #[test]
    fn stream_refresh_tracker_refreshes_after_reconnect_and_outage() {
        let mut tracker = StreamRefreshTracker::default();
        tracker.on_state(ConnectionState::Reconnecting);
        tracker.on_state(ConnectionState::Live);
        assert!(!tracker.should_refresh(&StreamUpdate::Init));
        assert!(tracker.should_refresh(&StreamUpdate::Tick));

        tracker.on_state(ConnectionState::Reconnecting);
        tracker.on_state(ConnectionState::Live);
        assert!(tracker.should_refresh(&StreamUpdate::Init));

        tracker.on_state(ConnectionState::Offline);
        tracker.on_state(ConnectionState::Reconnecting);
        tracker.on_state(ConnectionState::Live);
        assert!(tracker.should_refresh(&StreamUpdate::Init));

        let mut cold_outage = StreamRefreshTracker::default();
        cold_outage.on_state(ConnectionState::Reconnecting);
        cold_outage.on_state(ConnectionState::Offline);
        cold_outage.on_state(ConnectionState::Live);
        assert!(cold_outage.should_refresh(&StreamUpdate::Init));

        let mut refused_start = StreamRefreshTracker::default();
        refused_start.on_state(ConnectionState::Reconnecting);
        refused_start.on_state(ConnectionState::Reconnecting);
        refused_start.on_state(ConnectionState::Live);
        assert!(refused_start.should_refresh(&StreamUpdate::Init));
    }

    #[test]
    fn every_failure_before_the_stream_is_up_reaches_the_tracker() {
        use ConnectionState::{Live, Reconnecting};
        let refreshes_after = |states: &[ConnectionState]| {
            let mut tracker = StreamRefreshTracker::default();
            let mut transport = StateReporter::default();
            let mut seen = Vec::new();
            transport.start_attempt();
            for state in states {
                transport.report(
                    &mut |next| {
                        seen.push(next);
                        tracker.on_state(next);
                    },
                    *state,
                );
            }
            (seen, tracker.should_refresh(&StreamUpdate::Init))
        };
        assert_eq!(
            refreshes_after(&[Reconnecting, Live, Live]),
            (vec![Reconnecting, Live], false)
        );
        assert_eq!(
            refreshes_after(&[Reconnecting, Reconnecting, Live]),
            (vec![Reconnecting, Reconnecting, Live], true)
        );
        assert_eq!(
            refreshes_after(&[Reconnecting, Live, Reconnecting, Reconnecting, Live]),
            (vec![Reconnecting, Live, Reconnecting, Live], true)
        );
    }

    #[test]
    fn visibility_stream_policy_honors_configurable_idle_timeout_and_zero_never_pauses() {
        assert_eq!(idle_pause_delay_ms(0), None);
        assert_eq!(idle_pause_delay_ms(5), Some(300_000));
        assert_eq!(
            idle_pause_delay_ms(9_999),
            Some(MAX_IDLE_PAUSE_MINS * 60_000)
        );

        assert_eq!(
            visibility_stream_action(true, false, 0),
            VisibilityStreamAction::KeepAlive
        );
        assert_eq!(
            visibility_stream_action(true, false, 5),
            VisibilityStreamAction::SchedulePause { delay_ms: 300_000 }
        );
        assert_eq!(
            visibility_stream_action(false, false, 5),
            VisibilityStreamAction::KeepAlive
        );
        assert_eq!(
            visibility_stream_action(false, true, 5),
            VisibilityStreamAction::Resume
        );
    }
}
