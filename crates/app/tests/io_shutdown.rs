//! The I/O thread handles the UI's last messages before it stops (review I4).

mod support;

use std::net::TcpListener;
use std::sync::Arc;

use floorlight_app::house_host::HouseHost;
use floorlight_app::io_thread::{IoConfig, IoParts, IoThread, IoWake};
use floorlight_core::{IN_PROC_CAPACITY, in_proc_pair};
use floorlight_ha::Token;
use floorlight_house::model::{from_ron_str, to_ron_string};
use floorlight_protocol::{ClientMsg, PROTOCOL_VERSION};
use support::{MINIMAL, NoWake};

/// Home Assistant is unreachable (a listener that never answers the handshake), so the
/// loop is busy connecting when the window closes. The save sent on close still lands.
#[test]
fn the_save_on_close_lands_while_ha_hangs() {
    let dir = std::env::temp_dir().join(format!("fl-io-stop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let house_file = dir.join("home.ron");
    std::fs::write(&house_file, MINIMAL).unwrap();
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let ha_url = format!("ws://{}/api/websocket", silent.local_addr().unwrap());

    let wake = IoWake::new();
    let (server, client) = in_proc_pair(wake.clone(), Arc::new(NoWake), IN_PROC_CAPACITY);
    let house = HouseHost::open(&house_file, &dir.join("backups")).unwrap();
    let rev = house.rev();
    let io = IoThread::spawn_with(
        IoConfig {
            ha_url,
            token: Token::new("t"),
            ca_file: None,
            refresh: None,
        },
        IoParts {
            local: Some(server),
            hub: None,
            house: Some(house),
            settings: None,
            demo: None,
        },
        wake,
    )
    .expect("io thread");
    // let the loop reach the hanging connect
    std::thread::sleep(std::time::Duration::from_millis(200));

    let mut h = from_ron_str(MINIMAL).unwrap();
    h.name = "Saved on close".into();
    client
        .send(ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        })
        .unwrap();
    client
        .send(ClientMsg::SaveHouse {
            base_revision: rev,
            doc: to_ron_string(&h).into(),
        })
        .unwrap();
    io.shutdown();

    let on_disk = from_ron_str(&std::fs::read_to_string(&house_file).unwrap()).unwrap();
    assert_eq!(on_disk.name, "Saved on close");
    let _ = std::fs::remove_dir_all(&dir);
    drop(silent);
}
