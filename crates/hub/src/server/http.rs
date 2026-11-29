//! Plain HTTP routes: `POST /pair` (native clients, postcard) and `POST /local/code`
//! (the `floorlight hub pair` command on the hub machine).

use axum::Extension;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use floorlight_protocol::{PairRequest, decode, encode};

use super::{AppState, ConnInfo, HubEvent};
use crate::pairing::{PairError, ct_eq};
use crate::roles;

/// Request bodies on these routes are small.
pub const MAX_BODY: usize = 4096;

/// The header that carries `hub/cli.secret`.
pub const SECRET_HEADER: &str = "x-floorlight-secret";

/// `POST /pair`: a postcard [`PairRequest`] → a postcard `PairResponse`.
pub async fn pair(
    State(st): State<AppState>,
    Extension(conn): Extension<ConnInfo>,
    body: Bytes,
) -> Response {
    let Ok(req) = decode::<PairRequest>(&body) else {
        return (StatusCode::BAD_REQUEST, "expected a pairing request").into_response();
    };
    // the certificate this connection was served with (zeros over plain HTTP, where a
    // fingerprint proof can never match)
    let cert_fp = conn.cert_fp;
    let answer = st
        .hub
        .ask(|reply| HubEvent::Pair {
            req,
            cert_fp,
            reply,
        })
        .await;
    match answer {
        Some(Ok(res)) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/octet-stream")],
            encode(&res),
        )
            .into_response(),
        Some(Err(e)) => pair_error(e),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn pair_error(e: PairError) -> Response {
    let status = match e {
        PairError::Wrong | PairError::Expired | PairError::FingerprintMismatch => {
            StatusCode::FORBIDDEN
        }
        PairError::Locked { .. } => StatusCode::TOO_MANY_REQUESTS,
        PairError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    (status, e.to_string()).into_response()
}

/// `POST /local/code?role=<role>` from loopback with the CLI secret → `"<code> <expires_ms>"`.
pub async fn local_code(
    State(st): State<AppState>,
    Extension(conn): Extension<ConnInfo>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let secret = headers
        .get(SECRET_HEADER)
        .map(|v| v.as_bytes())
        .unwrap_or_default();
    let secret_ok = !st.cli_secret.is_empty() && ct_eq(secret, st.cli_secret.as_bytes());
    if !conn.peer.ip().is_loopback() || !secret_ok {
        return (StatusCode::FORBIDDEN, "not allowed").into_response();
    }
    let role = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .find_map(|kv| kv.strip_prefix("role="))
        .and_then(roles::parse);
    let Some(role) = role else {
        return (StatusCode::BAD_REQUEST, "role=viewer|controller|admin").into_response();
    };
    match st
        .hub
        .ask(|reply| HubEvent::IssueCode { role, reply })
        .await
    {
        Some(c) => format!("{} {}\n", c.code, c.expires_ms).into_response(),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
