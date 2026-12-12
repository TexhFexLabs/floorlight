//! The "Sound" section of a media player's panel (P8.G.5): the `config` `number`,
//! `switch` and `select` entities of the player's HA device (bass, treble, loudness,
//! night sound …), as the hub listed them (`ServerMsg::DeviceControls`). Collapsed by
//! default; sliders are rate-limited like the volume and send their final value.

use std::sync::Arc;

use floorlight_core::Replica;
use floorlight_protocol::{AttrValue, Command, EntityRef, EntityState, OptimisticPatch, attr};

use crate::panel::PanelMemory;

fn num(state: &EntityState, key: &str) -> Option<f64> {
    match attr(&state.attributes, key) {
        Some(AttrValue::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

/// `number.set_value`, shown optimistically.
pub fn number_command(id: &EntityRef, value: f64) -> Command {
    let text = format_number(value);
    Command::CallService {
        domain: "number".into(),
        service: "set_value".into(),
        target: id.clone(),
        data: vec![("value".into(), AttrValue::Num(value))],
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from(text.as_str())),
            set_attrs: Vec::new(),
        }),
    }
}

/// `select.select_option`, shown optimistically.
pub fn select_command(id: &EntityRef, option: &str) -> Command {
    Command::CallService {
        domain: "select".into(),
        service: "select_option".into(),
        target: id.clone(),
        data: vec![("option".into(), AttrValue::Str(option.into()))],
        optimistic: Some(OptimisticPatch {
            state: Some(Arc::from(option)),
            set_attrs: Vec::new(),
        }),
    }
}

/// A number without a needless fraction: `2`, `-1.5` (the shared formatter, F6; also the
/// optimistic state, so always with a decimal point).
pub fn format_number(v: f64) -> String {
    crate::overlay::format::number(v, 2, true, "en")
}

/// `v` on the entity's step grid within `min..=max`.
pub fn snap(v: f64, min: f64, max: f64, step: f64) -> f64 {
    let v = v.clamp(min, max);
    if step > 0.0 {
        (min + ((v - min) / step).round() * step).clamp(min, max)
    } else {
        v
    }
}

/// The control's name without the player's name in front ("Fernsehraum Bass" → "Bass").
pub fn short_name(name: &str, player: &str) -> String {
    let player = player.trim();
    if player.is_empty() {
        return name.to_owned();
    }
    name.strip_prefix(player)
        .map(str::trim_start)
        .filter(|rest| !rest.is_empty())
        .map_or_else(|| name.to_owned(), str::to_owned)
}

