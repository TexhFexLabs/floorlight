//! The hub's pairing QR code (P6.6.3): `https://<host>:<port>/pair?code=NNNNNN`, from 1.3
//! optionally with `&fp=<64 hex digits>`, the certificate fingerprint (ADR 0071). The iOS
//! app scans it with AVFoundation and fills the pairing form from it; with `fp` the app
//! checks the probed certificate against it instead of asking the user to compare.

use floorlight_link::hub_client::HubTarget;

/// The hub's default port.
pub const DEFAULT_PORT: u16 = 7420;

/// What a pairing QR code carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingTicket {
    pub target: HubTarget,
    /// Six digits.
    pub code: String,
    pub fingerprint: Option<[u8; 32]>,
}

/// Parses a scanned payload. `None` for anything that is not a floorlight pairing link.
pub fn parse_ticket(payload: &str) -> Option<PairingTicket> {
    let rest = payload
        .trim()
        .strip_prefix("https://")
        .or_else(|| payload.trim().strip_prefix("http://"))?;
    let (authority, path_query) = rest.split_once('/')?;
    let (path, query) = path_query.split_once('?')?;
    if path != "pair" {
        return None;
    }
    let target = parse_authority(authority)?;
    let mut code = None;
    let mut fingerprint = None;
    for (k, v) in query.split('&').filter_map(|kv| kv.split_once('=')) {
        match k {
            "code" if v.len() == 6 && v.bytes().all(|b| b.is_ascii_digit()) => {
                code = Some(v.to_owned());
            }
            "code" => return None,
            "fp" => fingerprint = Some(floorlight_hub::pairing::parse_fingerprint(v)?),
            _ => {}
        }
    }
    Some(PairingTicket {
        target,
        code: code?,
        fingerprint,
    })
}

/// `host`, `host:port`, `[v6]` or `[v6]:port`; the port defaults to 7420.
pub fn parse_authority(a: &str) -> Option<HubTarget> {
    let a = a.trim();
    let (host, port) = if let Some(v6) = a.strip_prefix('[') {
        let (host, rest) = v6.split_once(']')?;
        let port = match rest.strip_prefix(':') {
            Some(p) => p.parse().ok()?,
            None if rest.is_empty() => DEFAULT_PORT,
            None => return None,
        };
        (host, port)
    } else {
        let (h, port) = match a.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().ok()?),
            None => (a, DEFAULT_PORT),
        };
        // an IPv6 address needs brackets, or its last group would become the port
        if h.contains(':') {
            return None;
        }
        (h, port)
    };
    let valid = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'));
    (valid && port != 0).then(|| HubTarget {
        host: host.to_owned(),
        port,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(host: &str, port: u16) -> HubTarget {
        HubTarget {
            host: host.into(),
            port,
        }
    }

    #[test]
    fn hub_qr_without_fingerprint() {
        let p = parse_ticket("https://192.168.1.212:7420/pair?code=123456").unwrap();
        assert_eq!(p.target, t("192.168.1.212", 7420));
        assert_eq!(p.code, "123456");
        assert_eq!(p.fingerprint, None);
    }

    #[test]
    fn hub_qr_with_fingerprint() {
        let fp = "ab".repeat(32);
        let p = parse_ticket(&format!("http://hub.local/pair?fp={fp}&code=000111")).unwrap();
        assert_eq!(p.target, t("hub.local", 7420));
        assert_eq!(p.fingerprint, Some([0xab; 32]));
    }

    #[test]
    fn foreign_or_broken_payloads_are_refused() {
        for bad in [
            "https://example.org/",
            "https://hub:7420/login?code=123456",
            "https://hub:7420/pair?code=12345",
            "https://hub:7420/pair?code=123456&fp=zz",
            "https://hub:0/pair?code=123456",
            "floorlight://open?room=x",
            "https://hu b/pair?code=123456",
        ] {
            assert_eq!(parse_ticket(bad), None, "{bad}");
        }
    }

    /// The hub's devices panel builds the code with `floorlight_ui::qr`; this parser reads it.
    #[test]
    fn reads_what_the_devices_panel_writes() {
        let url = floorlight_ui::qr::pair_url_with_fingerprint(
            "https://zima:7420/",
            "135790",
            &[0x3c; 32],
        );
        let p = parse_ticket(&url).unwrap();
        assert_eq!(
            (p.code.as_str(), p.fingerprint),
            ("135790", Some([0x3c; 32]))
        );
        let plain = floorlight_ui::qr::pair_url("https://zima:7420", "135790");
        assert_eq!(parse_ticket(&plain).unwrap().fingerprint, None);
    }

    #[test]
    fn authorities_with_v6_and_default_port() {
        assert_eq!(parse_authority("[fd00::1]:8000"), Some(t("fd00::1", 8000)));
        assert_eq!(parse_authority("[fd00::1]"), Some(t("fd00::1", 7420)));
        assert_eq!(parse_authority("zima"), Some(t("zima", 7420)));
        assert_eq!(parse_authority("zima:x"), None);
        assert_eq!(parse_authority(""), None);
        // an IPv6 address needs brackets: `fd00::5` is not host `fd00:` on port 5
        assert_eq!(parse_authority("fd00::5"), None);
        assert_eq!(parse_authority("fd00::5:7420"), None);
    }
}
