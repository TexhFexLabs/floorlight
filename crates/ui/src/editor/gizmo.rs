//! The 2D transform gizmo of the plan view (P2.2.6): move (grid snap), rotate (15° steps)
//! and scale by a corner; every value at 1 cm precision. Alt disables snapping.

use floorlight_house::edit::{EditCommand, Hit, hit_test};
use floorlight_house::{House, Object, ObjectId};
use glam::{Mat2, Vec2};

use super::{Editor, PICK_PX};

/// Rotation steps in degrees.
pub const YAW_STEP_DEG: f32 = 15.0;
/// Distance of the rotate handle beyond the object's edge, in metres.
const ROTATE_REACH_M: f32 = 0.4;
/// Smallest size an object can be scaled to, in metres.
const MIN_SIZE_M: f32 = 0.05;

/// The 1 cm precision of every value the gizmo and the form produce.
pub fn round_cm(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// Yaw in 0…360°, in 15° steps when `snap`.
pub fn snap_yaw(deg: f32, snap: bool) -> f32 {
    let d = if snap {
        (deg / YAW_STEP_DEG).round() * YAW_STEP_DEG
    } else {
        deg
    };
    d.rem_euclid(360.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoHandle {
    Move,
    Rotate,
    /// The +x/+y corner (in the object's own frame).
    Corner,
}

/// Position, yaw and size of an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub pos: (f32, f32, f32),
    pub yaw: f32,
    pub size: (f32, f32, f32),
}

impl Transform {
    fn of(o: &Object) -> Self {
        Self {
            pos: o.pos,
            yaw: o.yaw,
            size: o.size,
        }
    }

    fn centre(&self) -> Vec2 {
        Vec2::new(self.pos.0, self.pos.1)
    }

    fn rot(&self) -> Mat2 {
        Mat2::from_angle(self.yaw.to_radians())
    }

    fn half(&self) -> Vec2 {
        Vec2::new(self.size.0, self.size.1) / 2.0
    }
}

/// An object drag in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectDrag {
    pub id: ObjectId,
    pub handle: GizmoHandle,
    start: Transform,
    grab: Vec2,
    pub preview: Transform,
}

impl Editor {
    /// The object selected on the current floor, if any.
    pub fn selected_object<'a>(&self, house: &'a House) -> Option<&'a Object> {
        let Some(Hit::Object(id)) = &self.selection else {
            return None;
        };
        house
            .floors
            .get(self.floor)?
            .objects
            .iter()
            .find(|o| &o.id == id)
    }

    fn handle_at(t: &Transform, handle: GizmoHandle) -> Vec2 {
        let local = match handle {
            GizmoHandle::Move => Vec2::ZERO,
            GizmoHandle::Rotate => Vec2::new(t.half().x + ROTATE_REACH_M, 0.0),
            GizmoHandle::Corner => t.half(),
        };
        t.centre() + t.rot() * local
    }

    /// Where a handle of the selected object is on screen.
    pub fn gizmo_handle_px(
        &self,
        house: &House,
        handle: GizmoHandle,
        viewport: Vec2,
    ) -> Option<Vec2> {
        let o = self.selected_object(house)?;
        let t = self
            .object_drag
            .as_ref()
            .map_or_else(|| Transform::of(o), |d| d.preview);
        Some(
            self.plan
                .floor_to_screen(Self::handle_at(&t, handle), viewport),
        )
    }

    /// Starts or continues dragging the selected object (a handle or its body). Returns
    /// `false` if the drag does not start on it (the shell pans instead).
    pub fn drag_object(
        &mut self,
        house: &House,
        start_px: Vec2,
        now_px: Vec2,
        viewport: Vec2,
    ) -> bool {
        if self.object_drag.is_none() {
            let Some(o) = self.selected_object(house) else {
                return false;
            };
            let t = Transform::of(o);
            let near = |h| {
                self.plan
                    .floor_to_screen(Self::handle_at(&t, h), viewport)
                    .distance(start_px)
                    <= PICK_PX
            };
            let handle = if near(GizmoHandle::Rotate) {
                GizmoHandle::Rotate
            } else if near(GizmoHandle::Corner) {
                GizmoHandle::Corner
            } else {
                let f = &house.floors[self.floor];
                let p = self.plan.screen_to_floor(start_px, viewport);
                if hit_test(f, p, PICK_PX * self.plan.m_per_px) != Some(Hit::Object(o.id.clone())) {
                    return false;
                }
                GizmoHandle::Move
            };
            self.object_drag = Some(ObjectDrag {
                id: o.id.clone(),
                handle,
                start: t,
                grab: self.plan.screen_to_floor(start_px, viewport),
                preview: t,
            });
        }
        let snap = self.snap_enabled;
        let grid = self.grid_m;
        let cursor = self.plan.screen_to_floor(now_px, viewport);
        let Some(d) = &mut self.object_drag else {
            return false;
        };
        let s = d.start;
        let mut t = s;
        match d.handle {
            GizmoHandle::Move => {
                let mut c = s.centre() + (cursor - d.grab);
                if snap && grid > 0.0 {
                    c = (c / grid).round() * grid;
                }
                t.pos = (round_cm(c.x), round_cm(c.y), s.pos.2);
            }
            GizmoHandle::Rotate => {
                let v = cursor - s.centre();
                t.yaw = snap_yaw(v.y.atan2(v.x).to_degrees(), snap);
            }
            GizmoHandle::Corner => {
                let inv = Mat2::from_angle(-s.yaw.to_radians());
                let corner = inv * (cursor - s.centre());
                let opposite = -s.half();
                let size = (corner - opposite).abs().max(Vec2::splat(MIN_SIZE_M));
                let size = Vec2::new(round_cm(size.x), round_cm(size.y));
                // keep the opposite corner where it is
                let dir = (corner - opposite).signum();
                let mid = opposite + dir * size / 2.0;
                let c = s.centre() + s.rot() * mid;
                t.size = (size.x, size.y, s.size.2);
                t.pos = (round_cm(c.x), round_cm(c.y), s.pos.2);
            }
        }
        d.preview = t;
        true
    }

    /// The drag ended: one `SetObjectTransform` (one undo step).
    pub fn end_object_drag(&mut self, house: &House) -> Option<EditCommand> {
        let d = self.object_drag.take()?;
        Some(EditCommand::SetObjectTransform {
            floor: house.floors.get(self.floor)?.id.clone(),
            id: d.id,
            pos: d.preview.pos,
            yaw: d.preview.yaw,
            size: d.preview.size,
        })
    }

    /// Starts redrawing an LED strip's polyline with the wall tool's snapping.
    pub fn redraw_strip(&mut self, id: ObjectId) {
        self.strip_for = Some(id);
        self.tool = super::tools::Tool::Wall;
        self.wall = super::tools::WallTool::default();
    }

    /// Ends the wall tool's chain: the LED strip's new polyline when redrawing a strip,
    /// otherwise new walls.
    pub fn finish_chain(&mut self, house: &House) -> Option<EditCommand> {
        let floor = house.floors.get(self.floor)?.id.clone();
        let Some(id) = self.strip_for.take() else {
            return self.wall.finish(&floor);
        };
        let points: Vec<(f32, f32)> = self
            .wall
            .points
            .iter()
            .map(|(_, p)| (round_cm(p.x), round_cm(p.y)))
            .collect();
        self.wall = super::tools::WallTool::default();
        self.tool = super::tools::Tool::Select;
        (points.len() >= 2).then_some(EditCommand::SetObjectPoints { floor, id, points })
    }

    /// A tap with the object tool: the chosen library kind at the (grid-snapped) point.
    pub fn place_object(&mut self, house: &House, px: Vec2, viewport: Vec2) -> Option<EditCommand> {
        let f = house.floors.get(self.floor)?;
        // the same point the ghost shows (P8.12.1)
        let p = self.object_point(px, viewport);
        let object = floorlight_house::edit::new_object(
            house,
            self.floor,
            self.object_kind.clone(),
            (p.x, p.y),
        );
        self.selection = Some(Hit::Object(object.id.clone()));
        self.room_form = None;
        Some(EditCommand::AddObject {
            floor: f.id.clone(),
            object: Box::new(object),
        })
    }
}

