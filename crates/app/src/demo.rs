//! `--demo` (P8.0.2, owner decision U19): the built-in demo house with the demo source in
//! place of Home Assistant, so the app shows the design mockups' content at once (previews,
//! README screenshots). Everything the demo writes lives below its own directory
//! (`<cache>/demo/`), so it never touches the real house, settings or paired devices.

use floorlight_house::House;

use crate::config::HubConfig;
use crate::paths::Paths;

/// The demo house (`assets/demo.house.ron`).
pub const HOUSE_RON: &str = include_str!("../assets/demo.house.ron");

/// The demo source's seed: fixed, so every run shows the same values at the same time.
pub const SEED: u64 = 0x00F1_0071;

/// The demo house, parsed and validated.
pub fn house() -> Result<House, String> {
    floorlight_house::model::from_ron_str(HOUSE_RON)
        .map_err(|e| format!("the demo house is invalid: {e}"))
}

/// The demo's own directory layout below the real cache directory.
pub fn paths(real: &Paths) -> Paths {
    Paths::with_root(&real.cache_dir.join("demo"))
}

/// Writes the demo house as `houses/home.ron` (every start begins from the mockup's state)
/// and the demo dashboards into `hub.toml`. Other hub settings made in the demo (the
/// theme, for example) stay.
pub fn prepare(paths: &Paths) -> Result<(), String> {
    house()?;
    std::fs::create_dir_all(&paths.houses_dir)
        .map_err(|e| format!("cannot create {}: {e}", paths.houses_dir.display()))?;
    let home = paths.houses_dir.join("home.ron");
    std::fs::write(&home, HOUSE_RON)
        .map_err(|e| format!("cannot write {}: {e}", home.display()))?;
    let hub_toml = paths.hub_config_file();
    let mut hub = HubConfig::load(&hub_toml).map_err(|e| e.to_string())?;
    hub.ha_url = None;
    hub.house = None;
    hub.houses_dir = None;
    hub.sources.clear();
    hub.dashboards = floorlight_sources::demo::dashboards();
    // the quick access chips (P8.11.2), unless the demo's admin changed them
    if hub.quick.entities.is_empty() {
        hub.quick.entities = floorlight_sources::demo::QUICK
            .iter()
            .map(|e| (*e).to_owned())
            .collect();
    }
    hub.save(&hub_toml).map_err(|e| e.to_string())
}

