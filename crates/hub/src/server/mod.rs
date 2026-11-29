//! The axum glue: HTTP routes and the `/ws` protocol endpoint (feature `server`).
//!
//! The axum tasks never touch the [`Core`](floorlight_core::Core): every connection talks
//! to the I/O loop through a [`HubHandle`] (plan D1). The I/O loop owns the
//! [`Fanout`](crate::fanout::Fanout) and hands each session a [`RemoteOutlet`], a bounded
//! queue that the connection's writer drains onto the socket.
//!
//! The WebSocket upgrade is done by hand with `tokio-tungstenite` 0.30 on the hyper
//! upgrade: axum's `ws` feature would pull a second tungstenite major (ADR 0031 addendum 9).

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use floorlight_core::SendError;
use floorlight_protocol::{ClientMsg, Role, ServerMsg, decode, encode};
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role as WsRole, WebSocketConfig};

use crate::fanout::{Outlet, SESSION_QUEUE, SessionId};

/// The default hub port (SPEC §8.2).
pub const HUB_PORT: u16 = 7420;

/// The largest client message, except `SaveHouse`.
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

/// The largest `SaveHouse` message (a whole house document).
pub const MAX_SAVE_BYTES: usize = 16 * 1024 * 1024;

/// A remote session that cannot take a frame for this long is closed (review focus 4).
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(30);

/// Events from the connection tasks to the I/O loop.
pub enum HubEvent {
    /// A new connection; the I/O loop opens a session and answers with its id.
    Open {
        role: Role,
        outlet: RemoteOutlet,
        reply: oneshot::Sender<SessionId>,
    },
    /// A decoded client message.
    Msg { session: SessionId, msg: ClientMsg },
    /// The connection ended.
    Closed { session: SessionId },
}

/// The connection tasks' side of the channel to the I/O loop.
#[derive(Clone)]
pub struct HubHandle {
    tx: mpsc::Sender<HubEvent>,
}

/// Events waiting for the I/O loop before connection readers pause.
const EVENT_QUEUE: usize = 1024;

/// Creates the channel between the connection tasks and the I/O loop.
pub fn channel() -> (HubHandle, mpsc::Receiver<HubEvent>) {
    let (tx, rx) = mpsc::channel(EVENT_QUEUE);
    (HubHandle { tx }, rx)
}

/// A session's bounded outgoing queue (capacity [`SESSION_QUEUE`]).
pub struct RemoteOutlet(mpsc::Sender<ServerMsg>);

impl Outlet for RemoteOutlet {
    fn try_send(&mut self, msg: ServerMsg) -> Result<(), SendError> {
        self.0.try_send(msg).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => SendError::Full,
            mpsc::error::TrySendError::Closed(_) => SendError::Closed,
        })
    }
}

/// How the hub listens.
pub struct ServerConfig {
    /// Already bound, so the caller knows the port before the server runs.
    pub listener: std::net::TcpListener,
    /// The role every connection gets. Replaced by device tokens in P3.1.2.
    pub role: Role,
}

#[derive(Clone)]
struct AppState {
    hub: HubHandle,
    role: Role,
}

/// Runs the hub's HTTP server until the I/O loop goes away.
pub async fn serve(cfg: ServerConfig, hub: HubHandle) -> std::io::Result<()> {
    cfg.listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(cfg.listener)?;
    let app = router(AppState {
        hub: hub.clone(),
        role: cfg.role,
    });
    let closed = hub.tx.clone();
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move { closed.closed().await })
    .await
}

fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws_upgrade))
        .with_state(state)
}

fn header_has(headers: &HeaderMap, name: header::HeaderName, token: &str) -> bool {
    headers
        .get_all(name)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|t| t.trim().eq_ignore_ascii_case(token))
}

