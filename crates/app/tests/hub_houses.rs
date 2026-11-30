//! The active house picker (P7.6.3): an admin switches the house the hub serves.

mod support;

use std::time::Duration;

use floorlight_app::config::HubConfig;
use floorlight_protocol::{ClientMsg, HubSettings, ServerMsg};
use floorlight_testkit::MockHubClient;
use support::{MINIMAL, mock, start};

fn settings_of(c: &mut MockHubClient) -> HubSettings {
    match c
        .recv_until(|m| matches!(m, ServerMsg::HubSettings(_)))
        .unwrap()
    {
        ServerMsg::HubSettings(s) => s,
        _ => unreachable!(),
    }
}

/// Writes `flat.ron` and `home.ron` into the hub's houses folder.
fn houses(dir: &std::path::Path) -> std::path::PathBuf {
    let h = dir.join("houses");
    std::fs::create_dir_all(&h).unwrap();
    std::fs::write(h.join("home.ron"), MINIMAL).unwrap();
    std::fs::write(
        h.join("flat.ron"),
        MINIMAL.replace("\"Minimal\"", "\"Flat\""),
    )
    .unwrap();
    h
}

fn house_doc(c: &mut MockHubClient) -> (u64, Box<str>) {
    match c
        .recv_until(|m| matches!(m, ServerMsg::House { .. }))
        .unwrap()
    {
        ServerMsg::House { rev, doc } => (rev, doc),
        _ => unreachable!(),
    }
}

#[test]
fn switching_house_broadcasts_replacement() {
    let mock = mock();
    let hub = start(&mock, true);
    let dir = houses(&hub.dir);
    let mut admin = hub.client(&hub.admin.token);
    let mut viewer = hub.client(&hub.viewer.token);
    viewer.send(&ClientMsg::GetHouse).unwrap();
    let (old_rev, _) = house_doc(&mut viewer);
    let local = hub.local.as_ref().unwrap();
    local
        .send(ClientMsg::Hello {
            version: floorlight_protocol::PROTOCOL_VERSION,
        })
        .unwrap();

    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let s = settings_of(&mut admin);
    assert_eq!(
        s.houses,
        vec!["flat".into(), "home".into()] as Vec<Box<str>>
    );

    admin
        .send(&ClientMsg::SelectHouse {
            stem: "flat".into(),
        })
        .unwrap();
    // every session, also one that did not ask, gets the new house as a new revision
    let (rev, doc) = house_doc(&mut viewer);
    assert!(rev > old_rev, "{rev} > {old_rev}");
    assert!(doc.contains("\"Flat\""), "{doc}");
    let s = settings_of(&mut admin);
    assert_eq!(s.house.as_deref(), Some("flat"));

    // the in-process UI (hub+app) gets it too
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut seen = false;
    while std::time::Instant::now() < deadline && !seen {
        while let Some(m) = local.try_recv() {
            seen |= matches!(&m, ServerMsg::House { doc, .. } if doc.contains("\"Flat\""));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(seen, "the local UI shows the new house");

    // hub.toml remembers it for the next start
    let cfg = HubConfig::load(&hub.dir.join("hub.toml")).unwrap();
    assert_eq!(cfg.house.as_deref(), Some(dir.join("flat.ron").as_path()));

    // a save on the new house goes to its file, not to the old one
    admin
        .send(&ClientMsg::SaveHouse {
            base_revision: rev,
            doc: doc.replace("\"Flat\"", "\"Flat 2\"").into(),
        })
        .unwrap();
    admin
        .recv_until(|m| matches!(m, ServerMsg::SaveResult { .. }))
        .unwrap();
    let flat = std::fs::read_to_string(dir.join("flat.ron")).unwrap();
    assert!(flat.contains("Flat 2"), "{flat}");
    let home = std::fs::read_to_string(&hub.house_file).unwrap();
    assert!(!home.contains("Flat"), "the old house is untouched");
}

#[test]
fn unknown_house_is_refused() {
    let mock = mock();
    let hub = start(&mock, false);
    houses(&hub.dir);
    let mut admin = hub.client(&hub.admin.token);
    let mut viewer = hub.client(&hub.viewer.token);
    viewer.send(&ClientMsg::GetHouse).unwrap();
    let (rev, _) = house_doc(&mut viewer);
    for stem in ["attic", "../home", "", "flat.ron"] {
        admin
            .send(&ClientMsg::SelectHouse { stem: stem.into() })
            .unwrap();
        match admin
            .recv_until(|m| matches!(m, ServerMsg::HouseRefused(_)))
            .unwrap()
        {
            ServerMsg::HouseRefused(n) => assert_eq!(&*n.key, "house-unknown", "{stem}"),
            _ => unreachable!(),
        }
    }
    let late = viewer.drain_for(Duration::from_millis(300));
    assert!(
        !late
            .iter()
            .any(|m| matches!(m, ServerMsg::House { .. } | ServerMsg::HouseRevision { .. })),
        "nothing changed: {late:?}"
    );
    // still the same house, and the hub still works
    viewer.send(&ClientMsg::GetHouse).unwrap();
    assert_eq!(house_doc(&mut viewer).0, rev);

    // a viewer may not switch at all
    viewer
        .send(&ClientMsg::SelectHouse {
            stem: "flat".into(),
        })
        .unwrap();
    viewer
        .recv_until(|m| matches!(m, ServerMsg::Refused { what } if &**what == "select-house"))
        .unwrap();
}
