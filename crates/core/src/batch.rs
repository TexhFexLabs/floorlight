//! Commands for many entities at once (1.3 room control, ADR 0067): "all off", "all on",
//! one brightness for every dimmable light, covers open or closed.
//!
//! Each entity gets its own [`Command`] with an optimistic patch, so the replica shows the
//! result in the next frame and reverts only the entities whose call failed (the
//! per-command rule of [`crate::Replica`]). Entities already in the wanted state, and
//! unavailable ones, get no command: a room tap never sends useless calls.

use std::sync::Arc;

use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch, attr};

use crate::Replica;

/// What to do with a group of entities.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BatchAction {
    /// Switch every switchable entity (lights, switches, fans, `input_boolean`) on or off.
    Power(bool),
    /// Every dimmable light to this brightness (1–100 %); lights that are off turn on.
    BrightnessPct(f32),
    /// Every cover open (`true`) or closed.
    Covers(bool),
}

/// Domains "all on" / "all off" switches.
pub const POWER_DOMAINS: [&str; 4] = ["light", "switch", "fan", "input_boolean"];

/// Whether a light can be dimmed: HA lists a colour mode other than `onoff`, or the light
/// reports a brightness.
pub fn is_dimmable(state: &EntityState) -> bool {
    if attr(&state.attributes, "brightness").is_some_and(|v| matches!(v, AttrValue::Num(_))) {
        return true;
    }
    match attr(&state.attributes, "supported_color_modes") {
        Some(AttrValue::List(modes)) => modes
            .iter()
            .any(|m| matches!(m, AttrValue::Str(s) if &**s != "onoff")),
        _ => false,
    }
}

/// A light's brightness in percent while it is on (`None` when off or unknown).
pub fn brightness_pct(state: &EntityState) -> Option<f32> {
    if &*state.state != "on" {
        return None;
    }
    match attr(&state.attributes, "brightness") {
        Some(AttrValue::Num(b)) => Some(((*b as f32) * 100.0 / 255.0).clamp(0.0, 100.0)),
        _ => None,
    }
}

fn unusable(state: &EntityState) -> bool {
    matches!(&*state.state, "unavailable" | "unknown")
}

fn call(
    id: &EntityRef,
    service: &str,
    data: Vec<(Box<str>, AttrValue)>,
    state: Option<&str>,
    set_attrs: Vec<(Box<str>, AttrValue)>,
) -> Command {
    Command::CallService {
        domain: id.domain().into(),
        service: service.into(),
        target: id.clone(),
        data,
        optimistic: Some(OptimisticPatch {
            state: state.map(Arc::from),
            set_attrs,
        }),
    }
}

/// The command `action` needs for one entity in `state`, or `None` (other domain, already
/// there, unavailable).
pub fn command_for(id: &EntityRef, state: &EntityState, action: BatchAction) -> Option<Command> {
    if unusable(state) {
        return None;
    }
    let domain = id.domain();
    match action {
        BatchAction::Power(on) => {
            if !POWER_DOMAINS.contains(&domain) {
                return None;
            }
            let want = if on { "on" } else { "off" };
            (&*state.state != want).then(|| {
                call(
                    id,
                    if on { "turn_on" } else { "turn_off" },
                    Vec::new(),
                    Some(want),
                    Vec::new(),
                )
            })
        }
        BatchAction::BrightnessPct(pct) => {
            if domain != "light" || !is_dimmable(state) {
                return None;
            }
            let pct = pct.clamp(1.0, 100.0).round();
            let raw = (f64::from(pct) * 255.0 / 100.0).round();
            let same = &*state.state == "on"
                && matches!(attr(&state.attributes, "brightness"),
                    Some(AttrValue::Num(b)) if (*b - raw).abs() < 1.0);
            (!same).then(|| {
                call(
                    id,
                    "turn_on",
                    vec![("brightness_pct".into(), AttrValue::Num(f64::from(pct)))],
                    Some("on"),
                    vec![("brightness".into(), AttrValue::Num(raw))],
                )
            })
        }
        BatchAction::Covers(open) => {
            if domain != "cover" {
                return None;
            }
            let want = if open { "open" } else { "closed" };
            (&*state.state != want).then(|| {
                call(
                    id,
                    if open { "open_cover" } else { "close_cover" },
                    Vec::new(),
                    Some(want),
                    vec![(
                        "current_position".into(),
                        AttrValue::Num(if open { 100.0 } else { 0.0 }),
                    )],
                )
            })
        }
    }
}

/// The commands `action` needs for `members`, in their order, relative to the replica's
/// current view (so a second "all off" while the first is pending sends nothing).
pub fn batch_commands(
    replica: &Replica,
    members: &[EntityRef],
    action: BatchAction,
) -> Vec<Command> {
    members
        .iter()
        .filter_map(|id| command_for(id, replica.view(id)?, action))
        .collect()
}

#[cfg(test)]
mod tests {
    use floorlight_protocol::{EntityDiff, ServerMsg, SourceId};

    use super::*;

    fn r(id: &str) -> EntityRef {
        EntityRef::new(SourceId(0), id)
    }

    fn st(state: &str, attrs: &[(&str, AttrValue)]) -> EntityState {
        EntityState {
            state: state.into(),
            attributes: attrs
                .iter()
                .map(|(k, v)| ((*k).into(), v.clone()))
                .collect(),
            last_changed: 0.0,
            last_updated: 0.0,
        }
    }

    fn modes(m: &[&str]) -> AttrValue {
        AttrValue::List(m.iter().map(|s| AttrValue::Str((*s).into())).collect())
    }

