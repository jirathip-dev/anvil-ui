use super::{AppState, replace_if_changed};
use crate::models::Capabilities;
use crate::sse::ConnectionState;

pub(super) fn connection_changed(s: &mut AppState, next: ConnectionState) -> bool {
    let before = s.stream_refresh;
    s.stream_refresh.on_state(next);
    replace_if_changed(&mut s.connection, next) || s.stream_refresh != before
}

pub(super) fn capabilities_detected(s: &mut AppState, found: Capabilities) -> bool {
    let next = found.or_known(&s.capabilities);
    let newly_known =
        next.is_settled() && replace_if_changed(&mut s.known_capabilities, Some(next.clone()));
    replace_if_changed(&mut s.capabilities, next) || newly_known
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Action, AnvilStore};

    #[test]
    fn subscribers_hear_every_state_change_and_no_repeat() {
        use ConnectionState::{Live, Off, Offline, Reconnecting};
        let config = crate::ClientConfig::new("http://127.0.0.1:1");
        let store = AnvilStore::new(crate::AnvilClient::new(config).unwrap());
        let mut revisions = store.subscribe();
        let mut changes = |action: Action| {
            let before = store.snapshot();
            let _ = store.dispatch(action);
            let after = store.snapshot();
            let heard = revisions.has_changed().unwrap();
            let _ = revisions.borrow_and_update();
            let changed = AppState {
                revision: before.revision,
                ..after.clone()
            } != before;
            assert_eq!(heard, changed);
            assert_eq!(after.revision, before.revision + u64::from(changed));
            changed
        };

        for (state, changed) in [
            (Off, false),
            (Reconnecting, true),
            (Reconnecting, true),
            (Reconnecting, false),
            (Live, true),
            (Live, false),
            (Offline, true),
            (Offline, false),
        ] {
            assert_eq!(
                changes(Action::ConnectionChanged(state)),
                changed,
                "{state:?}"
            );
        }
        let detected = || Action::CapabilitiesDetected(Capabilities::default());
        assert!(changes(detected()));
        assert!(!changes(detected()));
    }
}
