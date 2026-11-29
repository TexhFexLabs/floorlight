//! The sans-io half of the browser's hub link (P3.3.2): what goes over the WebSocket and
//! what the UI is told when it opens, fails or closes. The `web_sys` glue (`transport`)
//! only moves bytes and timers.
//!
//! Like the native client role, the link greets the hub itself on every connect; the
//! UI's own `Hello` is only remembered. Reconnects use the HA backoff
//! (1 s → 30 s ± 20 %).

use floorlight_core::{SendError, ServerEnd};
use floorlight_ha::backoff::Backoff;
use floorlight_protocol::{
    ClientMsg, ConnectionState, DecodeError, PROTOCOL_VERSION, ServerMsg, decode, encode,
};

/// Without any frame from the hub for this long (it sends a `Heartbeat` every 10 s),
/// the link counts as dead and reconnects (review I6).
pub const STALE_MS: f64 = 25_000.0;

pub struct HubBridge {
    backoff: Backoff,
    open: bool,
    attempt: u32,
    /// When the last frame (or the open) happened, in ms of the page clock.
    last_frame_ms: f64,
}

/// What to do after the socket closed.
#[derive(Clone, Debug, PartialEq)]
pub struct Retry {
    /// Tell the UI (greys the controls out).
    pub to_ui: ServerMsg,
    pub delay_ms: u64,
}

