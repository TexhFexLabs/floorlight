//! The floor-plan underlay in the editor (1.3, ADR 0067): import a PNG or JPEG (the hub
//! stores it as grey ≤ 2048 px), calibrate it by two points with a known distance, set its
//! opacity and turn, lock it. Drawn under the plan's grid and symbols.

use floorlight_house::edit::EditCommand;
use floorlight_house::underlay::{calibrated, corners, floor_to_pixel, pixel_to_floor};
use floorlight_house::{House, Underlay};
use glam::Vec2;

use super::Editor;
use crate::I18n;

/// A two-point calibration in image pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Calibration {
    pub a: Option<Vec2>,
    pub b: Option<Vec2>,
    /// The real distance between the two points, metres.
    pub metres: f32,
}

impl Default for Calibration {
    fn default() -> Self {
        Self {
            a: None,
            b: None,
            metres: 1.0,
        }
    }
}

impl Editor {
    /// The edited floor's underlay.
    pub fn underlay<'a>(&self, house: &'a House) -> Option<&'a Underlay> {
        house.floors.get(self.floor)?.underlay.as_ref()
    }

    /// A tap in the plan while calibrating: the first, then the second point. Returns
    /// `true` when the tap was taken.
    pub fn calibrate_click(&mut self, house: &House, px: Vec2, viewport: Vec2) -> bool {
        let Some(u) = self.underlay(house).cloned() else {
            self.calibrate = None;
            return false;
        };
        let Some(c) = self.calibrate.as_mut() else {
            return false;
        };
        let at = floor_to_pixel(&u, self.plan.screen_to_floor(px, viewport));
        if c.a.is_none() || c.b.is_some() {
            c.a = Some(at);
            c.b = None;
        } else {
            c.b = Some(at);
        }
        true
    }

    /// The edit that lays a freshly stored image under floor `floor`, centred on what is
    /// drawn there (the user calibrates it next). `None` for a floor that is gone.
    pub fn place_underlay(
        &self,
        house: &House,
        floor: &floorlight_house::FloorId,
        asset: &str,
        px: (u32, u32),
    ) -> Option<EditCommand> {
        let i = house.floors.iter().position(|f| f.id == *floor)?;
        let centre = super::floor_bounds(house, i)
            .map(|b| b.centre().truncate())
            .unwrap_or(Vec2::ZERO);
        Some(EditCommand::SetUnderlay {
            floor: floor.clone(),
            underlay: Some(floorlight_house::underlay::placed(asset, px, centre)),
        })
    }

    /// The calibration's edit, once both points and a distance are there.
    pub fn calibration_edit(&self, house: &House) -> Option<EditCommand> {
        let u = self.underlay(house)?;
        let c = self.calibrate.as_ref()?;
        let next = calibrated(u, c.a?, c.b?, c.metres)?;
        Some(EditCommand::SetUnderlay {
            floor: house.floors.get(self.floor)?.id.clone(),
            underlay: Some(next),
        })
    }

    /// Paints the edited floor's underlay (and a running calibration's points).
    pub(super) fn draw_underlay(
        &self,
        painter: &egui::Painter,
        house: &House,
        to_pos: &dyn Fn(Vec2) -> egui::Pos2,
        tk: &crate::ds::Tokens,
    ) {
        let Some(u) = self.underlay(house) else {
            return;
        };
        if let Some((id, tex)) = &self.underlay_tex
            && **id == *u.asset
        {
            let c = corners(u).map(to_pos);
            let tint = egui::Color32::WHITE.gamma_multiply(u.opacity.clamp(0.0, 1.0)); // style-ok: texture tint
            let mut mesh = egui::Mesh::with_texture(*tex);
            for (p, uv) in c
                .iter()
                .zip([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]])
            {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *p,
                    uv: egui::pos2(uv[0], uv[1]),
                    color: tint,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));
        }
        if let Some(c) = &self.calibrate {
            let pts: Vec<egui::Pos2> = [c.a, c.b]
                .iter()
                .flatten()
                .map(|p| to_pos(pixel_to_floor(u, *p)))
                .collect();
            if let [a, b] = pts[..] {
                painter.line_segment([a, b], egui::Stroke::new(2.0, tk.accent));
            }
            for p in pts {
                painter.circle(p, 5.0, tk.accent, egui::Stroke::new(1.5, tk.bg));
            }
        }
    }

    /// The underlay rows of the floors dialog for the edited floor.
    pub(super) fn underlay_row(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        house: &House,
        pending: &mut Vec<EditCommand>,
    ) {
        use crate::ds::widgets::{ButtonKind, NumberField, Slider, Switch};
        let Some(f) = house.floors.get(self.floor) else {
            return;
        };
        let t = crate::ds::tokens(ui.ctx());
        crate::ds::surfaces::Section::separator(ui);
        let mut args = fluent_bundle::FluentArgs::new();
        args.set("name", f.name.clone());
        ui.label(crate::ds::text::body(
            i18n.t_args("underlay-title", Some(&args)),
            &t,
        ));
        let Some(u) = f.underlay.clone() else {
            ui.label(crate::ds::text::small(i18n.t("underlay-hint"), &t).color(t.dim));
            if super::form::action(ui, &i18n.t("underlay-import"), ButtonKind::Secondary) {
                self.underlay_import = true;
            }
            return;
        };
        let set = |u: Underlay| EditCommand::SetUnderlay {
            floor: f.id.clone(),
            underlay: Some(u),
        };
        // the value being dragged lives in egui's memory until the edit is committed
        let mem = egui::Id::unique(("underlay-form", f.id.as_str()));
        let mut next = ui
            .data(|d| d.get_temp::<Underlay>(mem))
            .filter(|n| n.asset == u.asset)
            .unwrap_or_else(|| u.clone());
        let mut commit = super::form::row(ui, &t, &i18n.t("underlay-opacity"), |ui| {
            let mut pct = next.opacity * 100.0;
            let r = Slider::new(&mut pct, 0.0..=100.0)
                .suffix(" %")
                .decimals(0)
                .show(ui);
            if r.changed() {
                next.opacity = (pct / 100.0).clamp(0.0, 1.0);
            }
            r.drag_stopped() || (r.changed() && !r.dragged())
        });
        let locked = u.locked;
        ui.add_enabled_ui(!locked, |ui| {
            commit |= super::form::row(ui, &t, &i18n.t("underlay-rotation"), |ui| {
                let r = NumberField::new(&mut next.rotation_deg)
                    .range(-180.0..=180.0)
                    .speed(0.2)
                    .decimals(1)
                    .suffix("°")
                    .show(ui);
                r.drag_stopped() || r.lost_focus()
            });
        });
        commit |= super::form::row(ui, &t, &i18n.t("underlay-lock"), |ui| {
            Switch::new(&mut next.locked).show(ui).changed()
        });
        if commit && next != u {
            pending.push(set(next));
            ui.data_mut(|d| d.remove::<Underlay>(mem));
        } else if next != u {
            ui.data_mut(|d| d.insert_temp(mem, next));
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!locked, |ui| {
                if super::form::action(ui, &i18n.t("underlay-calibrate"), ButtonKind::Secondary) {
                    self.calibrate = Some(Calibration::default());
                }
            });
            if super::form::action(ui, &i18n.t("underlay-remove"), ButtonKind::Ghost) {
                self.calibrate = None;
                pending.push(EditCommand::SetUnderlay {
                    floor: f.id.clone(),
                    underlay: None,
                });
            }
        });
        if let Some(c) = &mut self.calibrate {
            let key = match (c.a, c.b) {
                (None, _) => "underlay-calibrate-first",
                (Some(_), None) => "underlay-calibrate-second",
                _ => "underlay-calibrate-distance",
            };
            ui.label(crate::ds::text::small(i18n.t(key), &t).color(t.dim));
            if c.b.is_some() {
                super::form::row(ui, &t, &i18n.t("underlay-distance"), |ui| {
                    NumberField::new(&mut c.metres)
                        .range(0.01..=200.0)
                        .speed(0.01)
                        .decimals(2)
                        .suffix(" m")
                        .show(ui)
                        .changed()
                });
                if super::form::action(ui, &i18n.t("underlay-apply"), ButtonKind::Primary)
                    && let Some(cmd) = self.calibration_edit(house)
                {
                    pending.push(cmd);
                    self.calibrate = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use floorlight_house::from_ron_str;

    use super::*;

    const VP: Vec2 = Vec2::new(800.0, 600.0);

    fn house() -> House {
        let mut h = from_ron_str(include_str!("../../../../examples/houses/minimal.ron")).unwrap();
        h.floors[0].underlay = Some(Underlay {
            asset: "ab".repeat(32).into(),
            px: (1000, 800),
            origin: (0.0, 4.0),
            m_per_px: 0.01,
            rotation_deg: 0.0,
            opacity: 0.5,
            locked: false,
        });
        h
    }

    /// Two clicks 4 m apart on the plan, told they are 2 m: the scale halves and the
    /// first point stays where it was.
    #[test]
    fn two_clicks_and_a_distance_calibrate_the_underlay() {
        let h = house();
        let mut e = Editor::new(&h, VP);
        e.calibrate = Some(Calibration::default());
        let a = e.plan.floor_to_screen(Vec2::new(0.5, 3.5), VP);
        let b = e.plan.floor_to_screen(Vec2::new(4.5, 3.5), VP);
        assert!(e.calibrate_click(&h, a, VP));
        assert!(e.calibration_edit(&h).is_none(), "one point");
        assert!(e.calibrate_click(&h, b, VP));
        e.calibrate.as_mut().unwrap().metres = 2.0;
        let Some(EditCommand::SetUnderlay {
            underlay: Some(u), ..
        }) = e.calibration_edit(&h)
        else {
            panic!("an edit")
        };
        assert!((u.m_per_px - 0.005).abs() < 1e-5, "{}", u.m_per_px);
        let first = pixel_to_floor(&u, e.calibrate.as_ref().unwrap().a.unwrap());
        assert!(first.distance(Vec2::new(0.5, 3.5)) < 1e-3);
    }

    #[test]
    fn a_stored_image_is_placed_on_its_floor() {
        let mut h = house();
        h.floors[0].underlay = None;
        let e = Editor::new(&h, VP);
        let id = h.floors[0].id.clone();
        let asset = "cd".repeat(32);
        let Some(EditCommand::SetUnderlay {
            floor,
            underlay: Some(u),
        }) = e.place_underlay(&h, &id, &asset, (400, 300))
        else {
            panic!("an edit")
        };
        assert_eq!((floor, &*u.asset, u.px), (id, asset.as_str(), (400, 300)));
        assert!(
            e.place_underlay(&h, &"gone".into(), &asset, (1, 1))
                .is_none()
        );
    }

    #[test]
    fn calibration_needs_an_underlay() {
        let mut h = house();
        h.floors[0].underlay = None;
        let mut e = Editor::new(&h, VP);
        e.calibrate = Some(Calibration::default());
        assert!(!e.calibrate_click(&h, Vec2::new(10.0, 10.0), VP));
        assert!(e.calibrate.is_none());
    }
}
