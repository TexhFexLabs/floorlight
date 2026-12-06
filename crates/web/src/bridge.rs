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
    /// A frame arrived since the last connect attempt started.
    framed: bool,
    /// The hub speaks another major protocol version: retrying cannot help (review M3).
    fatal: bool,
    /// An HA panel browser's device id and user agent, sent after every `Hello`
    /// (P10.3.2, ADR 0054).
    identity: Option<([u8; 16], Box<str>)>,
}

/// The `localStorage` item that keeps an HA panel browser's device id (32 hex digits).
pub const BROWSER_ID_KEY: &str = "floorlight.browser";

/// Lower-case hex of a browser id.
pub fn browser_id_hex(id: &[u8; 16]) -> String {
    use std::fmt::Write as _;
    id.iter().fold(String::with_capacity(32), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// A stored browser id, if it is exactly 32 hex digits.
pub fn parse_browser_id(s: &str) -> Option<[u8; 16]> {
    let s = s.as_bytes();
    if s.len() != 32 {
        return None;
    }
    let mut id = [0u8; 16];
    for (out, &[hi, lo]) in id.iter_mut().zip(s.as_chunks::<2>().0) {
        let hi = char::from(hi).to_digit(16)?;
        let lo = char::from(lo).to_digit(16)?;
        *out = u8::try_from(hi * 16 + lo).ok()?;
    }
    Some(id)
}

/// Where an HA panel browser's id comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserId {
    /// Read from storage.
    Known([u8; 16]),
    /// Missing or invalid in storage: use this fresh one and store it.
    New([u8; 16]),
    /// No storage (a private window): no id, no `Identify`; the session uses the
    /// defaults and creates no device entry (ADR 0054).
    Unavailable,
}

/// Decides the browser id. `storage` is `None` without `localStorage`, else the stored
/// item; `fresh` is a new random id for the case that none is stored yet.
pub fn browser_id(storage: Option<Option<&str>>, fresh: [u8; 16]) -> BrowserId {
    match storage {
        None => BrowserId::Unavailable,
        Some(stored) => stored
            .and_then(parse_browser_id)
            .map_or(BrowserId::New(fresh), BrowserId::Known),
    }
}

/// What to do after the socket closed.
#[derive(Clone, Debug, PartialEq)]
pub struct Retry {
    /// Tell the UI (greys the controls out).
    pub to_ui: ServerMsg,
    pub delay_ms: u64,
    /// The attempt ended before any frame: the upgrade may have been refused because the
    /// pairing was revoked or the cookie expired. Ask `GET /auth` before retrying, and go
    /// to `/pair` on a `401` ([`must_pair_again`]; review M3).
    pub check_auth: bool,
}

/// What the link does after the socket closed.
#[derive(Clone, Debug, PartialEq)]
pub enum AfterClose {
    Retry(Retry),
    /// Stay disconnected (a protocol version mismatch); the UI keeps the hub's message.
    Stop {
        to_ui: ServerMsg,
    },
}

impl AfterClose {
    /// The retry, if the link retries.
    pub fn retry(self) -> Option<Retry> {
        match self {
            Self::Retry(r) => Some(r),
            Self::Stop { .. } => None,
        }
    }
}

/// At most one page reload per this many ms for a protocol mismatch.
pub const RELOAD_GUARD_MS: f64 = 60_000.0;

/// The hub refused this client's protocol version. The hub serves the web client, so a
/// fresh page load fetches the matching one (an add-on update while the panel is open):
/// reload, unless the last reload for this reason (epoch ms, kept in `sessionStorage`)
/// was within [`RELOAD_GUARD_MS`]; then the hub's message stays.
pub fn reload_for_new_hub(last_reload_ms: Option<f64>, now_ms: f64) -> bool {
    last_reload_ms.is_none_or(|t| now_ms < t || now_ms - t > RELOAD_GUARD_MS)
}

/// The page runs inside the Home Assistant panel (ingress): its path starts with
/// `/api/hassio_ingress/<token>/`.
pub fn is_ingress(pathname: &str) -> bool {
    pathname.starts_with("/api/hassio_ingress/")
}

/// After this many failed `/auth` checks in a row inside the HA panel the whole HA page is
/// reloaded once, so HA creates a new ingress session.
pub const INGRESS_RELOAD_AFTER: u32 = 3;
/// At most one such reload per this many ms.
pub const INGRESS_RELOAD_GUARD_MS: f64 = 120_000.0;

/// What the link does with the answer of `GET /auth` after a failed connect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthAction {
    /// Keep retrying with the backoff.
    Retry,
    /// This browser is no longer paired: go to `/pair` (standalone hub only).
    Pair,
    /// Inside the HA panel the ingress session expired: reload the whole HA page.
    ReloadTop,
}

