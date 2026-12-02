//! F9: at its first start the add-on shows itself in HA's sidebar ("Show in sidebar" on) by
//! setting its own `ingress_panel` through the Supervisor API, once; an existing install
//! keeps its choice (review I2); a busy Supervisor is asked again (review M5).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use floorlight_app::addon::{
    PANEL_MARKER, Sidebar, ensure_sidebar_panel, has_floorlight_data, sidebar_with_retries,
};
use floorlight_app::paths::Paths;
use floorlight_ha::Token;

/// One recorded request: method and path, headers (lower-case names), body.
type Seen = Arc<Mutex<Vec<(String, Vec<(String, String)>, String)>>>;

/// A tiny HTTP server that answers the n-th request with `statuses[n]` (the last one
/// repeats) and records every request.
fn mock_supervisor(statuses: &[u16]) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let rec = seen.clone();
    let statuses = statuses.to_vec();
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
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
            let status = statuses[n.min(statuses.len() - 1)];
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
    let (base, seen) = mock_supervisor(&[200]);
    let data = temp_data("once");
    let token = Token::new("sup-token");
    assert_eq!(
        ensure_sidebar_panel(&base, &token, &data, false),
        Ok(Sidebar::TurnedOn)
    );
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
    assert_eq!(
        ensure_sidebar_panel(&base, &token, &data, false),
        Ok(Sidebar::AlreadyDone)
    );
    assert_eq!(seen.lock().unwrap().len(), 1, "asked only once");
    let _ = std::fs::remove_dir_all(&data);
}

/// Review I2: an install from before 1.1 keeps its sidebar choice: the marker is written
/// without asking the Supervisor.
#[test]
fn an_existing_install_keeps_its_sidebar_choice() {
    let (base, seen) = mock_supervisor(&[200]);
    let data = temp_data("existing");
    let paths = Paths::with_root(&data);
    assert!(!has_floorlight_data(&paths), "a fresh data dir");
    std::fs::create_dir_all(&paths.houses_dir).unwrap();
    std::fs::write(paths.houses_dir.join("home.ron"), "House()").unwrap();
    assert!(has_floorlight_data(&paths), "a house from 1.0");
    let token = Token::new("sup-token");
    assert_eq!(
        ensure_sidebar_panel(&base, &token, &data, true),
        Ok(Sidebar::KeptExisting)
    );
    assert!(
        seen.lock().unwrap().is_empty(),
        "the Supervisor is not asked"
    );
    assert!(data.join(PANEL_MARKER).exists());
    let _ = std::fs::remove_dir_all(&data);
    // hub files alone count too
    let data = temp_data("existing-hub");
    let paths = Paths::with_root(&data);
    std::fs::create_dir_all(&paths.config_dir).unwrap();
    std::fs::write(paths.hub_config_file(), "").unwrap();
    assert!(has_floorlight_data(&paths));
    let _ = std::fs::remove_dir_all(&data);
}

/// Review M5: a Supervisor that is still starting (5xx) is asked again after a pause;
/// the marker is written once it answers.
#[test]
fn a_busy_supervisor_is_asked_again() {
    let (base, seen) = mock_supervisor(&[503, 502, 200]);
    let data = temp_data("busy");
    let token = Token::new("sup-token");
    let delays = [Duration::from_millis(5); 4];
    assert_eq!(
        sidebar_with_retries(&base, &token, &data, false, &delays),
        Ok(Sidebar::TurnedOn)
    );
    assert_eq!(seen.lock().unwrap().len(), 3);
    assert!(data.join(PANEL_MARKER).exists());
    let _ = std::fs::remove_dir_all(&data);
}

/// A refusal (4xx) is final for this start: no more attempts, no marker, so the next
/// start tries again.
#[test]
fn a_refused_call_is_not_retried_but_tried_at_the_next_start() {
    let (base, seen) = mock_supervisor(&[403]);
    let data = temp_data("refused");
    let token = Token::new("sup-token");
    let delays = [Duration::from_millis(5); 4];
    let err = sidebar_with_retries(&base, &token, &data, false, &delays).unwrap_err();
    assert!(!err.retry, "{err:?}");
    assert_eq!(seen.lock().unwrap().len(), 1, "no retry after a 403");
    assert!(!data.join(PANEL_MARKER).exists(), "no marker: try again");
    // retries give up after the given pauses
    let (base, seen) = mock_supervisor(&[500]);
    assert!(sidebar_with_retries(&base, &token, &data, false, &delays).is_err());
    assert_eq!(seen.lock().unwrap().len(), 5, "one try plus four retries");
    let _ = std::fs::remove_dir_all(&data);
}
