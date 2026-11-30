//! Home Assistant's login flow without a browser (P6.2.1, ADR 0008): `/auth/login_flow`
//! with username and password (and an MFA step if the user has one) gives an
//! authorization code; `/auth/token` turns it into an access and a refresh token, and
//! refreshes the access token later. Sans-io: this module builds requests and parses
//! answers; the core host runs them over HTTP.

use serde_json::{Value, json};

use crate::client::Token;

/// The client id HA sees (and shows in the user's refresh token list).
pub const CLIENT_ID: &str = "https://github.com/TexhFexLabs/floorlight";
/// The access token is refreshed this long before it expires.
pub const REFRESH_MARGIN_MS: u64 = 120_000;

/// One HTTP request to send to HA's base URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: &'static str,
    pub path: String,
    pub content_type: &'static str,
    pub body: String,
}

/// Why a login or a refresh failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginError {
    /// Wrong username or password, or a revoked refresh token.
    InvalidAuth,
    /// Wrong MFA code.
    InvalidCode,
    /// HA ended the flow (too many tries, timeout).
    Aborted,
    /// HA answered with a status that is not part of the flow.
    Http(u16),
    /// HA could not be reached.
    Network(String),
    Unexpected(String),
}

impl LoginError {
    /// A stable code for the UI (Fluent key suffix).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidAuth => "invalid-auth",
            Self::InvalidCode => "invalid-code",
            Self::Aborted => "aborted",
            Self::Http(_) => "http",
            Self::Network(_) => "network",
            Self::Unexpected(_) => "unexpected",
        }
    }
}

/// Where a flow is after a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginStep {
    /// HA asks for an MFA code (the module's display name).
    NeedMfa {
        module: String,
    },
    /// Done: the authorization code.
    Code(String),
    Failed(LoginError),
}

/// Tokens from `/auth/token`. A refresh answer has no new refresh token.
#[derive(Clone, Debug)]
pub struct Tokens {
    pub access: Token,
    pub refresh: Option<Token>,
    pub expires_in_s: u64,
}

fn json_post(path: String, body: &Value) -> HttpRequest {
    HttpRequest {
        method: "POST",
        path,
        content_type: "application/json",
        body: body.to_string(),
    }
}

/// `application/x-www-form-urlencoded` escaping of one value.
pub fn form_escape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for b in v.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn form_post(fields: &[(&str, &str)]) -> HttpRequest {
    let body = fields
        .iter()
        .map(|(k, v)| format!("{k}={}", form_escape(v)))
        .collect::<Vec<_>>()
        .join("&");
    HttpRequest {
        method: "POST",
        path: "/auth/token".into(),
        content_type: "application/x-www-form-urlencoded",
        body,
    }
}

/// Starts a flow with HA's own user store.
pub fn start_flow() -> HttpRequest {
    json_post(
        "/auth/login_flow".into(),
        &json!({"client_id": CLIENT_ID, "handler": ["homeassistant", null], "redirect_uri": CLIENT_ID}),
    )
}

/// The flow id from [`start_flow`]'s answer.
pub fn parse_flow_id(status: u16, body: &str) -> Result<String, LoginError> {
    if status != 200 {
        return Err(LoginError::Http(status));
    }
    let v: Value = serde_json::from_str(body).map_err(|e| LoginError::Unexpected(e.to_string()))?;
    v["flow_id"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| LoginError::Unexpected("no flow_id".into()))
}

pub fn submit_credentials(flow_id: &str, user: &str, password: &str) -> HttpRequest {
    json_post(
        format!("/auth/login_flow/{flow_id}"),
        &json!({"client_id": CLIENT_ID, "username": user, "password": password}),
    )
}

pub fn submit_mfa(flow_id: &str, code: &str) -> HttpRequest {
    json_post(
        format!("/auth/login_flow/{flow_id}"),
        &json!({"client_id": CLIENT_ID, "code": code}),
    )
}

/// The flow's state after a submitted step.
pub fn parse_step(status: u16, body: &str) -> LoginStep {
    if status != 200 {
        return LoginStep::Failed(LoginError::Http(status));
    }
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return LoginStep::Failed(LoginError::Unexpected("not JSON".into()));
    };
    match v["type"].as_str() {
        Some("create_entry") => match v["result"].as_str() {
            Some(code) => LoginStep::Code(code.to_owned()),
            None => LoginStep::Failed(LoginError::Unexpected("no result".into())),
        },
        Some("form") => match v["errors"]["base"].as_str() {
            Some("invalid_auth") => LoginStep::Failed(LoginError::InvalidAuth),
            Some("invalid_code") => LoginStep::Failed(LoginError::InvalidCode),
            Some(other) => LoginStep::Failed(LoginError::Unexpected(other.to_owned())),
            None if v["step_id"].as_str() == Some("mfa") => LoginStep::NeedMfa {
                module: v["description_placeholders"]["mfa_module_name"]
                    .as_str()
                    .unwrap_or("MFA")
                    .to_owned(),
            },
            None => LoginStep::Failed(LoginError::Unexpected("an unknown form step".into())),
        },
        Some("abort") => LoginStep::Failed(LoginError::Aborted),
        _ => LoginStep::Failed(LoginError::Unexpected("an unknown flow answer".into())),
    }
}