/// The section: a "Sound" row that opens the controls.
#[allow(clippy::too_many_arguments)]
pub fn section(
    ui: &mut egui::Ui,
    replica: &Replica,
    player_name: &str,
    controls: &[EntityRef],
    mem: &mut PanelMemory,
    i18n: &crate::I18n,
    now_ms: u64,
    out: &mut Vec<Command>,
) {
    use super::widgets::{gap, label_value, slider};
    use crate::ds::widgets::{MenuItem, Select, SliderStyle, Switch};
    if controls.is_empty() {
        return;
    }
    gap(ui);
    let r = Select::new(&i18n.t("panel-sound"))
        .open(mem.sound_open)
        .show(ui);
    if r.clicked() {
        mem.sound_open = !mem.sound_open;
    }
    if !mem.sound_open {
        return;
    }
    for id in controls {
        let Some(state) = replica.view(id) else {
            continue;
        };
        let name = match attr(&state.attributes, "friendly_name") {
            Some(AttrValue::Str(n)) => short_name(n, player_name),
            _ => id.id.as_str().to_owned(),
        };
        let unavailable = &*state.state == "unavailable";
        ui.add_space(crate::ds::tokens(ui.ctx()).space[0] * 1.5);
        ui.add_enabled_ui(!unavailable, |ui| match id.domain() {
            "number" => {
                let (min, max) = (
                    num(state, "min").unwrap_or(0.0),
                    num(state, "max").unwrap_or(100.0),
                );
                let step = num(state, "step").unwrap_or(1.0);
                let cur = state.state.parse::<f64>().unwrap_or(min);
                let mut v = mem
                    .local_number
                    .as_ref()
                    .filter(|(e, _)| e == id)
                    .map_or(cur, |(_, v)| *v);
                label_value(ui, &name, Some(&format_number(v)));
                let r = slider(ui, &mut v, min..=max, SliderStyle::Thin);
                let ended = r.drag_stopped() || (r.changed() && !r.dragged());
                if r.changed() || ended {
                    let v = snap(v, min, max, step);
                    if mem.local_number.as_ref().is_some_and(|(e, _)| e != id) {
                        mem.number_throttle =
                            floorlight_core::Throttle::new(floorlight_core::SLIDER_MIN_INTERVAL_MS);
                    }
                    mem.local_number = Some((id.clone(), v));
                    if let Some(x) = mem.number_throttle.offer(v, now_ms) {
                        out.push(number_command(id, x));
                    }
                    if ended {
                        if let Some(x) = mem.number_throttle.finish() {
                            out.push(number_command(id, x));
                        }
                        mem.local_number = None;
                    }
                }
            }
            "switch" => {
                // the whole row switches (touch)
                ui.horizontal(|ui| {
                    let label = ui.add(
                        egui::Label::new(crate::ds::text::body(
                            &name,
                            &crate::ds::tokens(ui.ctx()),
                        ))
                        .sense(egui::Sense::click()),
                    );
                    let flipped = ui
                        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut on = &*state.state == "on";
                            Switch::new(&mut on).show(ui).changed()
                        })
                        .inner;
                    if (flipped || label.clicked())
                        && let Some(c) = floorlight_core::toggle(replica, id)
                    {
                        out.push(c);
                    }
                });
            }
            "select" => {
                label_value(ui, &name, None);
                let open = mem.select_menu.as_ref() == Some(id);
                let r = Select::new(&state.state).open(open).show(ui);
                if r.clicked() {
                    mem.select_menu = (!open).then(|| id.clone());
                }
                let mut is_open = open;
                let mut pick = None;
                crate::ds::surfaces::Popover::new(("sound-select", id.id.as_str()), r.rect)
                    .width(r.rect.width())
                    .show(ui.ctx(), &mut is_open, |ui| {
                        if let Some(AttrValue::List(options)) = attr(&state.attributes, "options") {
                            for o in options {
                                let AttrValue::Str(o) = o else { continue };
                                if MenuItem::new(o)
                                    .selected(**o == *state.state)
                                    .show(ui)
                                    .clicked()
                                {
                                    pick = Some(o.clone());
                                }
                            }
                        }
                    });
                if let Some(o) = pick {
                    out.push(select_command(id, &o));
                    is_open = false;
                }
                if open && !is_open {
                    mem.select_menu = None;
                }
            }
            _ => {}
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_values_and_steps() {
        assert_eq!(short_name("Fernsehraum Bass", "Fernsehraum"), "Bass");
        assert_eq!(short_name("Bass", "Fernsehraum"), "Bass");
        assert_eq!(short_name("Fernsehraum", "Fernsehraum"), "Fernsehraum");
        assert_eq!(format_number(2.0), "2");
        assert_eq!(format_number(-1.5), "-1.5");
        assert_eq!(snap(2.4, -10.0, 10.0, 1.0), 2.0);
        assert_eq!(snap(12.0, -10.0, 10.0, 1.0), 10.0);
        let Command::CallService {
            domain,
            service,
            data,
            ..
        } = number_command(&EntityRef::new(Default::default(), "number.b"), -2.0);
        assert_eq!((&*domain, &*service), ("number", "set_value"));
        assert_eq!(data, vec![("value".into(), AttrValue::Num(-2.0))]);
    }
}
