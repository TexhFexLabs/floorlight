//! The notifications UI (P8.5.2, ADR 0043): the bell's count, the list, a click flies to
//! the object or opens the dashboard, "Hide" is local until the key changes.

mod common;

use common::*;
use floorlight_protocol::dash::{Dashboards, Metric, ServerDash, Tile};
use floorlight_protocol::{Alert, AlertRule, AlertSeverity, ServerMsg};
use floorlight_ui::alerts_ui::{AlertsUi, badge_count};
use floorlight_ui::app::page::Page;

fn alert(key: &str, sev: AlertSeverity, rule: AlertRule, entity: &str) -> Alert {
    Alert {
        key: key.into(),
        severity: sev,
        rule,
        entity: eref(entity),
        object: None,
        server: None,
        since_ms: 1,
        value: None,
    }
}

#[test]
fn badge_counts_warnings_or_else_all() {
    let notice = alert(
        "a",
        AlertSeverity::Notice,
        AlertRule::Open,
        "binary_sensor.a",
    );
    let warn = alert(
        "b",
        AlertSeverity::Warning,
        AlertRule::Threshold,
        "sensor.b",
    );
    let hidden = AlertsUi::default();
    assert_eq!(badge_count(&[notice.clone(), warn.clone()], &hidden), 1);
    assert_eq!(badge_count(&[notice.clone(), notice.clone()], &hidden), 2);
    assert_eq!(badge_count(&[], &hidden), 0);
}

#[test]
fn hide_is_local_until_key_changes() {
    let a1 = alert(
        "open:0:door:100",
        AlertSeverity::Notice,
        AlertRule::Open,
        "binary_sensor.d",
    );
    let b = alert(
        "battery:0:x:low",
        AlertSeverity::Notice,
        AlertRule::Battery,
        "sensor.x",
    );
    let mut ui = AlertsUi::default();
    ui.hide(&a1.key);
    let list = [a1.clone(), b.clone()];
    ui.prune(&list);
    let shown: Vec<_> = ui.visible(&list).map(|a| a.key.clone()).collect();
    assert_eq!(shown, vec![b.key.clone()]);
    // the door closed and opened again: a new episode, a new key
    let a2 = alert(
        "open:0:door:900",
        AlertSeverity::Notice,
        AlertRule::Open,
        "binary_sensor.d",
    );
    let list = [a2.clone(), b.clone()];
    ui.prune(&list);
    assert_eq!(ui.visible(&list).count(), 2);
}

fn shell_with_alerts(
    alerts: Vec<Alert>,
) -> (
    floorlight_ui::app::shell::Shell,
    floorlight_core::ServerEnd,
    FakeHost,
) {
    let (mut shell, server, mut host) = shell_with(
        minimal_house(),
        (1440, 900),
        vec![(eref("light.demo"), state("unavailable", &[]))],
        "en",
    );
    server
        .send(ServerMsg::Dashboards(Dashboards {
            servers: vec![ServerDash {
                id: "zima".into(),
                name: "ZimaBoard".into(),
                tiles: vec![Tile::new(Metric::CpuPercent, vec![eref("sensor.cpu")])],
            }],
        }))
        .unwrap();
    server.send(ServerMsg::Alerts(alerts)).unwrap();
    shell.wake(1, &mut host);
    settle(&mut shell, &mut host);
    (shell, server, host)
}

/// Opens the bell's list; returns the pass after it.
fn open_bell(
    shell: &mut floorlight_ui::app::shell::Shell,
    host: &mut FakeHost,
) -> egui::FullOutput {
    shell.ui_pass_for_test(48, host);
    let bell = shell.ui.bell_rect.expect("the bell").center();
    click(shell, host, bell, 64);
    shell.ui_pass_for_test(100, host);
    shell.ui_pass_for_test(120, host)
}

