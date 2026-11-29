//! Server dashboards (P4.4.3): which servers have a page and which tiles it shows.
//! Hub-wide (ADR 0033), stored in `hub.toml` `[[dashboards.servers]]` on the core host.

use serde::{Deserialize, Serialize};

use crate::EntityRef;

/// Every server page.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Dashboards {
    #[serde(default)]
    pub servers: Vec<ServerDash>,
}

impl Dashboards {
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }

    /// Every tile entity of every server, in order, without duplicates.
    pub fn entities(&self) -> Vec<EntityRef> {
        let mut out: Vec<EntityRef> = Vec::new();
        for e in self
            .servers
            .iter()
            .flat_map(|s| &s.tiles)
            .flat_map(|t| &t.entities)
        {
            if !out.contains(e) {
                out.push(e.clone());
            }
        }
        out
    }

    pub fn server(&self, id: &str) -> Option<&ServerDash> {
        self.servers.iter().find(|s| &*s.id == id)
    }
}

/// One server page.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ServerDash {
    /// Stable id (the HA device id it was created from, or a slug).
    pub id: Box<str>,
    pub name: Box<str>,
    #[serde(default)]
    pub tiles: Vec<Tile>,
}

/// One tile: a metric of one or more entities with optional thresholds.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Tile {
    pub metric: Metric,
    #[serde(default)]
    pub label: Option<Box<str>>,
    pub entities: Vec<EntityRef>,
    #[serde(default)]
    pub warn: Option<f32>,
    #[serde(default)]
    pub crit: Option<f32>,
}

impl Tile {
    /// A tile with the metric's default thresholds.
    pub fn new(metric: Metric, entities: Vec<EntityRef>) -> Self {
        let (warn, crit) = default_thresholds(metric);
        Self {
            metric,
            label: None,
            entities,
            warn,
            crit,
        }
    }
}

/// What a tile shows; decides the formatting and the default thresholds.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    CpuPercent,
    Load,
    Temperature,
    RamPercent,
    Disk,
    NetRx,
    NetTx,
    Uptime,
    Services,
    Generic,
}

/// The pre-filled (warn, crit) of a metric. `Services` is crit when any service is down
/// (no number); the others have none.
pub fn default_thresholds(m: Metric) -> (Option<f32>, Option<f32>) {
    match m {
        Metric::CpuPercent => (Some(80.0), Some(95.0)),
        Metric::Temperature => (Some(70.0), Some(85.0)),
        Metric::RamPercent => (Some(85.0), Some(95.0)),
        Metric::Disk => (Some(80.0), Some(90.0)),
        _ => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SourceId;

    #[test]
    fn defaults_and_entities() {
        assert_eq!(
            default_thresholds(Metric::CpuPercent),
            (Some(80.0), Some(95.0))
        );
        assert_eq!(default_thresholds(Metric::Uptime), (None, None));
        let a = EntityRef::new(SourceId(0), "sensor.a");
        let b = EntityRef::new(SourceId(0), "sensor.b");
        let d = Dashboards {
            servers: vec![ServerDash {
                id: "s".into(),
                name: "S".into(),
                tiles: vec![
                    Tile::new(Metric::CpuPercent, vec![a.clone()]),
                    Tile::new(Metric::Services, vec![a.clone(), b.clone()]),
                ],
            }],
        };
        assert_eq!(d.entities(), vec![a, b]);
        assert!(d.server("s").is_some() && d.server("x").is_none());
        let bytes = crate::encode(&crate::ServerMsg::Dashboards(d.clone()));
        assert_eq!(
            crate::decode::<crate::ServerMsg>(&bytes).unwrap(),
            crate::ServerMsg::Dashboards(d)
        );
    }
}
