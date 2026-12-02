//! `GET/PUT /api/house` (P8.H.1): read the house with any device token, replace it with an
//! admin token. Scripts and the AI floor-plan skill use it.

mod support;

use std::io::{Read, Write};

use floorlight_house::model::{from_ron_str, to_ron_string};
use floorlight_protocol::ServerMsg;
use floorlight_testkit::MockHubClient;
use support::{MINIMAL, mock, start};

/// One plain-HTTP request (the hub serves HTTP and TLS on one port); `(status, body)`.
fn http(addr: &str, method: &str, token: Option<&str>, body: &[u8]) -> (u16, String) {
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    let mut req = format!(
        "{method} /api/house HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(t) = token {
        req.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).unwrap();
    // a refused upload may close before the whole body is read
    let _ = s.write_all(body);
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).into_owned();
    let status = text
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map_or(String::new(), |(_, b)| b.to_owned());
    (status, body)
}

fn renamed(name: &str) -> String {
    let mut h = from_ron_str(MINIMAL).unwrap();
    h.name = name.into();
    to_ron_string(&h)
}

#[test]
fn get_and_put_house() {
    let mock = mock();
    let hub = start(&mock, false);
    // any paired device reads it
    let (status, body) = http(&hub.addr, "GET", Some(&hub.viewer.token), b"");
    assert_eq!(status, 200, "{body}");
    assert!(from_ron_str(&body).is_ok(), "{body}");
    // no token, an unknown token
    assert_eq!(http(&hub.addr, "GET", None, b"").0, 401);
    assert_eq!(http(&hub.addr, "GET", Some("nope"), b"").0, 401);
    // writing needs an admin
    let new = renamed("From the API");
    assert_eq!(
        http(
            &hub.addr,
            "PUT",
            Some(&hub.controller.token),
            new.as_bytes()
        )
        .0,
        403
    );
    // a broken file is refused with the reason
    let (status, body) = http(&hub.addr, "PUT", Some(&hub.admin.token), b"(floors: [");
    assert_eq!(status, 400, "{body}");
    assert!(!body.is_empty());
    // a connected app gets the new house at once
    let mut app = MockHubClient::connect_hello(&hub.url, Some(&hub.viewer.token)).unwrap();
    app.recv_until(|m| matches!(m, ServerMsg::House { .. }))
        .unwrap();
    let (status, body) = http(&hub.addr, "PUT", Some(&hub.admin.token), new.as_bytes());
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"rev\""), "{body}");
    let ServerMsg::House { doc, .. } = app
        .recv_until(|m| matches!(m, ServerMsg::House { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    assert_eq!(&*from_ron_str(&doc).unwrap().name, "From the API");
    let on_disk = std::fs::read_to_string(&hub.house_file).unwrap();
    assert_eq!(&*from_ron_str(&on_disk).unwrap().name, "From the API");
    // too large
    let big = vec![b' '; 5 * 1024 * 1024];
    assert_eq!(http(&hub.addr, "PUT", Some(&hub.admin.token), &big).0, 413);
}