/// The localisation key of a library entry.
pub fn kind_key(kind: &floorlight_house::ObjectKind) -> String {
    use floorlight_house::{LampKind, ObjectKind, SensorKind};
    match kind {
        ObjectKind::Box => "obj-box".into(),
        ObjectKind::Cylinder => "obj-cylinder".into(),
        // an old id names its catalogue shape (P8.10.4)
        ObjectKind::Preset(id) => format!(
            "obj-preset-{}",
            floorlight_house::presets::preset(id).map_or(&**id, |p| p.id)
        ),
        ObjectKind::Server => "obj-preset-server".into(),
        ObjectKind::Lamp(l) => match l {
            LampKind::Ceiling => "obj-lamp-ceiling",
            LampKind::Pendant => "obj-lamp-pendant",
            LampKind::FloorLamp => "obj-lamp-floor",
            LampKind::TableLamp => "obj-lamp-table",
            LampKind::Spot => "obj-lamp-spot",
            LampKind::LedStrip => "obj-lamp-strip",
            LampKind::Generic => "obj-lamp-generic",
        }
        .into(),
        ObjectKind::Sensor(s) => match s {
            SensorKind::Climate => "obj-sensor-climate",
            SensorKind::Contact => "obj-sensor-contact",
            SensorKind::Presence => "obj-sensor-presence",
            SensorKind::Generic => "obj-sensor-generic",
            SensorKind::Station => "obj-sensor-station",
        }
        .into(),
        ObjectKind::Camera => "obj-camera".into(),
        ObjectKind::Appliance(a) => match a {
            floorlight_house::ApplianceKind::Washer => "obj-appliance-washer",
            floorlight_house::ApplianceKind::Dryer => "obj-appliance-dryer",
            floorlight_house::ApplianceKind::Dishwasher => "obj-appliance-dishwasher",
            floorlight_house::ApplianceKind::Oven => "obj-appliance-oven",
        }
        .into(),
        ObjectKind::Vacuum => "obj-vacuum".into(),
        ObjectKind::Stairs => "obj-stairs".into(),
    }
}

