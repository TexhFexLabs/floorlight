//! Hub-wide settings over the hub (P3.1.5).

mod support;

use std::time::{Duration, Instant};

use floorlight_app::config::HubConfig;
use floorlight_protocol::{ClientMsg, FieldKey, HubSettings, ServerMsg, encode};
use floorlight_testkit::{MockHubClient, http};
use support::{mock, start};

fn settings_of(c: &mut MockHubClient) -> HubSettings {
    match c
        .recv_until(|m| matches!(m, ServerMsg::HubSettings(_)))
        .unwrap()
    {
        ServerMsg::HubSettings(s) => s,
        _ => unreachable!(),
    }
}

#[test]
fn settings_never_carry_the_token() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let s = settings_of(&mut admin);
    assert!(s.has_token);
    let bytes = encode(&ServerMsg::HubSettings(s));
    let token = mock.token().as_bytes();
    assert!(
        !bytes.windows(token.len()).any(|w| w == token),
        "the HA token never leaves the core host"
    );
}

#[test]
fn non_admin_cannot_set_settings() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut controller = hub.client(&hub.controller.token);
    let mut admin = hub.client(&hub.admin.token);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let before = settings_of(&mut admin);
    let mut change = before.clone();
    change.theme = Some("evil".into());
    controller.send(&ClientMsg::SetHubSettings(change)).unwrap();
    controller.send(&ClientMsg::GetHubSettings).unwrap();
    let late = controller.drain_for(Duration::from_millis(300));
    assert!(
        !late.iter().any(|m| matches!(m, ServerMsg::HubSettings(_))),
        "{late:?}"
    );
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    assert_eq!(settings_of(&mut admin), before);
}

/// Review M4: `web = false` turns the browser client off at once: no page, no assets,
/// no browser pairing. Native pairing and sessions keep working.
#[test]
fn web_off_stops_serving_the_browser_client() {
    let mock = mock();
    let hub = start(&mock, false);
    let mut admin = hub.client(&hub.admin.token);
    let form = [("Content-Type", "application/x-www-form-urlencoded")];
    let (status, _) = http(&hub.addr, "GET", "/pair", &[], b"").unwrap();
    assert_eq!(status, 200, "on by default");

    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let mut s = settings_of(&mut admin);
    s.web = false;
    admin.send(&ClientMsg::SetHubSettings(s)).unwrap();
    assert!(!settings_of(&mut admin).web);
    for (method, path, headers, body) in [
        ("GET", "/", &[][..], &b""[..]),
        ("GET", "/pair", &[][..], b""),
        ("GET", "/auth", &[][..], b""),
        ("GET", "/sw.js", &[][..], b""),
        ("POST", "/pair", &form[..], b"code=123456&name=x"),
    ] {
        let (status, _) = http(&hub.addr, method, path, headers, body).unwrap();
        assert_eq!(status, 404, "{method} {path}");
    }
    // the native client still pairs and connects
    admin
        .send(&ClientMsg::IssueCode {
            role: floorlight_protocol::Role::Viewer,
        })
        .unwrap();
    let ServerMsg::PairCode { code, .. } = admin
        .recv_until(|m| matches!(m, ServerMsg::PairCode { .. }))
        .unwrap()
    else {
        unreachable!()
    };
    let res = floorlight_testkit::pair(
        &hub.addr,
        &floorlight_protocol::PairRequest {
            fp_proof: Some(support::plain_proof(&code)),
            code,
            name: "native".into(),
        },
    )
    .expect("native pairing");
    let _ = hub.client(&res.token);
}

