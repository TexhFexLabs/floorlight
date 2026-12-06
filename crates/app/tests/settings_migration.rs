//! Migrating `standalone` settings to the hub split (P3.1.5).

use floorlight_app::config::{DeviceConfig, HubConfig, split_settings};

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("fl-settings-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const OLD: &str = r#"ha_url = "ws://ha.local:8123/api/websocket"
house = "/home/me/.config/floorlight/houses/home.ron"
language = "de"
quality = "high"

[touch_editor]
pin = "sha256$00$11"

[thresholds]
co2_ppm = 1200
"#;

#[test]
fn standalone_to_hub_keeps_everything() {
    let d = dir("split");
    let config = d.join("config.toml");
    let hub = d.join("hub.toml");
    std::fs::write(&config, OLD).unwrap();
    let backup = split_settings(&config, &hub, 1_764_400_000)
        .unwrap()
        .expect("it split");
    assert_eq!(backup, d.join("config.toml.bak-1764400000"));
    assert_eq!(
        std::fs::read_to_string(&backup).unwrap(),
        OLD,
        "byte-identical backup"
    );

    let h = HubConfig::load(&hub).unwrap();
    assert_eq!(
        h.ha_url.as_deref(),
        Some("ws://ha.local:8123/api/websocket")
    );
    assert!(h.house.is_some());
    assert_eq!(
        h.thresholds.get("co2_ppm").and_then(|v| v.as_integer()),
        Some(1200)
    );

    let c = DeviceConfig::load(&config).unwrap();
    assert_eq!(c.touch_pin(), Some("sha256$00$11"));
    let text = std::fs::read_to_string(&config).unwrap();
    assert!(text.contains("language = \"de\"") && text.contains("quality = \"high\""));
    assert!(
        !text.contains("ha_url") && !text.contains("thresholds"),
        "{text}"
    );

    // a second start does nothing
    assert_eq!(split_settings(&config, &hub, 1_764_400_001).unwrap(), None);
    // and both files load the same values again
    assert_eq!(HubConfig::load(&hub).unwrap(), h);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_device_only_config_is_left_alone() {
    let d = dir("device");
    let config = d.join("config.toml");
    std::fs::write(&config, "language = \"en\"\n").unwrap();
    assert_eq!(
        split_settings(&config, &d.join("hub.toml"), 1).unwrap(),
        None
    );
    assert!(!d.join("hub.toml").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn hub_config_keeps_unknown_keys() {
    let d = dir("unknown");
    let hub = d.join("hub.toml");
    std::fs::write(&hub, "web = false\nfuture_key = 3\n").unwrap();
    let mut h = HubConfig::load(&hub).unwrap();
    assert_eq!(h.web, Some(false));
    h.set_device_default(floorlight_protocol::FieldKey::ThemeMode, Some("dark"));
    h.save(&hub).unwrap();
    let text = std::fs::read_to_string(&hub).unwrap();
    assert!(
        text.contains("future_key = 3") && text.contains("theme_mode = \"dark\""),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&d);
}