    fn replica(entities: Vec<(&str, EntityState)>) -> Replica {
        let mut rep = Replica::new();
        rep.apply(
            &ServerMsg::Snapshot {
                entities: entities.into_iter().map(|(id, s)| (r(id), s)).collect(),
            },
            0,
        );
        rep
    }

    fn services(cmds: &[Command]) -> Vec<(String, String)> {
        cmds.iter()
            .map(
                |Command::CallService {
                     target, service, ..
                 }| { (target.id.as_str().to_owned(), service.to_string()) },
            )
            .collect()
    }

    #[test]
    fn all_off_skips_entities_that_are_off_and_other_domains() {
        let rep = replica(vec![
            ("light.a", st("on", &[])),
            ("light.b", st("off", &[])),
            ("switch.c", st("on", &[])),
            ("sensor.t", st("21", &[])),
            ("fan.d", st("unavailable", &[])),
        ]);
        let members = ["light.a", "light.b", "switch.c", "sensor.t", "fan.d"].map(r);
        let cmds = batch_commands(&rep, &members, BatchAction::Power(false));
        assert_eq!(
            services(&cmds),
            [
                ("light.a".into(), "turn_off".into()),
                ("switch.c".into(), "turn_off".into())
            ]
        );
    }

    #[test]
    fn every_command_is_optimistic() {
        let rep = replica(vec![("light.a", st("off", &[]))]);
        let cmds = batch_commands(&rep, &[r("light.a")], BatchAction::Power(true));
        let Command::CallService { optimistic, .. } = &cmds[0];
        assert_eq!(optimistic.as_ref().unwrap().state.as_deref(), Some("on"));
    }

    #[test]
    fn brightness_goes_to_dimmable_lights_only() {
        let rep = replica(vec![
            (
                "light.dim",
                st("off", &[("supported_color_modes", modes(&["brightness"]))]),
            ),
            (
                "light.onoff",
                st("on", &[("supported_color_modes", modes(&["onoff"]))]),
            ),
            ("switch.s", st("on", &[])),
        ]);
        let members = ["light.dim", "light.onoff", "switch.s"].map(r);
        let cmds = batch_commands(&rep, &members, BatchAction::BrightnessPct(40.0));
        assert_eq!(services(&cmds), [("light.dim".into(), "turn_on".into())]);
        let Command::CallService {
            data, optimistic, ..
        } = &cmds[0];
        assert_eq!(data[0], ("brightness_pct".into(), AttrValue::Num(40.0)));
        let patch = optimistic.as_ref().unwrap();
        assert_eq!(patch.state.as_deref(), Some("on"));
        assert_eq!(
            patch.set_attrs[0],
            ("brightness".into(), AttrValue::Num(102.0))
        );
    }

    #[test]
    fn brightness_already_set_sends_nothing() {
        let rep = replica(vec![(
            "light.dim",
            st("on", &[("brightness", AttrValue::Num(102.0))]),
        )]);
        assert!(
            batch_commands(&rep, &[r("light.dim")], BatchAction::BrightnessPct(40.0)).is_empty()
        );
    }

    #[test]
    fn covers_open_and_close() {
        let rep = replica(vec![
            ("cover.a", st("closed", &[])),
            ("cover.b", st("open", &[])),
        ]);
        let members = ["cover.a", "cover.b"].map(r);
        assert_eq!(
            services(&batch_commands(&rep, &members, BatchAction::Covers(true))),
            [("cover.a".into(), "open_cover".into())]
        );
        assert_eq!(
            services(&batch_commands(&rep, &members, BatchAction::Covers(false))),
            [("cover.b".into(), "close_cover".into())]
        );
    }

    /// A second "all off" while the first is still pending sends nothing: the batch reads
    /// the optimistic view.
    #[test]
    fn a_pending_batch_is_not_sent_twice() {
        let mut rep = replica(vec![("light.a", st("on", &[])), ("light.b", st("on", &[]))]);
        let members = ["light.a", "light.b"].map(r);
        for c in batch_commands(&rep, &members, BatchAction::Power(false)) {
            rep.command(c, 0);
        }
        assert!(batch_commands(&rep, &members, BatchAction::Power(false)).is_empty());
        // the core confirms one, the other times out and reverts: it is offered again
        rep.apply(
            &ServerMsg::EntityDelta(vec![EntityDiff::Change {
                id: r("light.a"),
                state: Some(Arc::from("off")),
                set_attrs: vec![],
                remove_attrs: vec![],
                last_changed: Some(1.0),
                last_updated: Some(1.0),
            }]),
            10,
        );
        rep.tick(crate::COMMAND_TIMEOUT_MS + 1);
        assert_eq!(
            services(&batch_commands(&rep, &members, BatchAction::Power(false))),
            [("light.b".into(), "turn_off".into())]
        );
    }

    #[test]
    fn dimmable_and_brightness_helpers() {
        assert!(is_dimmable(&st(
            "off",
            &[("supported_color_modes", modes(&["color_temp"]))]
        )));
        assert!(!is_dimmable(&st(
            "off",
            &[("supported_color_modes", modes(&["onoff"]))]
        )));
        assert!(is_dimmable(&st(
            "on",
            &[("brightness", AttrValue::Num(10.0))]
        )));
        assert_eq!(
            brightness_pct(&st("on", &[("brightness", AttrValue::Num(255.0))])),
            Some(100.0)
        );
        assert_eq!(
            brightness_pct(&st("off", &[("brightness", AttrValue::Num(255.0))])),
            None
        );
    }
}