/// `status` of `GET /auth` on page `pathname`, the `failures` in a row so far, and the
/// last top reload (epoch ms, from `sessionStorage`).
pub fn auth_action(
    status: u16,
    pathname: &str,
    failures: u32,
    last_reload_ms: Option<f64>,
    now_ms: f64,
) -> AuthAction {
    if !must_pair_again(status) {
        return AuthAction::Retry;
    }
    if !is_ingress(pathname) {
        return AuthAction::Pair;
    }
    let recent =
        last_reload_ms.is_some_and(|t| now_ms >= t && now_ms - t < INGRESS_RELOAD_GUARD_MS);
    if failures >= INGRESS_RELOAD_AFTER && !recent {
        AuthAction::ReloadTop
    } else {
        AuthAction::Retry
    }
}

/// Whether the answer of `GET /auth` means this browser is no longer paired.
pub fn must_pair_again(status: u16) -> bool {
    status == 401
}

impl HubBridge {
    pub fn new(seed: u64) -> Self {
        Self {
            backoff: Backoff::new(seed),
            open: false,
            attempt: 0,
            last_frame_ms: 0.0,
            framed: false,
            fatal: false,
            identity: None,
        }
    }

    /// An HA panel browser: send `Identify` with this id right after every `Hello`.
    pub fn with_identity(mut self, browser: [u8; 16], agent: &str) -> Self {
        self.identity = Some((browser, agent.into()));
        self
    }

