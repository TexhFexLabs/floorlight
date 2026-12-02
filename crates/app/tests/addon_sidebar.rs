//! F9: at its first start the add-on shows itself in HA's sidebar ("Show in sidebar" on) by
//! setting its own `ingress_panel` through the Supervisor API, once.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use floorlight_app::addon::{PANEL_MARKER, ensure_sidebar_panel};
use floorlight_ha::Token;

/// One recorded request: method and path, headers (lower-case names), body.
type Seen = Arc<Mutex<Vec<(String, Vec<(String, String)>, String)>>>;

/// A tiny HTTP server that answers every request with `status` and records it.
fn mock_supervisor(status: u16) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let rec = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut r = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            let mut headers = Vec::new();
            let mut len = 0;
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                let (k, v) = (k.trim().to_lowercase(), v.trim().to_owned());
                if k == "content-length" {
                    len = v.parse().unwrap();
                }
                headers.push((k, v));
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            let request = line
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            rec.lock()
                .unwrap()
                .push((request, headers, String::from_utf8(body).unwrap()));
            let answer = r#"{"result":"ok","data":{}}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    (base, seen)
}

fn temp_data(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("fl-addon-sidebar-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn first_start_turns_the_sidebar_panel_on_once() {
    let (base, seen) = mock_supervisor(200);
    let data = temp_data("once");
    let token = Token::new("sup-token");
    assert_eq!(ensure_sidebar_panel(&base, &token, &data), Ok(true));
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        let (request, headers, body) = &seen[0];
        assert_eq!(request, "POST /addons/self/options");
        assert!(
            headers
                .iter()
                .any(|(k, v)| k == "authorization" && v == "Bearer sup-token"),
            "{headers:?}"
        );
        let json: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(json, serde_json::json!({ "ingress_panel": true }));
    }
    assert!(data.join(PANEL_MARKER).exists(), "marker written");
    // the next start leaves the user's choice alone
    assert_eq!(ensure_sidebar_panel(&base, &token, &data), Ok(false));
    assert_eq!(seen.lock().unwrap().len(), 1, "asked only once");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_refused_call_is_retried_at_the_next_start() {
    let (base, seen) = mock_supervisor(403);
    let data = temp_data("refused");
    let token = Token::new("sup-token");
    assert!(ensure_sidebar_panel(&base, &token, &data).is_err());
    assert!(!data.join(PANEL_MARKER).exists(), "no marker: try again");
    assert!(ensure_sidebar_panel(&base, &token, &data).is_err());
    assert_eq!(seen.lock().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&data);
}
