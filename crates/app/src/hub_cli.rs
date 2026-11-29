//! The hub's command-line side: the CLI secret and `floorlight hub pair` (plan D6).
//!
//! The running hub writes 32 random bytes as hex to `hub/cli.secret` (0600) at every
//! start. `floorlight hub pair` reads it and asks the hub on `127.0.0.1` for a code, so only
//! the hub's OS user can mint codes.

use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use floorlight_hub::roles;
use floorlight_hub::server::HUB_PORT;
use floorlight_hub::store::{check_private, write_private};
use floorlight_protocol::Role;
use ring::rand::{SecureRandom, SystemRandom};

const SECRET_FILE: &str = "cli.secret";

pub fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The line the hub prints for a new code, with the certificate fingerprint the user
/// compares on the new device (ADR 0037).
pub fn code_line(code: &str, role: Role, fingerprint: Option<&[u8; 32]>) -> String {
    let mut line = format!(
        "pairing code {code} ({}, valid {} min)",
        roles::name(role),
        floorlight_hub::pairing::CODE_TTL_MS / 60_000
    );
    if let Some(fp) = fingerprint {
        line.push_str(" · certificate ");
        line.push_str(&floorlight_hub::pairing::format_fingerprint(fp));
    }
    line
}

/// Writes a fresh secret to `hub/cli.secret` and returns it.
pub fn write_secret(hub_dir: &Path) -> Result<String, String> {
    let mut b = [0u8; 32];
    SystemRandom::new()
        .fill(&mut b)
        .map_err(|_| "the system random generator failed".to_string())?;
    let secret: String = b.iter().map(|x| format!("{x:02x}")).collect();
    write_private(&hub_dir.join(SECRET_FILE), secret.as_bytes()).map_err(|e| e.to_string())?;
    Ok(secret)
}

fn read_secret(hub_dir: &Path) -> Result<String, String> {
    let path = hub_dir.join(SECRET_FILE);
    if !check_private(&path).map_err(|e| e.to_string())? {
        return Err(format!(
            "{} not found: is the hub running as this user?",
            path.display()
        ));
    }
    std::fs::read_to_string(&path)
        .map(|s| s.trim().to_string())
        .map_err(|e| format!("cannot read {}: {e}", path.display()))
}

/// `floorlight hub pair --role <role>`: prints a new code from the running hub.
pub fn request_code(hub_dir: &Path, port: Option<u16>, role: Role) -> Result<(), String> {
    let secret = read_secret(hub_dir)?;
    let port = port.unwrap_or(HUB_PORT);
    let (status, body) = post_local(port, &secret, role)?;
    if status != 200 {
        return Err(format!("the hub refused (HTTP {status}): {}", body.trim()));
    }
    let (code, served) = parse_code_answer(&body).ok_or("empty answer from the hub")?;
    // the certificate the hub serves (it may be the user's own, `tls_cert`); an older
    // hub does not say, so fall back to the generated one
    let fp = served.or_else(|| floorlight_hub::server::tls::stored_fingerprint(hub_dir));
    println!("{}", code_line(code, role, fp.as_ref()));
    Ok(())
}

/// `"<code> <expires_ms> [<fingerprint hex>]"` → the code and the served fingerprint.
fn parse_code_answer(body: &str) -> Option<(&str, Option<[u8; 32]>)> {
    let mut parts = body.split_whitespace();
    let code = parts.next()?;
    let fp = parts
        .nth(1)
        .and_then(floorlight_hub::pairing::parse_fingerprint);
    Some((code, fp))
}

/// `POST /local/code?role=…` on loopback with the secret. Plain HTTP/1.1, no client crate.
fn post_local(port: u16, secret: &str, role: Role) -> Result<(u16, String), String> {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("cannot reach the hub on port {port}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let req = format!(
        "POST /local/code?role={} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\
         {}: {secret}\r\nContent-Length: 0\r\n\r\n",
        roles::name(role),
        floorlight_hub::server::SECRET_HEADER,
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = String::new();
    s.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    let (head, body) = raw.split_once("\r\n\r\n").ok_or("malformed answer")?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .ok_or("malformed status")?;
    Ok((status, body.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_line_names_role_and_validity() {
        assert_eq!(
            code_line("012345", Role::Admin, None),
            "pairing code 012345 (admin, valid 5 min)"
        );
        let line = code_line("012345", Role::Viewer, Some(&[0xab; 32]));
        assert!(
            line.starts_with("pairing code 012345 (viewer, valid 5 min) · certificate ABAB ABAB "),
            "{line}"
        );
    }

    #[test]
    fn the_served_fingerprint_is_read_from_the_answer() {
        let hex = "ab".repeat(32);
        assert_eq!(
            parse_code_answer(&format!("012345 99 {hex}\n")),
            Some(("012345", Some([0xab; 32])))
        );
        assert_eq!(parse_code_answer("012345 99\n"), Some(("012345", None)));
        assert_eq!(parse_code_answer(""), None);
    }

    #[test]
    fn secret_is_private_and_fresh() {
        let dir = std::env::temp_dir().join(format!("fl-secret-{}", std::process::id()));
        let a = write_secret(&dir).unwrap();
        let b = write_secret(&dir).unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 64);
        assert_eq!(read_secret(&dir).unwrap(), b);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(dir.join(SECRET_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(m & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