impl Editor {
    /// The object tool's library (in the inspector).
    pub fn show_library(&mut self, ui: &mut egui::Ui, i18n: &crate::I18n) {
        if self.tool != super::tools::Tool::Object {
            return;
        }
        let t = crate::ds::tokens(ui.ctx());
        ui.label(crate::ds::text::eyebrow(&i18n.t("editor-library"), &t));
        // F8: a search over the names and groups at the top
        let search = i18n.t("editor-library-search");
        crate::ds::widgets::TextField::new(&mut self.library_query)
            .id(egui::Id::unique("library-query"))
            .placeholder(&search)
            .show(ui);
        let needle = self.library_query.trim().to_lowercase();
        let mut shown = 0;
        // P8.10.4: the catalogue by group
        for (group, kinds) in floorlight_house::edit::library_groups() {
            let group_name = i18n.t(&format!("lib-group-{}", group.key())).into_owned();
            let group_hit = group_name.to_lowercase().contains(&needle);
            let kinds: Vec<_> = kinds
                .into_iter()
                .map(|k| {
                    let label = i18n.t(&kind_key(&k)).into_owned();
                    (k, label)
                })
                .filter(|(_, label)| {
                    needle.is_empty() || group_hit || label.to_lowercase().contains(&needle)
                })
                .collect();
            if kinds.is_empty() {
                continue;
            }
            ui.add_space(t.space[1]);
            ui.label(crate::ds::text::small(group_name.as_str(), &t).color(t.dim));
            for (kind, label) in kinds {
                shown += 1;
                let selected = self.object_kind == kind;
                if crate::ds::widgets::MenuItem::new(&label)
                    .selected(selected)
                    .show(ui)
                    .clicked()
                {
                    self.object_kind = kind;
                }
            }
        }
        if shown == 0 {
            ui.label(crate::ds::text::small(i18n.t("list-no-match").as_ref(), &t).color(t.dim));
        }
    }

