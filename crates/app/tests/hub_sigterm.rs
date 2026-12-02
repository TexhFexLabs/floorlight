//! The headless hub ends cleanly on SIGTERM (the add-on's stop, systemd): exit code 0
//! within a few seconds. As PID 1 in the add-on container a process without a handler
//! ignores SIGTERM and is killed after 10 s (exit 137, seen at rc.8).
#![cfg(unix)]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn headless_hub_exits_cleanly_on_sigterm() {
    let root = std::env::temp_dir().join(format!("fl-sigterm-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut child = Command::new(env!("CARGO_BIN_EXE_floorlight"))
        .args(["--role", "hub", "--demo", "--port", &port.to_string()])
        .env("HOME", &root)
        .env("XDG_CONFIG_HOME", root.join(".config"))
        .env("XDG_CACHE_HOME", root.join(".cache"))
        .env("XDG_DATA_HOME", root.join(".local/share"))
        .env_remove("FLOORLIGHT_CREDENTIALS")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // until the hub listens
    let up = Instant::now() + Duration::from_secs(20);
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < up, "the hub did not start");
        assert!(child.try_wait().unwrap().is_none(), "the hub exited early");
        std::thread::sleep(Duration::from_millis(100));
    }
    let status = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let deadline = Instant::now() + Duration::from_secs(5);
    let code = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("still running 5 s after SIGTERM");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(code.code(), Some(0), "{code:?}");
}