impl HubBridge {
    pub fn new(seed: u64) -> Self {
        Self {
            backoff: Backoff::new(seed),
            open: false,
            attempt: 0,
            last_frame_ms: 0.0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// A connection attempt starts: the UI shows "connecting".
    pub fn connecting(&self) -> ServerMsg {
        ServerMsg::ConnectionState(ConnectionState::Connecting)
    }

    /// The socket opened: greet the hub (the hub answers with `Hello`, `Welcome`, the
    /// house and a snapshot).
    pub fn opened(&mut self, now_ms: f64) -> Vec<u8> {
        self.open = true;
        self.last_frame_ms = now_ms;
        encode(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
    }

    /// A binary frame from the hub. A first message after a connect resets the backoff.
    pub fn frame(&mut self, bytes: &[u8], now_ms: f64) -> Result<ServerMsg, DecodeError> {
        let msg = decode::<ServerMsg>(bytes)?;
        self.last_frame_ms = now_ms;
        if self.attempt > 0 {
            self.attempt = 0;
            self.backoff.reset();
        }
        Ok(msg)
    }

    /// A message from the UI: its bytes for the socket, or `None` (the UI's `Hello`,
    /// which the link sends itself, or anything while the socket is closed; the UI
    /// blocks commands while disconnected).
    pub fn outgoing(&self, msg: &ClientMsg) -> Option<Vec<u8>> {
        (self.open && !matches!(msg, ClientMsg::Hello { .. })).then(|| encode(msg))
    }

    /// The local answer to a message dropped while the socket is closed: a save fails at
    /// once instead of waiting forever (review I3). Commands need none: the UI blocks
    /// them while disconnected.
    pub fn offline_reply(&self, msg: &ClientMsg) -> Option<ServerMsg> {
        match msg {
            ClientMsg::SaveHouse { base_revision, .. } if !self.open => {
                Some(ServerMsg::SaveResult {
                    base_revision: *base_revision,
                    outcome: floorlight_protocol::SaveOutcome::Failed {
                        message: "the hub is not reachable; save again".into(),
                    },
                })
            }
            _ => None,
        }
    }

    /// Whether an open link has been silent for longer than [`STALE_MS`]: the socket
    /// should be closed (which reconnects).
    pub fn stale(&self, now_ms: f64) -> bool {
        self.open && now_ms - self.last_frame_ms > STALE_MS
    }

    /// The socket closed or failed to open.
    pub fn closed(&mut self) -> Retry {
        self.open = false;
        self.attempt += 1;
        let delay_ms = self.backoff.next_delay_ms();
        Retry {
            to_ui: ServerMsg::ConnectionState(ConnectionState::Reconnecting {
                attempt: self.attempt,
                retry_in_ms: u32::try_from(delay_ms).unwrap_or(u32::MAX),
            }),
            delay_ms,
        }
    }
}

/// Hands a hub message to the UI. `false`: the UI queue is full and the message is lost,
/// so the replica is wrong; the caller drops the socket and the reconnect brings a fresh
/// snapshot and house (review M2).
pub fn deliver(server: &ServerEnd, msg: ServerMsg) -> bool {
    !matches!(server.send(msg), Err(SendError::Full))
}

/// `ws://host/ws` or `wss://host/ws`, matching how the page was loaded.
pub fn ws_url(protocol: &str, host: &str) -> String {
    let scheme = if protocol == "https:" { "wss" } else { "ws" };
    format!("{scheme}://{host}/ws")
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::{CommandId, Role};

    use super::*;

    #[test]
    fn greets_on_every_connect_and_drops_the_uis_hello() {
        let mut b = HubBridge::new(1);
        let hello = ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        };
        assert_eq!(b.outgoing(&hello), None);
        assert_eq!(decode::<ClientMsg>(&b.opened(0.0)).unwrap(), hello);
        assert_eq!(b.outgoing(&hello), None, "the link greets, not the UI");
        let list = ClientMsg::ListEntities { req: 3 };
        assert_eq!(b.outgoing(&list), Some(encode(&list)));
    }

    #[test]
    fn closed_reports_reconnecting_with_a_growing_delay() {
        let mut b = HubBridge::new(7);
        b.opened(0.0);
        let first = b.closed();
        assert!(!b.is_open());
        let ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt: 1, .. }) =
            first.to_ui
        else {
            panic!("{first:?}")
        };
        let second = b.closed();
        assert!(
            second.delay_ms > first.delay_ms / 2,
            "backoff, not a busy loop"
        );
        let cmd = ClientMsg::Command {
            id: CommandId(1),
            cmd: floorlight_protocol::Command::CallService {
                domain: "light".into(),
                service: "toggle".into(),
                target: floorlight_protocol::EntityRef::new(Default::default(), "light.a"),
                data: vec![],
                optimistic: None,
            },
        };
        assert_eq!(b.outgoing(&cmd), None, "nothing is sent while closed");
        // a frame after a reconnect resets the backoff
        b.opened(0.0);
        b.frame(
            &encode(&ServerMsg::Welcome {
                role: Role::Viewer,
                house_rev: 1,
            }),
            0.0,
        )
        .unwrap();
        let ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt, .. }) =
            b.closed().to_ui
        else {
            panic!()
        };
        assert_eq!(attempt, 1);
    }

    /// Review I3: a save dropped while the socket is closed is answered at once, so the
    /// editor does not wait forever for its result.
    #[test]
    fn a_save_while_closed_fails_locally() {
        let b = HubBridge::new(3);
        let save = ClientMsg::SaveHouse {
            base_revision: 9,
            doc: "(doc)".into(),
        };
        assert_eq!(b.outgoing(&save), None);
        assert!(matches!(
            b.offline_reply(&save),
            Some(ServerMsg::SaveResult {
                base_revision: 9,
                outcome: floorlight_protocol::SaveOutcome::Failed { .. }
            })
        ));
        assert_eq!(b.offline_reply(&ClientMsg::ListEntities { req: 1 }), None);
    }

    /// Review I6: a hub that went silent (no frame, not even a Heartbeat) is noticed,
    /// so the socket is dropped and the UI shows "reconnecting".
    #[test]
    fn a_silent_hub_goes_stale() {
        let mut b = HubBridge::new(5);
        assert!(!b.stale(100_000.0), "not open: nothing to watch");
        b.opened(1_000.0);
        assert!(!b.stale(1_000.0 + STALE_MS - 1.0));
        b.frame(&encode(&ServerMsg::Heartbeat), 20_000.0).unwrap();
        assert!(!b.stale(20_000.0 + STALE_MS - 1.0), "a heartbeat counts");
        assert!(b.stale(20_000.0 + STALE_MS + 1.0));
    }

    /// Review M2: a message the full UI queue refuses is reported, so the link drops the
    /// socket and the reconnect resyncs the replica.
    #[test]
    fn a_full_ui_queue_is_reported() {
        use std::sync::Arc;

        struct NoWake;
        impl floorlight_core::Waker for NoWake {
            fn wake(&self) {}
        }
        let (server, client) = floorlight_core::in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 2);
        assert!(deliver(&server, ServerMsg::Heartbeat));
        assert!(deliver(&server, ServerMsg::Heartbeat));
        assert!(
            !deliver(&server, ServerMsg::Heartbeat),
            "the third does not fit"
        );
        drop(client);
        assert!(
            deliver(&server, ServerMsg::Heartbeat),
            "a closed UI is not a resync"
        );
    }

    #[test]
    fn the_socket_url_follows_the_page() {
        assert_eq!(
            ws_url("https:", "hub.example.ts.net"),
            "wss://hub.example.ts.net/ws"
        );
        assert_eq!(
            ws_url("http:", "192.0.2.10:7420"),
            "ws://192.0.2.10:7420/ws"
        );
    }
}