pub fn exchange_code(code: &str) -> HttpRequest {
    form_post(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", CLIENT_ID),
    ])
}

pub fn refresh(refresh_token: &Token) -> HttpRequest {
    form_post(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token.expose()),
        ("client_id", CLIENT_ID),
    ])
}

/// `/auth/token`'s answer. A revoked refresh token is `InvalidAuth`.
pub fn parse_tokens(status: u16, body: &str) -> Result<Tokens, LoginError> {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    if status == 400 && v["error"].as_str() == Some("invalid_grant") {
        return Err(LoginError::InvalidAuth);
    }
    if status != 200 {
        return Err(LoginError::Http(status));
    }
    let access = v["access_token"]
        .as_str()
        .ok_or_else(|| LoginError::Unexpected("no access_token".into()))?;
    Ok(Tokens {
        access: Token::new(access),
        refresh: v["refresh_token"].as_str().map(Token::new),
        expires_in_s: v["expires_in"].as_u64().unwrap_or(1800),
    })
}

/// Whether a token issued at `issued_mono_ms` (a monotonic clock) is due for a refresh:
/// [`REFRESH_MARGIN_MS`] before it expires, or at half its life for short-lived tokens.
pub fn refresh_due(issued_mono_ms: u64, expires_in_s: u64, now_mono_ms: u64) -> bool {
    let life = expires_in_s.saturating_mul(1000);
    let margin = REFRESH_MARGIN_MS.min(life / 2);
    now_mono_ms.saturating_sub(issued_mono_ms) + margin >= life
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_start_body() {
        let r = start_flow();
        assert_eq!(r.path, "/auth/login_flow");
        let v: Value = serde_json::from_str(&r.body).unwrap();
        assert_eq!(v["client_id"], CLIENT_ID);
        assert_eq!(v["handler"], json!(["homeassistant", null]));
        assert_eq!(v["redirect_uri"], CLIENT_ID);
        assert_eq!(
            parse_flow_id(200, r#"{"type":"form","flow_id":"abc","step_id":"init"}"#),
            Ok("abc".into())
        );
    }

    #[test]
    fn create_entry_gives_code() {
        let body = r#"{"version":1,"type":"create_entry","flow_id":"abc","handler":["homeassistant",null],"result":"c0de","description":null}"#;
        assert_eq!(parse_step(200, body), LoginStep::Code("c0de".into()));
    }

    #[test]
    fn mfa_form_detected() {
        let body = r#"{"type":"form","flow_id":"abc","step_id":"mfa","data_schema":[{"type":"string","name":"code"}],"errors":{},"description_placeholders":{"mfa_module_name":"Authenticator app"}}"#;
        assert_eq!(
            parse_step(200, body),
            LoginStep::NeedMfa {
                module: "Authenticator app".into()
            }
        );
    }

    #[test]
    fn invalid_auth_and_code_detected() {
        let b = |e: &str| {
            format!(
                r#"{{"type":"form","flow_id":"abc","step_id":"init","errors":{{"base":"{e}"}}}}"#
            )
        };
        assert_eq!(
            parse_step(200, &b("invalid_auth")),
            LoginStep::Failed(LoginError::InvalidAuth)
        );
        assert_eq!(
            parse_step(200, &b("invalid_code")),
            LoginStep::Failed(LoginError::InvalidCode)
        );
        assert_eq!(
            parse_step(200, r#"{"type":"abort","reason":"login_expired"}"#),
            LoginStep::Failed(LoginError::Aborted)
        );
    }

    #[test]
    fn token_response_parsed() {
        let t = parse_tokens(
            200,
            r#"{"access_token":"A","expires_in":1800,"refresh_token":"R","token_type":"Bearer"}"#,
        )
        .unwrap();
        assert_eq!(t.access.expose(), "A");
        assert_eq!(t.refresh.unwrap().expose(), "R");
        assert_eq!(t.expires_in_s, 1800);
        let e = exchange_code("c 0&de");
        assert_eq!(
            e.body,
            format!(
                "grant_type=authorization_code&code=c%200%26de&client_id={}",
                form_escape(CLIENT_ID)
            )
        );
    }

    #[test]
    fn invalid_grant_is_auth_error() {
        assert_eq!(
            parse_tokens(
                400,
                r#"{"error":"invalid_grant","error_description":"Invalid refresh token"}"#
            )
            .unwrap_err(),
            LoginError::InvalidAuth
        );
        assert_eq!(parse_tokens(500, "").unwrap_err(), LoginError::Http(500));
    }

    #[test]
    fn refresh_due_uses_margin() {
        assert!(!refresh_due(0, 1800, 1_679_000));
        assert!(refresh_due(0, 1800, 1_680_000));
        assert!(refresh_due(1_000, 1800, 5_000_000));
        // short-lived tokens renew at half their life, not in a loop
        assert!(!refresh_due(0, 3, 1_400));
        assert!(refresh_due(0, 3, 1_500));
    }
}
