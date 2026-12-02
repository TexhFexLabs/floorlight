//! Automatic tile mapping for server monitoring devices (P4.4.3): maps HA System
//! Monitor (and similar Proxmox/Unraid/container) entities of one device to dashboard
//! tiles.

use floorlight_protocol::dash::{Metric, Tile};
use floorlight_protocol::{EntityInfo, EntityRef};

/// Splits `domain.object_id` into `(domain, object_id)`.
fn split_id(e: &EntityRef) -> (&str, &str) {
    let s = e.id.as_str();
    s.split_once('.').unwrap_or((s, ""))
}

fn ends_with_token(object_id: &str, suffix: &str) -> bool {
    object_id == suffix
        || (object_id.ends_with(suffix)
            && object_id.as_bytes()[object_id.len() - suffix.len() - 1] == b'_')
}

/// Returns the part after `needle` when `needle` appears at the start or after `_`.
fn after_token<'a>(object_id: &'a str, needle: &str) -> Option<&'a str> {
    let mut start = 0;
    while let Some(rel) = object_id[start..].find(needle) {
        let i = start + rel;
        if i == 0 || object_id.as_bytes()[i - 1] == b'_' {
            return Some(&object_id[i + needle.len()..]);
        }
        start = i + 1;
    }
    None
}

/// Extracts a mount label such as `/` or `/data` from a disk sensor's object id and name.
fn disk_mount(object_id: &str, name: &str) -> Option<String> {
    let rest = after_token(object_id, "disk_use_percent")
        .or_else(|| after_token(object_id, "disk_usage"))
        // Glances: `<server>_fs_<mount>` (P8.6.1)
        .or_else(|| after_token(object_id, "fs"))?;
    // only match full token (empty or `_...`)
    if !rest.is_empty() && !rest.starts_with('_') {
        return None;
    }
    // if the friendly name carries a real mount path (e.g. "Disk use /data"), prefer it
    if let Some(path) = name
        .split_whitespace()
        .find(|w| w.starts_with('/'))
        .map(|w| w.trim_end_matches([')', ',', ':']))
    {
        return Some(path.to_owned());
    }
    let trimmed = rest.trim_matches('_');
    if trimmed.is_empty() || trimmed == "root" {
        Some("/".to_owned())
    } else {
        Some(format!("/{}", trimmed.replace('_', "/")))
    }
}

fn is_service_entity(domain: &str, object_id: &str, name_lc: &str) -> bool {
    if domain == "binary_sensor" {
        return true;
    }
    if object_id.contains("_container_")
        && (ends_with_token(object_id, "running")
            || ends_with_token(object_id, "state")
            || ends_with_token(object_id, "status")
            || name_lc.contains("running")
            || name_lc.contains("state"))
    {
        return true;
    }
    false
}