    /// The properties form of the selected object (position, yaw, size at 1 cm).
    #[allow(clippy::too_many_lines)]
    pub fn show_object_form(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &crate::I18n,
        house: &House,
        dashboards: Option<&floorlight_protocol::dash::Dashboards>,
    ) {
        let Some(o) = self.selected_object(house) else {
            self.object_form = None;
            return;
        };
        if self.object_drag.is_some() {
            return;
        }
        let current = Transform::of(o);
        if self.object_form.as_ref().is_none_or(|(id, _)| id != &o.id) {
            self.object_form = Some((o.id.clone(), current));
            self.radar_prefix = None;
        }
        if o.kind == floorlight_house::ObjectKind::Sensor(floorlight_house::SensorKind::Presence)
            && self.radar_prefix.is_none()
        {
            self.radar_prefix = Some(radar_prefix_of(o));
        }
        let floor = house.floors[self.floor].id.clone();
        let label = i18n.t(&kind_key(&o.kind)).into_owned();
        let radar_prefix = &mut self.radar_prefix;
        let (id, form) = self.object_form.as_mut().expect("set above");
        let (mut commit, mut delete, mut redraw) = (false, false, false);
        let choose;
        let mut choose_remote = false;
        let mut bind_station = false;
        let is_station = matches!(
            o.kind,
            floorlight_house::ObjectKind::Sensor(floorlight_house::SensorKind::Station)
        );
        let station = o.station.clone();
        let entity = o.entity.as_ref().map(|e| e.0.to_string());
        let is_media = o
            .entity
            .as_ref()
            .is_some_and(|e| e.0.starts_with("media_player."));
        let remote = o.remote.as_ref().map(|e| e.0.to_string());
        let visibility = o
            .overlay
            .as_ref()
            .map_or_else(Default::default, |p| p.visibility);
        let mut new_visibility = visibility;
        // owner decision E3: devices the room's "All on" / "All off" may switch
        let switchable = o
            .entity
            .as_ref()
            .is_some_and(|e| floorlight_core::batch::POWER_DOMAINS.contains(&e.to_ref().domain()));
        let room_switch = o.room_switch;
        let mut new_room_switch = room_switch;
        let kind = o.kind.clone();
        let is_strip =
            o.kind == floorlight_house::ObjectKind::Lamp(floorlight_house::LampKind::LedStrip);
        let is_server = matches!(o.kind, floorlight_house::ObjectKind::Server)
            || matches!(&o.kind, floorlight_house::ObjectKind::Preset(p) if p.as_ref() == "server");
        let current_server = o.server.clone();
        let mut new_server = current_server.clone();
        // P8.10.4: the looks of the kind's group (lamps, sensors)
        let looks = if is_strip {
            Vec::new()
        } else {
            floorlight_house::presets::looks_for(&o.kind)
        };
        let current_look = o.look.clone();
        let mut new_look = current_look.clone();
        let is_presence = matches!(
            o.kind,
            floorlight_house::ObjectKind::Sensor(floorlight_house::SensorKind::Presence)
        );
        let target_count = o.targets.len();
        let fov = o.fov;
        let mut fill_targets: Option<String> = None;
        let t = crate::ds::tokens(ui.ctx());
        ui.label(crate::ds::text::eyebrow(&label, &t));
        ui.label(
            egui::RichText::new(id.as_str())
                .font(crate::ds::text::font(
                    crate::ds::text::Weight::Mono,
                    t.size.small,
                ))
                .color(t.faint),
        );
        {
            use super::form;
            use crate::ds::widgets::ButtonKind;
            let mut field = |ui: &mut egui::Ui, key: &str, v: &mut f32, unit: &str| {
                commit |= form::number(ui, &t, &i18n.t(key), v, unit, 0.01);
            };
            field(ui, "editor-x", &mut form.pos.0, " m");
            field(ui, "editor-y", &mut form.pos.1, " m");
            field(ui, "editor-z", &mut form.pos.2, " m");
            field(ui, "editor-yaw", &mut form.yaw, " °");
            field(ui, "editor-width", &mut form.size.0, " m");
            field(ui, "editor-depth", &mut form.size.1, " m");
            field(ui, "editor-height", &mut form.size.2, " m");
            crate::ds::surfaces::Section::separator(ui);
            choose = form::entity(
                ui,
                &t,
                &i18n.t("editor-entity"),
                entity.as_deref(),
                &i18n.t("picker-choose"),
            );
            {
                use floorlight_house::OverlayVisibility as V;
                let (always, active, never) = (
                    i18n.t("editor-overlay-always"),
                    i18n.t("editor-overlay-when-active"),
                    i18n.t("editor-overlay-never"),
                );
                ui.label(crate::ds::text::body(i18n.t("editor-overlay"), &t).color(t.dim));
                crate::ds::widgets::Segmented::new(
                    "object-overlay",
                    &mut new_visibility,
                    &[
                        (V::Always, always.as_ref()),
                        (V::WhenActive, active.as_ref()),
                        (V::Never, never.as_ref()),
                    ],
                )
                .show(ui);
            }
            if switchable {
                ui.horizontal(|ui| {
                    ui.label(crate::ds::text::body(i18n.t("editor-room-switch"), &t).color(t.dim));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        crate::ds::widgets::Switch::new(&mut new_room_switch).show(ui);
                    });
                });
                ui.label(crate::ds::text::small(
                    i18n.t("editor-room-switch-hint"),
                    &t,
                ));
            }
            if is_station {
                bind_station = form::action(ui, &i18n.t("station-bind"), ButtonKind::Secondary);
            }
            if is_presence && let Some(prefix) = radar_prefix.as_mut() {
                let mut args = crate::FluentArgs::new();
                args.set("count", target_count);
                ui.label(
                    crate::ds::text::body(i18n.t_args("presence-targets", Some(&args)), &t)
                        .color(t.dim),
                );
                crate::ds::widgets::TextField::new(prefix).mono().show(ui);
                if form::action(ui, &i18n.t("presence-fill"), ButtonKind::Secondary) {
                    fill_targets = Some(prefix.trim().to_owned());
                }
                ui.label(crate::ds::text::small(i18n.t("presence-fill-hint"), &t));
            }
            if is_media {
                choose_remote = form::entity(
                    ui,
                    &t,
                    &i18n.t("editor-remote"),
                    remote.as_deref(),
                    &i18n.t("picker-choose"),
                );
            }
            if is_server {
                ui.label(crate::ds::text::body(i18n.t("editor-server"), &t).color(t.dim));
                let servers: Vec<(Option<Box<str>>, String)> = std::iter::once((None, "–".into()))
                    .chain(dashboards.into_iter().flat_map(|d| {
                        d.servers
                            .iter()
                            .map(|s| (Some(s.id.clone()), s.name.to_string()))
                    }))
                    .collect();
                let current = servers
                    .iter()
                    .find(|(sid, _)| *sid == new_server)
                    .map_or_else(
                        || new_server.as_deref().unwrap_or("–").to_owned(),
                        |(_, n)| n.clone(),
                    );
                let names: Vec<String> = servers.iter().map(|(_, n)| n.clone()).collect();
                let open_id = egui::Id::unique("object-server-open");
                let mut open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
                if let Some(i) = crate::panels::settings::select_menu(
                    ui,
                    "object-server-pick",
                    &current,
                    &names,
                    &mut open,
                ) {
                    new_server = servers[i].0.clone();
                }
                ui.data_mut(|d| d.insert_temp(open_id, open));
            }
            if looks.len() > 1 {
                ui.label(crate::ds::text::body(i18n.t("editor-look"), &t).color(t.dim));
                let names: Vec<String> =
                    std::iter::once(i18n.t("editor-look-default").into_owned())
                        .chain(
                            looks
                                .iter()
                                .map(|l| i18n.t(&format!("obj-preset-{l}")).into_owned()),
                        )
                        .collect();
                let at = new_look
                    .as_deref()
                    .and_then(|l| looks.iter().position(|x| *x == l))
                    .map_or(0, |i| i + 1);
                let open_id = egui::Id::unique("object-look-open");
                let mut open = ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
                if let Some(i) = crate::panels::settings::select_menu(
                    ui,
                    "object-look-pick",
                    &names[at],
                    &names,
                    &mut open,
                ) {
                    new_look = (i > 0).then(|| looks[i - 1].into());
                }
                ui.data_mut(|d| d.insert_temp(open_id, open));
            }
            ui.add_space(t.space[1]);
            ui.horizontal(|ui| {
                delete = form::action(ui, &i18n.t("editor-delete"), ButtonKind::Danger);
                if is_strip
                    && form::action(ui, &i18n.t("editor-redraw-strip"), ButtonKind::Secondary)
                {
                    redraw = true;
                }
            });
        }
        if redraw {
            let id = id.clone();
            self.redraw_strip(id);
            return;
        }
        if choose {
            let assign = floorlight_house::edit::EntityTarget::Object(id.clone());
            self.open_picker(floor, assign, super::picker::Target::Object(kind));
            return;
        }
        if new_visibility != visibility {
            self.pending.push(EditCommand::SetOverlay {
                floor: floor.clone(),
                id: id.clone(),
                visibility: new_visibility,
            });
        }
        if let Some(prefix) = fill_targets.filter(|p| !p.is_empty()) {
            self.pending.push(EditCommand::SetPresence {
                floor: floor.clone(),
                id: id.clone(),
                targets: ld2450_targets(&prefix),
                fov: fov.or(Some(LD2450_FOV)),
            });
        }
        if new_room_switch != room_switch {
            self.pending.push(EditCommand::SetRoomSwitch {
                floor: floor.clone(),
                id: id.clone(),
                on: new_room_switch,
            });
        }
        if new_look != current_look {
            self.pending.push(EditCommand::SetLook {
                floor: floor.clone(),
                id: id.clone(),
                look: new_look,
            });
        }
        if new_server != current_server {
            self.pending.push(EditCommand::SetObjectServer {
                floor: floor.clone(),
                id: id.clone(),
                server: new_server,
            });
        }
        if bind_station {
            let id = id.clone();
            self.open_station_form(floor, id, station);
            return;
        }
        if choose_remote {
            let assign = floorlight_house::edit::EntityTarget::ObjectRemote(id.clone());
            self.open_picker(floor, assign, super::picker::Target::Remote);
            return;
        }
        if delete {
            self.pending.push(EditCommand::DeleteObject {
                floor,
                id: id.clone(),
            });
            self.selection = None;
            self.object_form = None;
        } else if commit {
            let r = |(a, b, c): (f32, f32, f32)| (round_cm(a), round_cm(b), round_cm(c));
            form.pos = r(form.pos);
            form.size = r(form.size);
            form.yaw = round_cm(form.yaw).rem_euclid(360.0);
            self.pending.push(EditCommand::SetObjectTransform {
                floor,
                id: id.clone(),
                pos: form.pos,
                yaw: form.yaw,
                size: form.size,
            });
        }
    }

    /// Draws the selected object's handles (or its drag preview) and sensor fields of view.
    pub(super) fn draw_gizmo(&self, painter: &egui::Painter, house: &House, viewport: Vec2) {
        let to_pos = |p: Vec2| {
            let s = self.plan.floor_to_screen(p, viewport);
            egui::pos2(s.x, s.y)
        };
        let Some(f) = house.floors.get(self.floor) else {
            return;
        };
        let tk = crate::ds::tokens(painter.ctx());
        let fov_fill = tk.info.gamma_multiply(0.12);
        for o in &f.objects {
            let Some(fov) = o.fov else {
                continue;
            };
            let c = Vec2::new(o.pos.0, o.pos.1);
            let n = 16;
            let mut pts = vec![to_pos(c)];
            for i in 0..=n {
                let a = o.yaw - fov.h_deg / 2.0 + fov.h_deg * i as f32 / n as f32;
                pts.push(to_pos(c + Vec2::from_angle(a.to_radians()) * fov.range_m));
            }
            painter.add(egui::Shape::convex_polygon(
                pts,
                fov_fill,
                egui::Stroke::NONE,
            ));
        }
        let Some(o) = self.selected_object(house) else {
            return;
        };
        let accent = crate::ds::tokens(painter.ctx()).accent;
        let t = self
            .object_drag
            .as_ref()
            .map_or_else(|| Transform::of(o), |d| d.preview);
        // F11: highlight a polyline LED strip along its segments instead of a 3 cm dot at `pos`
        if o.points.len() >= 2 {
            let delta = Vec2::new(t.pos.0 - o.pos.0, t.pos.1 - o.pos.1);
            let line: Vec<egui::Pos2> = o
                .points
                .iter()
                .map(|&(x, y)| to_pos(Vec2::new(x, y) + delta))
                .collect();
            for pair in line.windows(2) {
                painter.line_segment([pair[0], pair[1]], egui::Stroke::new(4.0, accent));
            }
            for &pt in &line {
                painter.circle_filled(pt, 4.0, accent);
            }
            return;
        }
        let pts: Vec<egui::Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .map(|&(sx, sy)| to_pos(t.centre() + t.rot() * (t.half() * Vec2::new(sx, sy))))
            .collect();
        painter.add(egui::Shape::closed_line(
            pts,
            egui::Stroke::new(2.0, accent),
        ));
        let rot = to_pos(Self::handle_at(&t, GizmoHandle::Rotate));
        painter.line_segment([to_pos(t.centre()), rot], egui::Stroke::new(1.0, accent));
        painter.circle_filled(rot, 6.0, accent);
        let corner = to_pos(Self::handle_at(&t, GizmoHandle::Corner));
        painter.rect_filled(
            egui::Rect::from_center_size(corner, egui::vec2(10.0, 10.0)),
            1.0,
            accent,
        );
    }
}

/// The LD2450's field: ±60°, 6 m (P7.3.1).
pub const LD2450_FOV: floorlight_house::Fov = floorlight_house::Fov {
    h_deg: 120.0,
    range_m: 6.0,
};

/// The three LD2450 targets ESPHome names `<prefix>_target_<n>_x` / `_y`.
pub fn ld2450_targets(prefix: &str) -> Vec<(floorlight_house::Entity, floorlight_house::Entity)> {
    (1..=3)
        .map(|n| {
            (
                floorlight_house::Entity(format!("{prefix}_target_{n}_x").into()),
                floorlight_house::Entity(format!("{prefix}_target_{n}_y").into()),
            )
        })
        .collect()
}

/// A starting prefix for the radar field: from the first target or the object's entity
/// (`sensor.hall_radar_target_1_x` → `sensor.hall_radar`), else `sensor.`.
pub fn radar_prefix_of(o: &floorlight_house::Object) -> String {
    let from = o
        .targets
        .first()
        .map(|(x, _)| x.0.as_ref())
        .or(o.entity.as_ref().map(|e| e.0.as_ref()))
        .unwrap_or("sensor.");
    match from.find("_target_") {
        Some(i) => from[..i].to_owned(),
        None => from.to_owned(),
    }
}
