//! The HA login flow and token refresh over HTTP (P6.2.1): blocking `ureq` calls that the
//! I/O thread runs on a worker thread; the flow itself is `floorlight_ha::login`.

use floorlight_ha::Token;
use floorlight_ha::login::{self, HttpRequest, LoginError, LoginStep, Tokens};

/// Runs one request against HA's base URL (`http(s)://host:port`). Returns status and body.
pub fn send(agent: &ureq::Agent, base: &str, r: &HttpRequest) -> Result<(u16, String), LoginError> {
    let url = format!("{}{}", base.trim_end_matches('/'), r.path);
    let res = agent
        .post(&url)
        .header("Content-Type", r.content_type)
        .send(r.body.as_str())
        .map_err(|e| LoginError::Network(e.to_string()))?;
    let status = res.status().as_u16();
    let body = res
        .into_body()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .map_err(|e| LoginError::Network(e.to_string()))?;
    Ok((status, body))
}

/// The agent for login and refresh (4xx answers are data here).
pub fn agent(ca_pem: Option<&[u8]>) -> ureq::Agent {
    crate::artwork::http_agent(ca_pem, false)
}

/// A flow in progress: started, credentials sent; `mfa` continues it.
#[derive(Clone)]
pub struct LoginSession {
    base: String,
    flow_id: String,
}

/// Where a login is after its first step.
pub enum LoginProgress {
    NeedMfa {
        session: LoginSession,
        module: String,
    },
    Done(Tokens),
}

/// Starts a flow and sends the credentials.
pub fn login(
    agent: &ureq::Agent,
    base: &str,
    user: &str,
    password: &str,
) -> Result<LoginProgress, LoginError> {
    let (st, body) = send(agent, base, &login::start_flow())?;
    let flow_id = login::parse_flow_id(st, &body)?;
    let (st, body) = send(
        agent,
        base,
        &login::submit_credentials(&flow_id, user, password),
    )?;
    step(agent, base, flow_id, st, &body)
}

/// Sends the MFA code of a flow that asked for one.
pub fn mfa(agent: &ureq::Agent, s: LoginSession, code: &str) -> Result<LoginProgress, LoginError> {
    let (st, body) = send(agent, &s.base, &login::submit_mfa(&s.flow_id, code))?;
    step(agent, &s.base, s.flow_id, st, &body)
}

fn step(
    agent: &ureq::Agent,
    base: &str,
    flow_id: String,
    st: u16,
    body: &str,
) -> Result<LoginProgress, LoginError> {
    match login::parse_step(st, body) {
        LoginStep::NeedMfa { module } => Ok(LoginProgress::NeedMfa {
            session: LoginSession {
                base: base.to_owned(),
                flow_id,
            },
            module,
        }),
        LoginStep::Code(code) => {
            let (st, body) = send(agent, base, &login::exchange_code(&code))?;
            login::parse_tokens(st, &body).map(LoginProgress::Done)
        }
        LoginStep::Failed(e) => Err(e),
    }
}

/// A new access token for `refresh`.
pub fn refresh(agent: &ureq::Agent, base: &str, refresh: &Token) -> Result<Tokens, LoginError> {
    let (st, body) = send(agent, base, &login::refresh(refresh))?;
    login::parse_tokens(st, &body)
}