/// Maps a device's entities to dashboard tiles in canonical order (CPU, load,
/// temperature, RAM, disks, net rx/tx, uptime, services).
pub fn auto_tiles(entities: &[EntityInfo]) -> Vec<Tile> {
    let mut cpu: Option<EntityRef> = None;
    let mut load_1m: Option<EntityRef> = None;
    let mut load_5m: Option<EntityRef> = None;
    let mut temp: Option<EntityRef> = None;
    let mut ram: Option<EntityRef> = None;
    let mut disks: Vec<(String, EntityRef)> = Vec::new();
    let mut net_rx_tp: Option<EntityRef> = None;
    let mut net_rx: Option<EntityRef> = None;
    let mut net_tx_tp: Option<EntityRef> = None;
    let mut net_tx: Option<EntityRef> = None;
    let mut uptime: Option<EntityRef> = None;
    let mut services: Vec<EntityRef> = Vec::new();

    for info in entities {
        let (domain, obj) = split_id(&info.id);
        let obj_lc = obj.to_ascii_lowercase();
        let name_lc = info.name.to_ascii_lowercase();

        if is_service_entity(domain, &obj_lc, &name_lc) {
            if !services.contains(&info.id) {
                services.push(info.id.clone());
            }
            continue;
        }
        if domain != "sensor" {
            continue;
        }

        if cpu.is_none()
            && (ends_with_token(&obj_lc, "processor_use")
                || name_lc.contains("processor use")
                // Glances: `<server>_cpu` (P8.6.1)
                || ends_with_token(&obj_lc, "cpu"))
        {
            cpu = Some(info.id.clone());
        } else if load_1m.is_none() && ends_with_token(&obj_lc, "load_1m") {
            load_1m = Some(info.id.clone());
        } else if load_5m.is_none() && ends_with_token(&obj_lc, "load_5m") {
            load_5m = Some(info.id.clone());
        } else if temp.is_none()
            && (ends_with_token(&obj_lc, "processor_temperature")
                || ends_with_token(&obj_lc, "cpu_temp")
                || ends_with_token(&obj_lc, "cpu_temperature")
                || name_lc.contains("processor temperature"))
        {
            temp = Some(info.id.clone());
        } else if ram.is_none()
            && (ends_with_token(&obj_lc, "memory_use_percent")
                || ends_with_token(&obj_lc, "memory_usage")
                || ends_with_token(&obj_lc, "memory_usage_percent")
                // Glances: `<server>_mem` (P8.6.1)
                || ends_with_token(&obj_lc, "mem"))
        {
            ram = Some(info.id.clone());
        } else if let Some(mount) = disk_mount(&obj_lc, &info.name) {
            if !disks.iter().any(|(m, _)| m == &mount) {
                disks.push((mount, info.id.clone()));
            }
        } else if net_rx_tp.is_none() && after_token(&obj_lc, "throughput_network_in_").is_some() {
            net_rx_tp = Some(info.id.clone());
        } else if net_rx.is_none() && after_token(&obj_lc, "network_in_").is_some() {
            net_rx = Some(info.id.clone());
        } else if net_tx_tp.is_none() && after_token(&obj_lc, "throughput_network_out_").is_some() {
            net_tx_tp = Some(info.id.clone());
        } else if net_tx.is_none() && after_token(&obj_lc, "network_out_").is_some() {
            net_tx = Some(info.id.clone());
        } else if uptime.is_none()
            && (ends_with_token(&obj_lc, "last_boot") || ends_with_token(&obj_lc, "uptime"))
        {
            uptime = Some(info.id.clone());
        }
    }

    let mut out = Vec::new();
    if let Some(e) = cpu {
        out.push(Tile::new(Metric::CpuPercent, vec![e]));
    }
    if let Some(e) = load_1m.or(load_5m) {
        out.push(Tile::new(Metric::Load, vec![e]));
    }
    if let Some(e) = temp {
        out.push(Tile::new(Metric::Temperature, vec![e]));
    }
    if let Some(e) = ram {
        out.push(Tile::new(Metric::RamPercent, vec![e]));
    }
    for (mount, e) in disks {
        let mut t = Tile::new(Metric::Disk, vec![e]);
        t.label = Some(format!("Disk {mount}").into());
        out.push(t);
    }
    if let Some(e) = net_rx_tp.or(net_rx) {
        out.push(Tile::new(Metric::NetRx, vec![e]));
    }
    if let Some(e) = net_tx_tp.or(net_tx) {
        out.push(Tile::new(Metric::NetTx, vec![e]));
    }
    if let Some(e) = uptime {
        out.push(Tile::new(Metric::Uptime, vec![e]));
    }
    if !services.is_empty() {
        out.push(Tile::new(Metric::Services, services));
    }
    out
}

/// Sensors in `entities` not yet used by any tile, offered as `Generic` tiles in the
/// setup panel.
pub fn generic_candidates<'a>(
    entities: &'a [EntityInfo],
    used: &[EntityRef],
) -> Vec<&'a EntityInfo> {
    entities
        .iter()
        .filter(|info| info.id.domain() == "sensor" && !used.contains(&info.id))
        .collect()
}
