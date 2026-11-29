//! The credential guard: which connections may submit HA credentials (P3.1.6, review
//! focus 3: a reverse proxy on the hub machine).
#![cfg(feature = "server")]

use std::net::IpAddr;

use axum::http::{HeaderMap, HeaderValue};
use floorlight_hub::server::Transport;

fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut h = HeaderMap::new();
    for (k, v) in pairs {
        h.insert(*k, HeaderValue::from_static(v));
    }
    h
}

/// name, TLS, peer, headers, credentials allowed
type Row = (
    &'static str,
    bool,
    IpAddr,
    &'static [(&'static str, &'static str)],
    bool,
);

#[test]
fn guard() {
    let lo: IpAddr = "127.0.0.1".parse().unwrap();
    let lo6: IpAddr = "::1".parse().unwrap();
    let lan: IpAddr = "192.168.1.5".parse().unwrap();
    const XFF: (&str, &str) = ("x-forwarded-for", "192.168.1.20");
    const HTTPS: (&str, &str) = ("x-forwarded-proto", "https");
    let table: &[Row] = &[
        ("TLS", true, lan, &[], true),
        ("plain loopback, no headers", false, lo, &[], true),
        ("plain IPv6 loopback", false, lo6, &[], true),
        ("plain loopback + X-Forwarded-For", false, lo, &[XFF], false),
        (
            "loopback + XFF + X-Forwarded-Proto: https",
            false,
            lo,
            &[XFF, HTTPS],
            true,
        ),
        ("plain LAN", false, lan, &[], false),
        (
            "plain LAN + X-Forwarded-Proto: https (ignored)",
            false,
            lan,
            &[HTTPS],
            false,
        ),
    ];
    for (name, tls, peer, h, allowed) in table {
        let mut map = HeaderMap::new();
        for (k, v) in *h {
            map.insert(*k, HeaderValue::from_str(v).unwrap());
        }
        let t = Transport::of(*tls, *peer, &map);
        assert_eq!(t.credentials_allowed(), *allowed, "{name}: {t:?}");
    }
    // the split itself
    let t = Transport::of(false, lo, &headers(&[XFF]));
    assert!(!t.local && !t.secure);
    let t = Transport::of(false, lo, &headers(&[]));
    assert!(t.local && !t.secure);
}