#[test]
fn bell_count_matches() {
    let warn = Alert {
        server: Some("zima".into()),
        value: Some(97.0),
        ..alert(
            "t",
            AlertSeverity::Critical,
            AlertRule::Threshold,
            "sensor.cpu",
        )
    };
    let notice = alert(
        "u",
        AlertSeverity::Notice,
        AlertRule::Unavailable,
        "light.demo",
    );
    let (mut shell, _s, mut host) = shell_with_alerts(vec![warn, notice]);
    let out = shell.ui_pass_for_test(48, &mut host);
    let t = texts(&out);
    assert!(t.iter().any(|x| x == "1"), "badge: {t:?}");
    // the title block line: two notices, one of them a warning
    assert!(
        t.iter().any(|x| x == "2 notices, 1 warning"),
        "title line: {t:?}"
    );
    let out = open_bell(&mut shell, &mut host);
    let t = texts(&out);
    assert!(
        t.iter().any(|x| x.starts_with("light.demo unavailable")),
        "list: {t:?}"
    );
}

#[test]
fn click_alert_flies_to_object() {
    let a = Alert {
        object: Some("lamp1".into()),
        ..alert(
            "u",
            AlertSeverity::Notice,
            AlertRule::Unavailable,
            "light.demo",
        )
    };
    let (mut shell, _s, mut host) = shell_with_alerts(vec![a]);
    let before = shell.state.camera.pose().target;
    let out = open_bell(&mut shell, &mut host);
    let row = texts(&out)
        .into_iter()
        .find(|x| x.starts_with("light.demo unavailable"))
        .expect("the row");
    let at = text_pos(&out, &row).unwrap();
    click(&mut shell, &mut host, at, 200);
    assert_eq!(
        shell.ui.panel.as_ref().map(|p| p.object.as_str()),
        Some("lamp1")
    );
    assert!(!shell.ui.alerts.open, "the list closes");
    for t in 0..40 {
        shell.ui_pass_for_test(260 + t * 16, &mut host);
        shell.timer(260 + t * 16, &mut host);
    }
    let after = shell.state.camera.pose().target;
    let lamp = glam::Vec3::new(4.2, 3.2, 0.8);
    assert!(
        after.distance(lamp) < before.distance(lamp),
        "the camera flies: {before:?} → {after:?}"
    );
}

#[test]
fn threshold_alert_opens_dashboard() {
    let a = Alert {
        server: Some("zima".into()),
        value: Some(97.0),
        ..alert(
            "t",
            AlertSeverity::Critical,
            AlertRule::Threshold,
            "sensor.cpu",
        )
    };
    let (mut shell, _s, mut host) = shell_with_alerts(vec![a]);
    let out = open_bell(&mut shell, &mut host);
    let row = texts(&out)
        .into_iter()
        .find(|x| x.starts_with("ZimaBoard"))
        .expect("the threshold row");
    let at = text_pos(&out, &row).unwrap();
    click(&mut shell, &mut host, at, 200);
    shell.ui_pass_for_test(260, &mut host);
    assert_eq!(shell.ui.page, Page::Dashboard);
}

/// P10.6.4: "Warnings" drops notices from the badge, the list and the title line.
#[test]
fn warning_up_hides_notices_everywhere() {
    use floorlight_ui::alerts_ui::{AlertShow, counts};
    let alerts = vec![
        alert(
            "n",
            AlertSeverity::Notice,
            AlertRule::Open,
            "binary_sensor.a",
        ),
        alert(
            "w",
            AlertSeverity::Warning,
            AlertRule::Open,
            "binary_sensor.b",
        ),
    ];
    let mut ui = AlertsUi::default();
    ui.show = AlertShow::WarningUp;
    assert_eq!(ui.visible(&alerts).count(), 1);
    assert_eq!(counts(&alerts, &ui), (1, 1));
    assert_eq!(badge_count(&alerts, &ui), 1);
    ui.show = AlertShow::All;
    assert_eq!(counts(&alerts, &ui), (2, 1));
}

/// P10.6.4: "None" leaves no badge, no title line and no list entries.
#[test]
fn none_hides_badge_and_line() {
    use floorlight_ui::alerts_ui::{AlertShow, counts, worst_color};
    let alerts = vec![alert(
        "c",
        AlertSeverity::Critical,
        AlertRule::Open,
        "binary_sensor.c",
    )];
    let mut ui = AlertsUi::default();
    ui.show = AlertShow::None;
    assert_eq!(badge_count(&alerts, &ui), 0);
    assert_eq!(counts(&alerts, &ui), (0, 0));
    assert!(worst_color(&alerts, &ui, &floorlight_ui::ds::Tokens::fallback()).is_none());
}
