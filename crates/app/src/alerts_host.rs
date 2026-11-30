//! What the core's alert rules watch (P8.5.1, ADR 0043), built from the served house and
//! the server dashboards whenever either changes.

use floorlight_core::alerts::{AlertBindings, AlertTile, AlertWatch};
use floorlight_house::House;
use floorlight_protocol::dash::Dashboards;

/// Every entity bound in `house` (objects, their stations, door and window contacts) and
/// every dashboard tile that has a threshold.
pub fn alert_bindings(house: Option<&House>, dash: Option<&Dashboards>) -> AlertBindings {
    let mut b = AlertBindings::default();
    let push = |b: &mut AlertBindings, w: AlertWatch| {
        if !b.watched.iter().any(|x| x.entity == w.entity) {
            b.watched.push(w);
        }
    };
    if let Some(h) = house {
        for f in &h.floors {
            for w in &f.walls {
                for o in &w.openings {
                    if let Some(c) = &o.contact {
                        push(
                            &mut b,
                            AlertWatch {
                                entity: c.to_ref(),
                                object: Some(o.id.0.clone()),
                                opening: true,
                            },
                        );
                    }
                }
            }
            for o in &f.objects {
                let object: Box<str> = o.id.0.clone();
                if let Some(e) = &o.entity {
                    push(
                        &mut b,
                        AlertWatch {
                            entity: e.to_ref(),
                            object: Some(object.clone()),
                            opening: false,
                        },
                    );
                }
                for e in o.station.iter().flat_map(|s| &s.shown) {
                    push(
                        &mut b,
                        AlertWatch {
                            entity: e.to_ref(),
                            object: Some(object.clone()),
                            opening: false,
                        },
                    );
                }
            }
        }
    }
    for s in dash.map_or(&[][..], |d| &d.servers[..]) {
        for t in &s.tiles {
            if t.metric == floorlight_protocol::dash::Metric::Services {
                // every service: critical while down, as the tile shows it
                for e in &t.entities {
                    b.tiles.push(AlertTile {
                        entity: e.clone(),
                        server: s.id.clone(),
                        warn: None,
                        crit: None,
                        service: true,
                    });
                }
                continue;
            }
            let Some(e) = t.entities.first() else {
                continue;
            };
            if t.warn.is_none() && t.crit.is_none() {
                continue;
            }
            b.tiles.push(AlertTile {
                entity: e.clone(),
                server: s.id.clone(),
                warn: t.warn,
                crit: t.crit,
                service: false,
            });
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::dash::{Metric, ServerDash, Tile};
    use floorlight_protocol::{EntityRef, SourceId};

    use super::*;

    #[test]
    fn bindings_cover_objects_contacts_and_threshold_tiles() {
        let src = include_str!("../../../examples/houses/minimal.ron").replacen(
            "hinge: Left, swing: Inward),\n",
            "hinge: Left, swing: Inward, contact: Some(Entity(\"binary_sensor.door\"))),\n",
            1,
        );
        let house = floorlight_house::from_ron_str(&src).unwrap();
        let mut cpu = Tile::new(
            Metric::CpuPercent,
            vec![EntityRef::new(SourceId(0), "sensor.cpu")],
        );
        cpu.warn = Some(80.0);
        let mut up = Tile::new(
            Metric::Uptime,
            vec![EntityRef::new(SourceId(0), "sensor.up")],
        );
        up.warn = None;
        up.crit = None;
        let dash = Dashboards {
            servers: vec![ServerDash {
                id: "homelab".into(),
                name: "Homelab".into(),
                tiles: vec![cpu, up],
            }],
        };
        let b = alert_bindings(Some(&house), Some(&dash));
        let door = b
            .watched
            .iter()
            .find(|w| w.entity.id.as_str() == "binary_sensor.door")
            .expect("the door contact");
        assert!(door.opening);
        assert_eq!(door.object.as_deref(), Some("d1"));
        let lamp = b
            .watched
            .iter()
            .find(|w| w.entity.id.as_str() == "light.demo")
            .expect("the lamp");
        assert_eq!(lamp.object.as_deref(), Some("lamp1"));
        assert!(!lamp.opening);
        assert_eq!(b.tiles.len(), 1, "only tiles with a threshold");
        assert_eq!(&*b.tiles[0].server, "homelab");
    }
}