async fn ws_upgrade(State(st): State<AppState>, mut req: Request) -> Response {
    let headers = req.headers();
    let key = match headers.get(header::SEC_WEBSOCKET_KEY) {
        Some(k)
            if header_has(headers, header::UPGRADE, "websocket")
                && header_has(headers, header::CONNECTION, "upgrade")
                && headers
                    .get(header::SEC_WEBSOCKET_VERSION)
                    .is_some_and(|v| v == "13") =>
        {
            k.clone()
        }
        _ => return (StatusCode::BAD_REQUEST, "expected a WebSocket upgrade").into_response(),
    };
    let accept = derive_accept_key(key.as_bytes());
    let upgrade = hyper::upgrade::on(&mut req);
    let role = st.role;
    let hub = st.hub;
    tokio::spawn(async move {
        match upgrade.await {
            Ok(io) => {
                let config = WebSocketConfig::default()
                    .max_message_size(Some(MAX_SAVE_BYTES))
                    .max_frame_size(Some(MAX_SAVE_BYTES));
                let ws = WebSocketStream::from_raw_socket(
                    TokioIo::new(io),
                    WsRole::Server,
                    Some(config),
                )
                .await;
                run_session(ws, role, hub).await;
            }
            Err(e) => tracing::debug!(error = %e, "WebSocket upgrade failed"),
        }
    });
    let mut res = Response::new(Body::empty());
    *res.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let h = res.headers_mut();
    h.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    h.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    if let Ok(v) = HeaderValue::from_str(&accept) {
        h.insert(header::SEC_WEBSOCKET_ACCEPT, v);
    }
    res
}

/// Decodes one binary frame; `None` closes the session (garbage, or too large for its kind).
fn decode_frame(bytes: &[u8]) -> Option<ClientMsg> {
    let msg = match decode::<ClientMsg>(bytes) {
        Ok(m) => m,
        Err(e) => {
            tracing::info!(error = %e, "undecodable client frame; closing the session");
            return None;
        }
    };
    if bytes.len() > MAX_FRAME_BYTES && !matches!(msg, ClientMsg::SaveHouse { .. }) {
        tracing::info!(
            bytes = bytes.len(),
            "oversized client frame; closing the session"
        );
        return None;
    }
    Some(msg)
}

async fn run_session<S>(ws: WebSocketStream<S>, role: Role, hub: HubHandle)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (out_tx, mut out_rx) = mpsc::channel(SESSION_QUEUE);
    let (reply, id) = oneshot::channel();
    let open = HubEvent::Open {
        role,
        outlet: RemoteOutlet(out_tx),
        reply,
    };
    if hub.tx.send(open).await.is_err() {
        return;
    }
    let Ok(session) = id.await else { return };
    let (mut sink, mut stream) = ws.split();
    let writer = async {
        // ends when the fan-out closes the session (its outlet is dropped) after draining
        while let Some(msg) = out_rx.recv().await {
            let frame = Message::Binary(encode(&msg).into());
            match tokio::time::timeout(WRITE_TIMEOUT, sink.send(frame)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    tracing::debug!(session = session.0, error = %e, "send failed");
                    return;
                }
                Err(_) => {
                    tracing::info!(session = session.0, "client stalled; closing the session");
                    return;
                }
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
    };
    let reader = async {
        while let Some(frame) = stream.next().await {
            let msg = match frame {
                Ok(Message::Binary(bytes)) => match decode_frame(&bytes) {
                    Some(m) => m,
                    None => return,
                },
                Ok(Message::Ping(_) | Message::Pong(_)) => continue,
                Ok(Message::Close(_)) => return,
                Ok(Message::Text(_) | Message::Frame(_)) => {
                    tracing::info!(session = session.0, "non-binary frame; closing the session");
                    return;
                }
                Err(e) => {
                    tracing::debug!(session = session.0, error = %e, "receive failed");
                    return;
                }
            };
            if hub.tx.send(HubEvent::Msg { session, msg }).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        () = writer => {}
        () = reader => {}
    }
    let _ = hub.tx.send(HubEvent::Closed { session }).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_frames_are_refused_unless_they_save_the_house() {
        let big = vec![0u8; MAX_FRAME_BYTES + 1];
        assert_eq!(decode_frame(&big), None, "a 1 MiB+ hello is refused");
        let save = encode(&ClientMsg::SaveHouse {
            base_revision: 1,
            doc: "x".repeat(MAX_FRAME_BYTES + 1).into(),
        });
        assert!(matches!(
            decode_frame(&save),
            Some(ClientMsg::SaveHouse { .. })
        ));
        assert_eq!(decode_frame(&[0xff, 0xff]), None);
    }
}