    /// The frame that follows the greeting, if this browser has an id.
    pub fn identify(&self) -> Option<Vec<u8>> {
        self.identity.as_ref().map(|(browser, agent)| {
            encode(&ClientMsg::Identify {
                browser: *browser,
                agent: agent.clone(),
            })
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The hub refused this client's protocol version: close and do not retry.
    pub fn is_final(&self) -> bool {
        self.fatal
    }

    /// A connection attempt starts: the UI shows "connecting".
    pub fn connecting(&self) -> ServerMsg {
        ServerMsg::ConnectionState(ConnectionState::Connecting)
    }

    /// The socket opened: greet the hub (the hub answers with `Hello`, `Welcome`, the
    /// house and a snapshot).
    pub fn opened(&mut self, now_ms: f64) -> Vec<u8> {
        self.open = true;
        self.framed = false;
        self.last_frame_ms = now_ms;
        encode(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
    }

    /// A binary frame from the hub. A first message after a connect resets the backoff.
    pub fn frame(&mut self, bytes: &[u8], now_ms: f64) -> Result<ServerMsg, DecodeError> {
        let msg = decode::<ServerMsg>(bytes)?;
        self.last_frame_ms = now_ms;
        self.framed = true;
        if matches!(msg, ServerMsg::Hello { error: Some(_), .. }) {
            self.fatal = true;
        }
        if self.attempt > 0 {
            self.attempt = 0;
            self.backoff.reset();
        }
        Ok(msg)
    }

    /// `false` for a message the UI must not see: the anonymous profile the hub greets an
    /// HA panel session with before it has read this browser's `Identify` (review I2).
    /// Its own profile follows right after.
    pub fn wanted(&self, msg: &ServerMsg) -> bool {
        self.identity.is_none() || !matches!(msg, ServerMsg::Profile { key: None, .. })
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
    pub fn closed(&mut self) -> AfterClose {
        self.open = false;
        if self.fatal {
            return AfterClose::Stop {
                to_ui: ServerMsg::ConnectionState(ConnectionState::Disconnected),
            };
        }
        let check_auth = !self.framed;
        self.framed = false;
        self.attempt += 1;
        let delay_ms = self.backoff.next_delay_ms();
        AfterClose::Retry(Retry {
            to_ui: ServerMsg::ConnectionState(ConnectionState::Reconnecting {
                attempt: self.attempt,
                retry_in_ms: u32::try_from(delay_ms).unwrap_or(u32::MAX),
            }),
            delay_ms,
            check_auth,
        })
    }
}

/// Hands a hub message to the UI. `false`: the UI queue is full and the message is lost,
/// so the replica is wrong; the caller drops the socket and the reconnect brings a fresh
/// snapshot and house (review M2).
pub fn deliver(server: &ServerEnd, msg: ServerMsg) -> bool {
    !matches!(server.send(msg), Err(SendError::Full))
}

/// `ws://host/<dir>/ws` or `wss://…`, matching how the page was loaded: the page's
/// directory is the root on the hub's own port and the ingress prefix inside Home
/// Assistant (P8.13.3).
pub fn ws_url(protocol: &str, host: &str, pathname: &str) -> String {
    let scheme = if protocol == "https:" { "wss" } else { "ws" };
    format!("{scheme}://{host}{}", page_url(pathname, "ws"))
}

/// The directory of the page's path, with a trailing `/` (`/` at the root).
pub fn base_path(pathname: &str) -> &str {
    match pathname.rfind('/') {
        Some(i) => &pathname[..=i],
        None => "/",
    }
}

/// `name` next to the page (`/auth` on the hub's port, `/api/hassio_ingress/…/auth` in HA).
pub fn page_url(pathname: &str, name: &str) -> String {
    format!("{}{name}", base_path(pathname))
}

/// The `localStorage` item with the last house document (P8.13.3).
pub const HOUSE_CACHE_KEY: &str = "floorlight.house";
/// Larger documents are not cached (`localStorage` holds about 5 MB per origin, shared
/// with HA's own frontend under ingress).
pub const MAX_CACHED_HOUSE: usize = 1 << 20;

/// Whether a house document from the hub goes into the cache.
pub fn should_cache(doc: &str) -> bool {
    doc.len() <= MAX_CACHED_HOUSE
}

/// The cached house with its geometry, if there is one, it still parses and its
/// geometry builds; otherwise the page starts without it (Q-WEB-2).
pub fn cached_house(
    doc: Option<&str>,
) -> Option<(floorlight_house::House, floorlight_house::HouseGeometry)> {
    let house = floorlight_house::from_ron_str(doc?).ok()?;
    let geometry = floorlight_house::build_geometry(&house).ok()?;
    Some((house, geometry))
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::{CommandId, Role};

    use super::*;

    #[test]
    fn browser_id_hex_round_trip() {
        let id = [
            0x00, 0x01, 0x7f, 0x80, 0xab, 0xcd, 0xef, 0xff, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60,
            0x70, 0x9a,
        ];
        let hex = browser_id_hex(&id);
        assert_eq!(hex, "00017f80abcdefff102030405060709a");
        assert_eq!(parse_browser_id(&hex), Some(id));
        assert_eq!(
            parse_browser_id(&hex.to_uppercase()),
            Some(id),
            "case does not matter"
        );
        assert_eq!(
            browser_id(Some(Some(&hex)), [7; 16]),
            BrowserId::Known(id),
            "a stored id is kept"
        );
    }

    #[test]
    fn invalid_stored_id_is_replaced() {
        for bad in [
            "",
            "abc",
            "00017f80abcdefff102030405060709",
            "00017f80abcdefff102030405060709a0",
            "zz017f80abcdefff102030405060709a",
            "+0017f80abcdefff102030405060709a",
            // 32 bytes, but not 32 hex digits
            "00017f80abcdefff10203040506070\u{e4}",
        ] {
            assert_eq!(parse_browser_id(bad), None, "{bad:?}");
            assert_eq!(
                browser_id(Some(Some(bad)), [7; 16]),
                BrowserId::New([7; 16])
            );
        }
        assert_eq!(
            browser_id(Some(None), [9; 16]),
            BrowserId::New([9; 16]),
            "nothing stored yet"
        );
    }

    #[test]
    fn no_storage_means_no_identify() {
        assert_eq!(browser_id(None, [7; 16]), BrowserId::Unavailable);
        let mut plain = HubBridge::new(1);
        plain.opened(0.0);
        assert_eq!(plain.identify(), None, "a paired browser sends nothing");
        let mut panel = HubBridge::new(1).with_identity([3; 16], "Firefox");
        panel.opened(0.0);
        assert_eq!(
            decode::<ClientMsg>(&panel.identify().unwrap()).unwrap(),
            ClientMsg::Identify {
                browser: [3; 16],
                agent: "Firefox".into()
            }
        );
    }

    /// Phase 10 review I2: the hub greets an HA panel session with the anonymous profile
    /// (defaults only) before it has read `Identify`. A browser that identifies drops it,
    /// so it neither flashes the default theme nor copies the defaults into its own layer
    /// on the first upload; its own profile follows. A browser without an id keeps it.
    #[test]
    fn identified_browser_drops_the_anonymous_profile() {
        use floorlight_protocol::{DeviceKey, ProfileView};
        let anon = ServerMsg::Profile {
            key: None,
            mine: true,
            view: ProfileView::default(),
        };
        let own = ServerMsg::Profile {
            key: Some(DeviceKey::Browser([3; 16])),
            mine: true,
            view: ProfileView::default(),
        };
        let panel = HubBridge::new(1).with_identity([3; 16], "Firefox");
        assert!(!panel.wanted(&anon));
        assert!(panel.wanted(&own));
        assert!(panel.wanted(&ServerMsg::ProfileConflict));
        let private = HubBridge::new(1);
        assert!(private.wanted(&anon), "no id: the defaults are its profile");
    }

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
        let first = b.closed().retry().unwrap();
        assert!(!b.is_open());
        let ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt: 1, .. }) =
            first.to_ui
        else {
            panic!("{first:?}")
        };
        let second = b.closed().retry().unwrap();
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
                device: None,
            }),
            0.0,
        )
        .unwrap();
        let ServerMsg::ConnectionState(ConnectionState::Reconnecting { attempt, .. }) =
            b.closed().retry().unwrap().to_ui
        else {
            panic!()
        };
        assert_eq!(attempt, 1);
    }

    /// Review M3: an attempt that ends before any frame (a refused upgrade looks like
    /// that) asks the hub whether the pairing still holds; one with frames does not.
    #[test]
    fn a_close_before_any_frame_checks_the_pairing() {
        let mut b = HubBridge::new(11);
        assert!(b.closed().retry().unwrap().check_auth, "never opened");
        b.opened(0.0);
        assert!(b.closed().retry().unwrap().check_auth, "opened, no frame");
        b.opened(0.0);
        b.frame(&encode(&ServerMsg::Heartbeat), 1.0).unwrap();
        assert!(!b.closed().retry().unwrap().check_auth, "a live session");
        assert!(must_pair_again(401));
        assert!(!must_pair_again(204));
        assert!(!must_pair_again(503), "a hub that is not ready is retried");
    }

    /// Review M3: a major protocol mismatch is final, as in the native client.
    #[test]
    fn a_version_mismatch_stops_retrying() {
        let mut b = HubBridge::new(13);
        b.opened(0.0);
        let hello = ServerMsg::Hello {
            version: PROTOCOL_VERSION + 1,
            error: Some("update this client".into()),
        };
        assert_eq!(b.frame(&encode(&hello), 1.0).unwrap(), hello);
        assert!(b.is_final());
        assert_eq!(
            b.closed(),
            AfterClose::Stop {
                to_ui: ServerMsg::ConnectionState(ConnectionState::Disconnected)
            }
        );
        assert_eq!(b.closed().retry(), None, "and stays stopped");
    }

    /// P8.F.9: the hub serves this client, so a mismatch after a hub update (an add-on
    /// update with the panel open) is fixed by loading the page again; once per minute,
    /// so a hub that keeps refusing shows its message instead of a reload loop.
    #[test]
    fn a_mismatch_reloads_the_page_once() {
        assert!(reload_for_new_hub(None, 1_000_000.0));
        assert!(!reload_for_new_hub(Some(1_000_000.0), 1_030_000.0));
        assert!(reload_for_new_hub(
            Some(1_000_000.0),
            1_000_000.0 + RELOAD_GUARD_MS + 1.0
        ));
        // a clock that went backwards does not block it forever
        assert!(reload_for_new_hub(Some(2_000_000.0), 1_000_000.0));
    }

    /// 1.1.0: inside the HA panel a 401 means HA's ingress session expired (a tab left in
    /// the background), not a revoked pairing: never go to `/pair` there (that page is a
    /// 401 too); keep retrying, and reload the whole HA page after a few failures, at most
    /// every two minutes, so HA makes a new session.
    #[test]
    fn ingress_401_never_goes_to_pair() {
        let ing = "/api/hassio_ingress/AbC123xyz/";
        assert!(is_ingress(ing));
        assert!(!is_ingress("/"));
        assert!(!is_ingress("/pair"));
        assert_eq!(auth_action(401, "/", 1, None, 0.0), AuthAction::Pair);
        assert_eq!(auth_action(204, "/", 1, None, 0.0), AuthAction::Retry);
        assert_eq!(auth_action(401, ing, 1, None, 0.0), AuthAction::Retry);
        assert_eq!(
            auth_action(401, ing, INGRESS_RELOAD_AFTER, None, 0.0),
            AuthAction::ReloadTop
        );
        assert_eq!(
            auth_action(401, ing, INGRESS_RELOAD_AFTER, Some(0.0), 60_000.0),
            AuthAction::Retry,
            "not twice within two minutes"
        );
        assert_eq!(
            auth_action(401, ing, INGRESS_RELOAD_AFTER, Some(0.0), 130_000.0),
            AuthAction::ReloadTop
        );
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
            ws_url("https:", "hub.example.ts.net", "/"),
            "wss://hub.example.ts.net/ws"
        );
        assert_eq!(
            ws_url("http:", "192.0.2.10:7420", "/"),
            "ws://192.0.2.10:7420/ws"
        );
    }

    /// P8.13.3: under HA ingress the page lives below a prefix; the socket and the other
    /// URLs stay below it, so they go back through the proxy.
    #[test]
    fn relative_urls_under_prefix() {
        let page = "/api/hassio_ingress/AbC123/";
        assert_eq!(
            ws_url("https:", "ha.example.org", page),
            "wss://ha.example.org/api/hassio_ingress/AbC123/ws"
        );
        assert_eq!(base_path(page), page);
        assert_eq!(base_path("/api/hassio_ingress/AbC123/index.html"), page);
        assert_eq!(
            base_path("/api/hassio_ingress/AbC123"),
            "/api/hassio_ingress/"
        );
        assert_eq!(base_path(""), "/");
        assert_eq!(base_path("/"), "/");
        assert_eq!(page_url(page, "auth"), "/api/hassio_ingress/AbC123/auth");
        assert_eq!(page_url("/", "pair"), "/pair");
    }

    /// P8.13.3: a re-mounted panel shows the last house at once, before the hub answers.
    #[test]
    fn cached_house_shows_before_connect() {
        let doc = include_str!("../../../examples/houses/minimal.ron");
        assert!(should_cache(doc));
        let (h, geometry) = cached_house(Some(doc)).expect("the cached house");
        assert!(!h.floors.is_empty());
        assert_eq!(geometry.floors.len(), h.floors.len());
        assert!(cached_house(None).is_none());
        assert!(
            cached_house(Some("not ron")).is_none(),
            "a broken cache is ignored"
        );
        let huge = "x".repeat(MAX_CACHED_HOUSE + 1);
        assert!(!should_cache(&huge));
    }

    /// Quality Q-WEB-2: a cached house that parses but whose geometry no longer builds
    /// is ignored, so the page still starts.
    #[test]
    fn cached_house_without_geometry_is_ignored() {
        let doc = include_str!("../../../examples/houses/minimal.ron")
            .replace("offset: 1.4, width: 1.2", "offset: 1.4, width: 40.0");
        assert!(
            floorlight_house::from_ron_str(&doc).is_ok(),
            "the test needs a house that still parses"
        );
        assert!(cached_house(Some(&doc)).is_none());
    }
}