#[test]
fn settings_save_but_never_redirect_the_token() {
    let first = mock();
    let second = mock();
    let hub = start(&first, false);
    let mut admin = hub.client(&hub.admin.token);
    admin.send(&ClientMsg::GetHubSettings).unwrap();
    let mut s = settings_of(&mut admin);
    let url = s.ha_url.clone();
    s.theme = Some("dark".into());
    admin.send(&ClientMsg::SetHubSettings(s.clone())).unwrap();
    assert_eq!(settings_of(&mut admin).theme.as_deref(), Some("dark"));
    let saved = HubConfig::load(&hub.dir.join("hub.toml")).unwrap();
    assert_eq!(saved.device_default(FieldKey::ThemeMode), Some("dark"));

    // review I1: an admin (here not even on a secure transport) cannot point the hub at
    // another host: the stored HA token would go there in the auth message
    s.ha_url = Some(second.url.clone().into());
    admin.send(&ClientMsg::SetHubSettings(s)).unwrap();
    assert_eq!(
        settings_of(&mut admin).ha_url,
        url,
        "the URL did not change"
    );
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline {
        assert_eq!(second.connection_count(), 0, "the token never left");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// P4.4.3: viewer gets `Dashboards` after hello, cannot change them; admin's change is
/// saved to `hub.toml` (`[[dashboards.servers]]`) and broadcast to everyone.
#[test]
fn dashboards_reach_every_role_but_only_admin_sets_them() {
    use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
    use floorlight_protocol::{EntityRef, SourceId};

    let mock = mock();
    let hub = start(&mock, false);
    let mut viewer = MockHubClient::connect_hello(&hub.url, Some(&hub.viewer.token)).unwrap();
    let first = viewer
        .recv_until(|m| matches!(m, ServerMsg::Dashboards(_)))
        .expect("viewer gets Dashboards after hello");
    assert_eq!(first, ServerMsg::Dashboards(Dashboards::default()));
    let _ = viewer
        .recv_until(|m| matches!(m, ServerMsg::Snapshot { .. }))
        .expect("snapshot");
    let mut admin = hub.client(&hub.admin.token);

    let dash = Dashboards {
        servers: vec![ServerDash {
            id: "zimaboard".into(),
            name: "ZimaBoard".into(),
            tiles: vec![Tile::new(
                Metric::CpuPercent,
                vec![EntityRef::new(SourceId(0), "sensor.zima_cpu")],
            )],
        }],
    };

    // viewer is refused
    viewer
        .send(&ClientMsg::SetDashboards(dash.clone()))
        .unwrap();
    let late = viewer.drain_for(Duration::from_millis(250));
    assert!(
        !late.iter().any(|m| matches!(m, ServerMsg::Dashboards(_))),
        "{late:?}"
    );

    // admin saves and broadcasts
    admin.send(&ClientMsg::SetDashboards(dash.clone())).unwrap();
    let got_v = viewer
        .recv_until(|m| matches!(m, ServerMsg::Dashboards(_)))
        .expect("viewer receives broadcast");
    let got_a = admin
        .recv_until(|m| matches!(m, ServerMsg::Dashboards(_)))
        .expect("admin receives broadcast");
    assert_eq!(got_v, ServerMsg::Dashboards(dash.clone()));
    assert_eq!(got_a, ServerMsg::Dashboards(dash.clone()));

    let hub_toml = hub.dir.join("hub.toml");
    let raw = std::fs::read_to_string(&hub_toml).unwrap();
    assert!(raw.contains("[[dashboards.servers]]"), "{raw}");
    let saved = HubConfig::load(&hub_toml).unwrap();
    assert_eq!(saved.dashboards, dash);

    // a new viewer session gets the saved dashboards right after hello
    let mut viewer2 = MockHubClient::connect_hello(&hub.url, Some(&hub.viewer.token)).unwrap();
    let hello_dash = viewer2
        .recv_until(|m| matches!(m, ServerMsg::Dashboards(_)))
        .expect("new viewer gets saved dashboards");
    assert_eq!(hello_dash, ServerMsg::Dashboards(dash));
}

/// P8.1.1 (ADR 0041): a hub.toml from before phase 8 that names "Blueprint dark" starts in
/// Blueprint Nacht, and the migrated name is saved.
#[test]
fn old_blueprint_theme_setting_is_migrated() {
    let mock = mock();
    let hub = support::start_with_config(
        &mock,
        HubConfig {
            device_defaults: [
                ("theme_dark".to_owned(), "Blueprint dark".to_owned()),
                ("theme_light".to_owned(), "Blueprint light".to_owned()),
            ]
            .into(),
            ..HubConfig::default()
        },
        "",
    );
    let mut c = MockHubClient::connect_hello(&hub.url, Some(&hub.viewer.token)).unwrap();
    let theme = c
        .recv_until(|m| matches!(m, ServerMsg::Theme(_)))
        .expect("theme");
    let ServerMsg::Theme(spec) = theme else {
        unreachable!()
    };
    assert_eq!(&*spec.default_dark, "Blueprint Nacht");
    assert_eq!(&*spec.default_light, "Papier");
    let saved = HubConfig::load(&hub.dir.join("hub.toml")).unwrap();
    assert_eq!(
        saved.device_default(FieldKey::ThemeDark),
        Some("Blueprint Nacht")
    );
    assert_eq!(saved.device_default(FieldKey::ThemeLight), Some("Papier"));
}