/// The demo source with its values for now.
pub fn source(now_unix_ms: u64) -> floorlight_sources::demo::DemoSource {
    floorlight_sources::demo::DemoSource::new(SEED, now_unix_ms as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Preview 2: the home view shows the whole ground floor inside the 3D stage at
    /// 1440 × 900 (right of the 64-px rail, below the 56-px header, above the bottom bar),
    /// like `docs/design/ref/3d.png`.
    #[test]
    fn home_view_frames_the_whole_ground_floor() {
        let h = house().unwrap();
        let pose = floorlight_ui::app::state::home_pose(&h, 0).expect("a home view");
        let bounds = floorlight_ui::app::state::house_bounds(&h).unwrap();
        let mut cam = floorlight_render::OrbitCamera::framing(bounds);
        cam.set_pose(pose);
        let vp = glam::Vec2::new(1440.0, 900.0);
        let vpm = cam.view_proj(vp);
        let eg = &h.floors[0];
        let top = eg.elevation + eg.height;
        for &(x, y) in eg.nodes.values() {
            for z in [eg.elevation, top] {
                let p = floorlight_ui::app::state::project(vpm, glam::Vec3::new(x, y, z), vp)
                    .expect("in front of the camera");
                assert!(
                    p.x > 64.0 && p.x < 1440.0 && p.y > 56.0 && p.y < 830.0,
                    "node ({x}, {y}, {z}) at {p:?}"
                );
            }
        }
        // and nothing on the ground floor is faded by distance there (preview 2)
        let replica = floorlight_core::Replica::new();
        let mut set = floorlight_ui::overlay::OverlaySet::from_house(
            &h,
            &floorlight_ui::DeviceRegistry::builtin(),
        );
        let shown = set.update(
            &cam,
            vp,
            floorlight_ui::overlay::OverlayView {
                replica: &replica,
                density: floorlight_ui::overlay::MarkerDensity::All,
                active_floor: Some(0),
                exploded: false,
                max_dist: floorlight_ui::overlay::OVERLAY_MAX_DIST_M,
                label_dist: 50.0,
            },
        );
        assert!(!shown.is_empty());
        for p in shown {
            assert_eq!(p.alpha, 1.0, "{p:?}");
        }
    }

    /// P8.10.4: the demo house uses catalogue ids only (no old or draft ids).
    #[test]
    fn demo_house_loads_with_new_ids() {
        use floorlight_house::ObjectKind;
        use floorlight_house::presets::{CATALOGUE_IDS, PRESETS};
        let h = house().expect("valid");
        let mut n = 0;
        for o in h.floors.iter().flat_map(|f| &f.objects) {
            if let ObjectKind::Preset(id) = &o.kind {
                assert!(
                    CATALOGUE_IDS.contains(&&**id) || PRESETS.iter().any(|p| p.id == &**id),
                    "{id}"
                );
                n += 1;
            }
        }
        assert!(n >= 15, "{n} catalogue objects");
    }

    #[test]
    fn demo_house_loads_and_validates() {
        let h = house().expect("valid");
        assert_eq!(
            h.floors.len(),
            1,
            "the ground floor only (owner, 1.1.1: clearer)"
        );
        let eg = &h.floors[0];
        assert_eq!(
            eg.rooms.len(),
            6,
            "five indoor rooms plus the outdoor terrace"
        );
        assert!(eg.rooms.iter().any(|r| r.outdoor), "has an outdoor terrace");
        let lamps = h
            .floors
            .iter()
            .flat_map(|f| &f.objects)
            .filter(|o| matches!(o.kind, floorlight_house::ObjectKind::Lamp(_)))
            .count();
        assert_eq!(lamps, 10, "the ground floor's lamps");
        floorlight_house::build_geometry(&h).expect("geometry builds");
        // every bound entity is one the demo source has
        let demo = source(1_795_953_600_000);
        let mut bound: Vec<floorlight_house::Entity> = Vec::new();
        for f in &h.floors {
            bound.extend(f.objects.iter().filter_map(|o| o.entity.clone()));
            bound.extend(
                f.objects
                    .iter()
                    .filter_map(|o| o.station.as_ref())
                    .flat_map(|s| s.entities.iter().chain(&s.shown).cloned()),
            );
            bound.extend(
                f.walls
                    .iter()
                    .flat_map(|w| &w.openings)
                    .flat_map(|o| o.contact.iter().chain(o.contact_right.iter()).cloned()),
            );
            for r in &f.rooms {
                bound.extend(r.climate.iter().flat_map(|c| c.entities().cloned()));
            }
        }
        assert!(bound.len() > 25);
        for e in bound {
            assert!(
                demo.state(&e.to_ref()).is_some(),
                "{} is a demo entity",
                e.0
            );
        }
        let srv = eg
            .objects
            .iter()
            .find(|o| o.id.as_str() == "homelab")
            .unwrap();
        let dash = floorlight_sources::demo::dashboards();
        assert!(dash.server(srv.server.as_deref().unwrap()).is_some());
    }

    #[test]
    fn prepare_writes_house_and_dashboards_into_its_own_dir() {
        let root = std::env::temp_dir().join(format!("fl-demo-prepare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let real = Paths::with_root(&root);
        let demo = paths(&real);
        assert!(
            demo.config_dir.starts_with(root.join("cache")),
            "below the cache dir"
        );
        // a theme chosen in an earlier demo run stays
        std::fs::create_dir_all(&demo.config_dir).unwrap();
        std::fs::write(demo.hub_config_file(), "theme = \"dark\"\n").unwrap();
        prepare(&demo).unwrap();
        let hub = HubConfig::load(&demo.hub_config_file()).unwrap();
        assert_eq!(hub.dashboards.servers.len(), 3);
        assert!(!hub.quick.refs().is_empty(), "the quick chips");
        assert_eq!(
            hub.device_default(floorlight_protocol::FieldKey::ThemeMode),
            Some("dark")
        );
        let written = std::fs::read_to_string(demo.houses_dir.join("home.ron")).unwrap();
        assert_eq!(written, HOUSE_RON);
        assert!(
            !real.config_file().exists(),
            "the real config stays untouched"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
