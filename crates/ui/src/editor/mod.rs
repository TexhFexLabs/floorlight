//! The house editor (P2.2): plan view, selection, undoable edits.

pub mod chrome;
pub mod elevation;
pub mod floors;
pub mod form;
pub use floors::{RoofChoice, roof_of_choice, top_floor};
mod triggers;
pub use triggers::trigger_candidates;
pub mod gizmo;
pub mod picker;
pub mod room_form;
pub mod station_form;
pub mod symbols;
pub mod tools;
pub mod underlay_form;

use floorlight_house::edit::{EditCommand, EditStack, Hit, UNDO_DEPTH, hit_test};
use floorlight_house::{FloorId, House};
use floorlight_render::{Aabb, PlanCamera};
use glam::{Vec2, Vec3};

/// Default grid spacing in metres.
pub const GRID_M: f32 = 0.10;
/// Selection tolerance in logical pixels.
pub const PICK_PX: f32 = 12.0;

/// What the editor may change (ADR 0015).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorScope {
    /// Desktop: everything.
    #[default]
    Full,
    /// Touch and kiosk, behind the PIN: move and rotate objects, assign entities.
    Touch,
}

/// What the editor viewport shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorView {
    /// Top-down plan of the active floor.
    Plan,
    /// The live 3D view of the edited house.
    Preview3d,
}

/// The placement ghost (P8.12.1, D37).
#[derive(Clone, Debug, PartialEq)]
pub enum Ghost {
    /// The object tool's footprint: centre, width × depth, yaw in degrees.
    Object { at: Vec2, size: Vec2, yaw: f32 },
    /// The door or window tool's opening: its wall, offset and width.
    Opening {
        wall: floorlight_house::WallId,
        offset: f32,
        width: f32,
    },
}

/// Editor state; the house itself belongs to the app.
#[derive(Debug)]
pub struct Editor {
    /// The plan check's findings and the floor fingerprint they were computed for
    /// (ADR 0063).
    check_cache: Option<(u64, Vec<floorlight_house::Finding>)>,
    /// The floor-plan underlay (1.3): the shell asks the host for a file when set.
    pub underlay_import: bool,
    /// The underlay texture the shell has for the edited floor: (asset id, texture).
    pub underlay_tex: Option<(Box<str>, egui::TextureId)>,
    /// A running two-point calibration of the edited floor's underlay.
    pub calibrate: Option<underlay_form::Calibration>,
    pub view: EditorView,
    pub grid_m: f32,
    /// Index of the floor being edited.
    pub floor: usize,
    pub selection: Option<Hit>,
    pub plan: PlanCamera,
    pub stack: EditStack,
    /// The last error, shown until the next successful edit.
    pub message: Option<String>,
    pub tool: tools::Tool,
    pub wall: tools::WallTool,
    /// The outdoor area being drawn (P9.4).
    pub area: tools::AreaTool,
    /// The pointer position (logical px) for previews.
    pub hover: Option<Vec2>,
    /// `false` while Alt is held.
    pub snap_enabled: bool,
    /// A detected room waiting for its name.
    pub room_prompt: Option<RoomPrompt>,
    /// The form of an existing room (P4.1.3).
    pub room_form: Option<room_form::RoomForm>,
    /// The "Bind station" form (P4.3.1).
    pub station_form: Option<station_form::StationForm>,
    /// Open wall ends of the last failed room detection, drawn in red.
    pub gaps: Vec<floorlight_house::NodeId>,
    /// Edits made through the editor's own widgets, for the shell to apply.
    pub pending: Vec<EditCommand>,
    /// An opening being dragged along its wall: (wall, opening, preview offset).
    pub drag: Option<(floorlight_house::WallId, floorlight_house::OpeningId, f32)>,
    /// The properties form of the selected opening (a copy edited by the widgets).
    pub opening_form: Option<(floorlight_house::WallId, floorlight_house::Opening)>,
    /// The floors window is open.
    pub floors_open: bool,
    /// The trigger bar window (P7.1.4).
    pub triggers_open: bool,
    /// The radar prefix field of the selected presence sensor (P7.3.1).
    pub radar_prefix: Option<String>,
    /// The wall view (elevation editing, P7.6.2).
    pub wall_view: Option<elevation::WallView>,
    /// Name, elevation and height being edited per floor.
    pub floor_forms: std::collections::HashMap<FloorId, (String, f32, f32)>,
    /// The top floor's roof being edited (P7.6.1).
    pub roof_form: Option<(FloorId, Option<floorlight_house::Roof>)>,
    /// A floor waiting for the delete confirmation.
    pub confirm_delete: Option<FloorId>,
    /// The object being moved, rotated or scaled.
    pub object_drag: Option<gizmo::ObjectDrag>,
    /// What the object tool places.
    pub object_kind: floorlight_house::ObjectKind,
    /// The library's search (F8).
    pub library_query: String,
    /// The properties form of the selected object.
    pub object_form: Option<(floorlight_house::ObjectId, gizmo::Transform)>,
    /// The LED strip whose polyline the wall tool is redrawing.
    pub strip_for: Option<floorlight_house::ObjectId>,
    /// The open entity picker.
    pub picker: Option<picker::PickerState>,
    /// The house has edits that are not saved yet.
    pub dirty: bool,
    pub scope: EditorScope,
    /// The plan still has to be fitted into the free stage (the first frame knows it).
    pub needs_fit: bool,
}

/// The name prompt for a detected room.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomPrompt {
    pub floor: FloorId,
    pub boundary: Vec<floorlight_house::NodeId>,
    /// What the user typed; empty = the default name.
    pub name: String,
    /// `k` of the default name "Room k" (or "Outdoor area k").
    pub number: usize,
    /// The corners of a new outdoor area (P9.4); empty for a detected room.
    pub area: Vec<(f32, f32)>,
}

/// The x/y bounds of a floor's nodes and objects.
fn floor_bounds(house: &House, floor: usize) -> Option<Aabb> {
    let f = house.floors.get(floor)?;
    Aabb::of_points(
        f.nodes
            .values()
            .map(|&(x, y)| Vec3::new(x, y, 0.0))
            .chain(f.objects.iter().map(|o| Vec3::new(o.pos.0, o.pos.1, 0.0))),
    )
}

impl Editor {
    /// The validator's findings for floor `f` (ADR 0063), recomputed only when the floor's
    /// nodes, walls or rooms changed.
    pub fn plan_findings(&mut self, f: &floorlight_house::Floor) -> Vec<floorlight_house::Finding> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        f.id.as_str().hash(&mut h);
        for (id, &(x, y)) in &f.nodes {
            id.as_str().hash(&mut h);
            x.to_bits().hash(&mut h);
            y.to_bits().hash(&mut h);
        }
        for w in &f.walls {
            (w.id.as_str(), w.from.as_str(), w.to.as_str()).hash(&mut h);
            w.thickness.to_bits().hash(&mut h);
        }
        for r in &f.rooms {
            r.id.as_str().hash(&mut h);
            r.outdoor.hash(&mut h);
            for n in &r.boundary {
                n.as_str().hash(&mut h);
            }
        }
        let key = h.finish();
        match &self.check_cache {
            Some((k, v)) if *k == key => v.clone(),
            _ => {
                let v = floorlight_house::validate_floor(f);
                self.check_cache = Some((key, v.clone()));
                v
            }
        }
    }

    pub fn new(house: &House, viewport: Vec2) -> Self {
        let mut plan = PlanCamera::default();
        if let Some(b) = floor_bounds(house, 0) {
            plan.fit(b, viewport);
        }
        Self {
            check_cache: None,
            underlay_import: false,
            underlay_tex: None,
            calibrate: None,
            view: EditorView::Plan,
            grid_m: GRID_M,
            floor: 0,
            selection: None,
            plan,
            stack: EditStack::new(UNDO_DEPTH),
            message: None,
            tool: tools::Tool::Select,
            wall: tools::WallTool::default(),
            area: tools::AreaTool::default(),
            hover: None,
            snap_enabled: true,
            room_prompt: None,
            room_form: None,
            station_form: None,
            gaps: Vec::new(),
            pending: Vec::new(),
            drag: None,
            opening_form: None,
            floors_open: false,
            triggers_open: false,
            radar_prefix: None,
            wall_view: None,
            floor_forms: std::collections::HashMap::new(),
            roof_form: None,
            confirm_delete: None,
            object_drag: None,
            object_kind: floorlight_house::ObjectKind::Box,
            library_query: String::new(),
            object_form: None,
            strip_for: None,
            picker: None,
            dirty: false,
            scope: EditorScope::Full,
            needs_fit: true,
        }
    }

    /// Fits the edited floor into `stage` (logical px) of a `viewport`-sized screen: the
    /// floor's middle lands in the stage's middle.
    pub fn fit_to_stage(&mut self, house: &House, stage: egui::Rect, viewport: Vec2) {
        self.needs_fit = false;
        let Some(b) = floor_bounds(house, self.floor) else {
            return;
        };
        let size = Vec2::new(stage.width(), stage.height()).max(Vec2::splat(100.0));
        self.plan.fit(b, size);
        let mid = Vec2::new(stage.center().x, stage.center().y) - viewport / 2.0;
        self.plan.center -= Vec2::new(mid.x, -mid.y) * self.plan.m_per_px;
    }

    /// Snapping options for the current zoom.
    pub fn snap_opts(&self) -> floorlight_house::snap::SnapOpts {
        floorlight_house::snap::SnapOpts {
            radius_m: PICK_PX * self.plan.m_per_px,
            grid_m: self.grid_m,
            enabled: self.snap_enabled,
        }
    }

    /// The id of the floor being edited.
    pub fn floor_id<'a>(&self, house: &'a House) -> Option<&'a FloorId> {
        house.floors.get(self.floor).map(|f| &f.id)
    }

    pub fn toggle_view(&mut self) {
        self.view = match self.view {
            EditorView::Plan => EditorView::Preview3d,
            EditorView::Preview3d => EditorView::Plan,
        };
    }

    /// Selects what is under `px` in the plan view (or clears the selection).
    pub fn select_at(&mut self, house: &House, px: Vec2, viewport: Vec2) {
        // F11: selecting in the plan closes any open room form so the inspector shows one thing
        self.room_form = None;
        let Some(f) = house.floors.get(self.floor) else {
            self.selection = None;
            return;
        };
        let p = self.plan.screen_to_floor(px, viewport);
        self.selection = hit_test(f, p, PICK_PX * self.plan.m_per_px);
    }

    /// The opening the door or window tool would place at `px`: the wall under the
    /// pointer and the new opening on it. `Err(())` off every wall. The click and the
    /// ghost both use it (P8.12.1, D37).
    fn opening_at(
        &self,
        house: &House,
        px: Vec2,
        viewport: Vec2,
    ) -> Option<Result<(floorlight_house::WallId, floorlight_house::Opening), ()>> {
        use floorlight_house::OpeningKind;
        use floorlight_house::edit::{new_opening, opening_offset_at};
        let kind = match self.tool {
            tools::Tool::Door => OpeningKind::Door,
            tools::Tool::Window => OpeningKind::Window,
            _ => return None,
        };
        let f = house.floors.get(self.floor)?;
        let p = self.plan.screen_to_floor(px, viewport);
        let wall = match hit_test(f, p, PICK_PX * self.plan.m_per_px) {
            Some(Hit::Wall(w) | Hit::Opening(w, _)) => w,
            _ => return Some(Err(())),
        };
        let mut opening = new_opening(f, kind, 0.0);
        opening.offset = opening_offset_at(f, &wall, p, opening.width)?;
        Some(Ok((wall, opening)))
    }

    /// A tap with the door or window tool: an opening on the wall under the pointer.
    pub fn place_opening(
        &mut self,
        house: &House,
        px: Vec2,
        viewport: Vec2,
    ) -> Option<EditCommand> {
        let floor = house.floors.get(self.floor)?.id.clone();
        match self.opening_at(house, px, viewport)? {
            Ok((wall, opening)) => Some(EditCommand::AddOpening {
                floor,
                wall,
                opening,
            }),
            Err(()) => {
                self.message = Some("opening-needs-wall".into());
                None
            }
        }
    }

    /// Where the object tool would place at `px`: the floor point, grid-snapped when snap
    /// is on, at 1 cm (the click and the ghost both use it).
    pub(crate) fn object_point(&self, px: Vec2, viewport: Vec2) -> Vec2 {
        let mut p = self.plan.screen_to_floor(px, viewport);
        if self.snap_enabled && self.grid_m > 0.0 {
            p = (p / self.grid_m).round() * self.grid_m;
        }
        Vec2::new(gizmo::round_cm(p.x), gizmo::round_cm(p.y))
    }

    /// The placement ghost under the pointer (P8.12.1, D37): the object tool's footprint
    /// or the door / window tool's opening on the nearest wall, exactly where a click
    /// would place it. `None` without a placement tool or a pointer.
    pub fn ghost(&self, house: &House, viewport: Vec2) -> Option<Ghost> {
        let px = self.hover?;
        match self.tool {
            tools::Tool::Object => {
                house.floors.get(self.floor)?;
                let o = floorlight_house::edit::new_object(
                    house,
                    self.floor,
                    self.object_kind.clone(),
                    (0.0, 0.0),
                );
                Some(Ghost::Object {
                    at: self.object_point(px, viewport),
                    size: Vec2::new(o.size.0, o.size.1),
                    yaw: o.yaw,
                })
            }
            tools::Tool::Door | tools::Tool::Window => {
                let (wall, o) = self.opening_at(house, px, viewport)?.ok()?;
                Some(Ghost::Opening {
                    wall,
                    offset: o.offset,
                    width: o.width,
                })
            }
            _ => None,
        }
    }

    /// Esc or a right click with a placement tool: the ghost goes, the select tool comes
    /// back. Returns whether a placement tool was active.
    pub fn drop_placement(&mut self) -> bool {
        if matches!(
            self.tool,
            tools::Tool::Object | tools::Tool::Door | tools::Tool::Window
        ) {
            self.tool = tools::Tool::Select;
            true
        } else {
            false
        }
    }

    /// A drag in the plan with the select tool: starts or continues moving the selected
    /// opening along its wall. Returns `false` if the drag is not an opening drag (pan).
    pub fn drag_opening(
        &mut self,
        house: &House,
        start_px: Vec2,
        now_px: Vec2,
        viewport: Vec2,
    ) -> bool {
        use floorlight_house::edit::opening_offset_at;
        let Some(f) = house.floors.get(self.floor) else {
            return false;
        };
        if self.drag.is_none() {
            let Some(Hit::Opening(w, o)) = &self.selection else {
                return false;
            };
            let at = hit_test(
                f,
                self.plan.screen_to_floor(start_px, viewport),
                PICK_PX * self.plan.m_per_px,
            );
            if at.as_ref() != Some(&Hit::Opening(w.clone(), o.clone())) {
                return false;
            }
            self.drag = Some((w.clone(), o.clone(), 0.0));
        }
        let Some((w, o, offset)) = &mut self.drag else {
            return false;
        };
        let width = f
            .walls
            .iter()
            .find(|x| &x.id == w)
            .and_then(|x| x.openings.iter().find(|y| &y.id == o))
            .map_or(0.9, |y| y.width);
        if let Some(off) =
            opening_offset_at(f, w, self.plan.screen_to_floor(now_px, viewport), width)
        {
            *offset = off;
        }
        true
    }

    /// The drag ended: one `SetOpening` with the new offset (one undo step).
    pub fn end_drag(&mut self, house: &House) -> Option<EditCommand> {
        let (wall, id, offset) = self.drag.take()?;
        Some(EditCommand::SetOpening {
            floor: house.floors.get(self.floor)?.id.clone(),
            wall,
            id,
            patch: floorlight_house::edit::OpeningPatch {
                offset: Some(offset),
                ..Default::default()
            },
        })
    }

    /// The properties form of the selected opening (in the inspector); changes queue a
    /// `SetOpening` when a field is released.
    pub fn show_opening_form(&mut self, ui: &mut egui::Ui, i18n: &crate::I18n, house: &House) {
        use floorlight_house::edit::OpeningPatch;
        use floorlight_house::{Entity, Hinge, OpeningKind, Swing};
        let Some(Hit::Opening(w, o)) = &self.selection else {
            self.opening_form = None;
            return;
        };
        let Some(f) = house.floors.get(self.floor) else {
            return;
        };
        let current = f
            .walls
            .iter()
            .find(|x| &x.id == w)
            .and_then(|x| x.openings.iter().find(|y| &y.id == o));
        let Some(current) = current else {
            self.selection = None;
            self.opening_form = None;
            return;
        };
        if self
            .opening_form
            .as_ref()
            .is_none_or(|(fw, fo)| fw != w || fo.id != current.id)
        {
            self.opening_form = Some((w.clone(), current.clone()));
        }
        let floor = f.id.clone();
        let (wall, form) = self.opening_form.as_mut().expect("set above");
        let mut commit = false;
        let mut choose_contact = false;
        let mut choose_contact_right = false;
        let mut contact = form
            .contact
            .as_ref()
            .map(|e| e.0.to_string())
            .unwrap_or_default();
        let mut contact_right = form
            .contact_right
            .as_ref()
            .map(|e| e.0.to_string())
            .unwrap_or_default();
        let t = crate::ds::tokens(ui.ctx());
        ui.label(crate::ds::text::eyebrow(
            &i18n.t("editor-opening-title"),
            &t,
        ));
        // F7/F14: switch between door, single window and double casement window/patio door
        let (door_lbl, single, double) = (
            i18n.t("editor-tool-door"),
            i18n.t("editor-window-single"),
            i18n.t("editor-window-double"),
        );
        commit |= form::choice(
            ui,
            &t,
            &i18n.t("editor-window-kind"),
            "opening-kind",
            &mut form.kind,
            &[
                (OpeningKind::Door, door_lbl.as_ref()),
                (OpeningKind::Window, single.as_ref()),
                (OpeningKind::DoubleWindow, double.as_ref()),
            ],
        );
        commit |= form::number(
            ui,
            &t,
            &i18n.t("editor-offset"),
            &mut form.offset,
            " m",
            0.01,
        );
        commit |= form::number(ui, &t, &i18n.t("editor-width"), &mut form.width, " m", 0.01);
        commit |= form::number(
            ui,
            &t,
            &i18n.t("editor-height"),
            &mut form.height,
            " m",
            0.01,
        );
        commit |= form::number(ui, &t, &i18n.t("editor-sill"), &mut form.sill, " m", 0.01);
        for v in [
            &mut form.offset,
            &mut form.width,
            &mut form.height,
            &mut form.sill,
        ] {
            *v = v.clamp(0.0, 10.0);
        }
        // double windows hinge at both outer edges, so `hinge` does not apply (review N1)
        if form.kind != OpeningKind::DoubleWindow {
            let (left, right) = (i18n.t("editor-left"), i18n.t("editor-right"));
            commit |= form::choice(
                ui,
                &t,
                &i18n.t("editor-hinge"),
                "opening-hinge",
                &mut form.hinge,
                &[(Hinge::Left, left.as_ref()), (Hinge::Right, right.as_ref())],
            );
        }
        let (inward, outward) = (i18n.t("editor-inward"), i18n.t("editor-outward"));
        commit |= form::choice(
            ui,
            &t,
            &i18n.t("editor-swing"),
            "opening-swing",
            &mut form.swing,
            &[
                (Swing::Inward, inward.as_ref()),
                (Swing::Outward, outward.as_ref()),
            ],
        );
        ui.add_space(t.space[1]);
        let is_double = form.kind == OpeningKind::DoubleWindow;
        let contact_label = i18n.t(if is_double {
            "editor-contact-left"
        } else {
            "editor-contact"
        });
        form::row(ui, &t, &contact_label, |ui| {
            choose_contact = crate::ds::widgets::Button::new(&i18n.t("picker-choose"))
                .size(crate::ds::widgets::ButtonSize::S)
                .show(ui)
                .clicked();
        });
        commit |= crate::ds::widgets::TextField::new(&mut contact)
            .id(egui::Id::unique("opening-contact-left"))
            .mono()
            .placeholder("binary_sensor.…") // i18n-ok: an example value
            .show(ui)
            .lost_focus();
        if is_double {
            ui.add_space(t.space[1]);
            form::row(ui, &t, &i18n.t("editor-contact-right"), |ui| {
                choose_contact_right = crate::ds::widgets::Button::new(&i18n.t("picker-choose"))
                    .size(crate::ds::widgets::ButtonSize::S)
                    .show(ui)
                    .clicked();
            });
            commit |= crate::ds::widgets::TextField::new(&mut contact_right)
                .id(egui::Id::unique("opening-contact-right"))
                .mono()
                .placeholder("binary_sensor.…") // i18n-ok: an example value
                .show(ui)
                .lost_focus();
            crate::ds::text::wrapped_small(ui, i18n.t("editor-double-contact-hint"), &t);
        }
        ui.add_space(t.space[1]);
        let delete = form::action(
            ui,
            &i18n.t("editor-delete"),
            crate::ds::widgets::ButtonKind::Danger,
        );
        let contact = contact.trim();
        form.contact = (!contact.is_empty()).then(|| Entity(contact.into()));
        let contact_right = contact_right.trim();
        form.contact_right =
            (is_double && !contact_right.is_empty()).then(|| Entity(contact_right.into()));
        if choose_contact {
            let assign =
                floorlight_house::edit::EntityTarget::OpeningContact(wall.clone(), form.id.clone());
            self.open_picker(floor, assign, picker::Target::OpeningContact);
            return;
        }
        if choose_contact_right {
            let assign = floorlight_house::edit::EntityTarget::OpeningContactRight(
                wall.clone(),
                form.id.clone(),
            );
            self.open_picker(floor, assign, picker::Target::OpeningContact);
            return;
        }
        if delete {
            self.pending.push(EditCommand::DeleteOpening {
                floor,
                wall: wall.clone(),
                id: form.id.clone(),
            });
            self.selection = None;
            self.opening_form = None;
        } else if commit {
            self.pending.push(EditCommand::SetOpening {
                floor,
                wall: wall.clone(),
                id: form.id.clone(),
                patch: OpeningPatch {
                    offset: Some(form.offset),
                    width: Some(form.width),
                    height: Some(form.height),
                    sill: Some(form.sill),
                    hinge: Some(form.hinge),
                    swing: Some(form.swing),
                    kind: Some(form.kind),
                    contact: Some(form.contact.clone()),
                    contact_right: Some(form.contact_right.clone()),
                },
            });
        }
    }

    /// Whether the scope allows the edit: in touch mode only moving and rotating objects
    /// (never resizing) and assigning entities.
    pub fn allowed(&self, house: &House, cmd: &EditCommand) -> bool {
        if self.scope == EditorScope::Full {
            return true;
        }
        match cmd {
            EditCommand::SetEntity { .. } | EditCommand::SetOverlay { .. } => true,
            EditCommand::SetObjectTransform {
                floor, id, size, ..
            } => house
                .floors
                .iter()
                .find(|f| &f.id == floor)
                .and_then(|f| f.objects.iter().find(|o| &o.id == id))
                .is_some_and(|o| o.size == *size),
            EditCommand::Batch(cmds) => cmds.iter().all(|c| self.allowed(house, c)),
            _ => false,
        }
    }

    /// A double click in the plan: if an object (or opening/node) is under the pointer it
    /// wins over the room (F11); otherwise detects or opens the room around the point.
    pub fn double_click_room(&mut self, house: &House, px: Vec2, viewport: Vec2) {
        use floorlight_house::rooms::{RoomError, detect_room};
        let Some(f) = house.floors.get(self.floor) else {
            return;
        };
        self.gaps.clear();
        let at = self.plan.screen_to_floor(px, viewport);
        if let Some(hit) = hit_test(f, at, PICK_PX * self.plan.m_per_px)
            && !matches!(hit, Hit::Wall(_))
        {
            self.selection = Some(hit);
            self.room_form = None;
            return;
        }
        if let Some(r) = floorlight_house::rooms::room_at(f, at) {
            self.selection = None;
            self.object_form = None;
            self.opening_form = None;
            self.room_form = Some(room_form::RoomForm {
                floor: f.id.clone(),
                room: r.id.clone(),
                name: r.name.clone(),
                outdoor_rect: None,
            });
            return;
        }
        match detect_room(f, at) {
            Ok(boundary) => {
                self.room_prompt = Some(RoomPrompt {
                    floor: f.id.clone(),
                    boundary,
                    name: String::new(),
                    number: f.rooms.iter().filter(|r| !r.outdoor).count() + 1,
                    area: Vec::new(),
                });
            }
            Err(RoomError::NotClosed { gaps }) => {
                self.message = Some("room-not-closed".into());
                self.gaps = gaps;
            }
            Err(RoomError::Outside) => self.message = Some("room-outside".into()),
        }
    }

    /// A tap with the area tool: the next corner, or (on the first corner) the closed
    /// area's name prompt.
    pub fn area_click(&mut self, house: &House, px: Vec2, viewport: Vec2) {
        let Some(f) = house.floors.get(self.floor) else {
            return;
        };
        let cursor = self.plan.screen_to_floor(px, viewport);
        let opts = self.snap_opts();
        if let Some(points) = self.area.click(f, cursor, opts) {
            self.prompt_area(house, points);
        }
    }

    /// A tap with the void tool (1.3): the next corner; on the first corner the closed
    /// outline becomes the floor void edit.
    pub fn void_click(
        &mut self,
        house: &House,
        px: Vec2,
        viewport: Vec2,
    ) -> Option<floorlight_house::edit::EditCommand> {
        let f = house.floors.get(self.floor)?;
        let cursor = self.plan.screen_to_floor(px, viewport);
        let opts = self.snap_opts();
        let points = self.area.click(f, cursor, opts)?;
        self.area.cancel();
        Some(floorlight_house::edit::EditCommand::AddVoid {
            floor: f.id.clone(),
            points,
        })
    }

    /// Enter with the void tool: closes the outline (3 corners or more) into the edit.
    pub fn close_void(&mut self, house: &House) -> Option<floorlight_house::edit::EditCommand> {
        let f = house.floors.get(self.floor)?;
        let points = self.area.close()?;
        self.area.cancel();
        Some(floorlight_house::edit::EditCommand::AddVoid {
            floor: f.id.clone(),
            points,
        })
    }

    /// Enter with the area tool: closes the area (3 corners or more) and asks for its
    /// name.
    pub fn close_area(&mut self, house: &House) {
        if let Some(points) = self.area.close() {
            self.prompt_area(house, points);
        }
    }

    fn prompt_area(&mut self, house: &House, points: Vec<(f32, f32)>) {
        let Some(f) = house.floors.get(self.floor) else {
            return;
        };
        self.room_prompt = Some(RoomPrompt {
            floor: f.id.clone(),
            boundary: Vec::new(),
            name: String::new(),
            number: f.rooms.iter().filter(|r| r.outdoor).count() + 1,
            area: points,
        });
    }

    /// Draws the room name prompt; OK queues the edit in `pending`.
    pub fn show_room_prompt(&mut self, ctx: &egui::Context, i18n: &crate::I18n) {
        let Some(p) = &mut self.room_prompt else {
            return;
        };
        let mut args = fluent_bundle::FluentArgs::new();
        args.set("number", p.number);
        let area = !p.area.is_empty();
        let (default_key, title_key) = if area {
            ("editor-area-default", "editor-area-title")
        } else {
            ("editor-room-default", "editor-room-title")
        };
        let default = i18n.t_args(default_key, Some(&args)).into_owned();
        let (mut ok, mut cancel) = (false, false);
        let title = i18n.t(title_key);
        crate::ds::surfaces::Dialog::new("room-prompt", &title)
            .width(300.0)
            .show(ctx, |ui| {
                let r = crate::ds::widgets::TextField::new(&mut p.name)
                    .id(egui::Id::unique("room-prompt-name"))
                    .placeholder(&default)
                    .show(ui);
                r.request_focus();
                ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    ok |= form::action(
                        ui,
                        &i18n.t("editor-ok"),
                        crate::ds::widgets::ButtonKind::Primary,
                    );
                    cancel |= form::action(
                        ui,
                        &i18n.t("editor-cancel"),
                        crate::ds::widgets::ButtonKind::Ghost,
                    );
                });
            });
        if cancel {
            self.room_prompt = None;
        } else if ok && let Some(cmd) = self.confirm_room(&default) {
            self.pending.push(cmd);
        }
    }

    /// The user confirmed the name prompt; `default_name` is used when nothing was typed.
    pub fn confirm_room(&mut self, default_name: &str) -> Option<EditCommand> {
        let p = self.room_prompt.take()?;
        let name = if p.name.trim().is_empty() {
            default_name.to_owned()
        } else {
            p.name.trim().to_owned()
        };
        if !p.area.is_empty() {
            self.area.cancel();
            return Some(EditCommand::AddArea {
                floor: p.floor,
                points: p.area,
                name,
            });
        }
        Some(EditCommand::AddRoom {
            floor: p.floor,
            boundary: p.boundary,
            name,
            exterior: true,
        })
    }

    /// Applies an edit; on error the house is unchanged and `message` says why. Returns
    /// the floors to rebuild.
    pub fn apply(&mut self, house: &mut House, cmd: EditCommand) -> Option<Vec<FloorId>> {
        if !self.allowed(house, &cmd) {
            self.message =
                Some(floorlight_house::edit::EditError::Refused("touch-scope".into()).to_string());
            return None;
        }
        match self.stack.apply(house, cmd) {
            Ok(floors) => {
                self.message = None;
                self.dirty = true;
                Some(floors)
            }
            // a refusal is shown as its Fluent key (`edit-refused-<code>`, review M5)
            Err(floorlight_house::edit::EditError::Refused(code)) => {
                self.message = Some(format!("edit-refused-{code}"));
                None
            }
            Err(e) => {
                self.message = Some(e.to_string());
                None
            }
        }
    }

    pub fn undo(&mut self, house: &mut House) -> Option<Vec<FloorId>> {
        self.message = None;
        let r = self.stack.undo(house);
        self.dirty |= r.is_some();
        r
    }

    pub fn redo(&mut self, house: &mut House) -> Option<Vec<FloorId>> {
        self.message = None;
        let r = self.stack.redo(house);
        self.dirty |= r.is_some();
        r
    }

    /// Doors and windows as floor-plan symbols: from above, the lintel hides them.
    fn draw_openings(
        &self,
        painter: &egui::Painter,
        f: &floorlight_house::Floor,
        viewport: Vec2,
        background: [f32; 4],
    ) {
        let to_pos = |p: Vec2| {
            let s = self.plan.floor_to_screen(p, viewport);
            egui::pos2(s.x, s.y)
        };
        let px = |m: f32| m / self.plan.m_per_px;
        let [r, g, b, _] = background;
        let gap = egui::Color32::from(egui::Rgba::from_rgb(r, g, b));
        let tk = crate::ds::tokens(painter.ctx());
        let line = egui::Stroke::new(1.5, tk.dim);
        let mut symbols = Vec::new();
        symbols::opening_symbols(f, &mut symbols);
        for s in &symbols {
            let along = (s.end - s.start).normalize_or_zero();
            let across = along.perp() * (s.thickness / 2.0);
            painter.line_segment(
                [to_pos(s.start), to_pos(s.end)],
                egui::Stroke::new(px(s.thickness) + 2.0, gap),
            );
            for end in [s.start, s.end] {
                painter.line_segment([to_pos(end - across), to_pos(end + across)], line);
            }
            match s.kind {
                floorlight_house::OpeningKind::Door => {
                    let width = s.start.distance(s.end);
                    painter.line_segment(
                        [to_pos(s.hinge), to_pos(s.hinge + s.open_dir * width)],
                        line,
                    );
                    const STEPS: usize = 16;
                    let arc: Vec<egui::Pos2> = (0..=STEPS)
                        .map(|i| {
                            let a = i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
                            to_pos(s.hinge + (along * a.cos() + s.open_dir * a.sin()) * width)
                        })
                        .collect();
                    painter.add(egui::Shape::line(
                        arc,
                        egui::Stroke::new(1.0, line.color.gamma_multiply(0.7)),
                    ));
                }
                floorlight_house::OpeningKind::Window => {
                    for k in [-0.5, 0.0, 0.5] {
                        let o = across * k;
                        painter.line_segment([to_pos(s.start + o), to_pos(s.end + o)], line);
                    }
                }
                floorlight_house::OpeningKind::DoubleWindow => {
                    // the glazing lines and the centre mullion across them (F7)
                    for k in [-0.5, 0.0, 0.5] {
                        let o = across * k;
                        painter.line_segment([to_pos(s.start + o), to_pos(s.end + o)], line);
                    }
                    let mid = (s.start + s.end) / 2.0;
                    painter.line_segment([to_pos(mid - across), to_pos(mid + across)], line);
                }
            }
        }
    }

    /// Draws the plan overlay: grid, door and window symbols, nodes, the selection and the
    /// last error. `background` is the scene's clear colour (linear RGBA); openings are cut
    /// out of the walls with it.
    pub fn draw_plan(
        &self,
        ui: &egui::Ui,
        house: &House,
        viewport: Vec2,
        background: [f32; 4],
        stage: egui::Rect,
    ) {
        let tk = crate::ds::tokens(ui.ctx());
        // the overlay stays on the stage, never over the header or the context bar
        let painter = ui
            .ctx()
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(stage);
        let to_pos = |p: Vec2| {
            let s = self.plan.floor_to_screen(p, viewport);
            egui::pos2(s.x, s.y)
        };
        // the floor-plan underlay first, under the grid and the symbols (1.3)
        self.draw_underlay(&painter, house, &to_pos, &tk);
        let px_per_cell = self.grid_m / self.plan.m_per_px;
        if px_per_cell >= 4.0 {
            let min = self
                .plan
                .screen_to_floor(Vec2::new(0.0, viewport.y), viewport);
            let max = self
                .plan
                .screen_to_floor(Vec2::new(viewport.x, 0.0), viewport);
            // the design's plan grid: hairlines in `line`, every metre in `line2` (§5.6)
            let thin = egui::Stroke::new(1.0, tk.line);
            let thick = egui::Stroke::new(1.0, tk.line2);
            let lines = |lo: f32, hi: f32| {
                let first = (lo / self.grid_m).floor() as i64;
                let last = (hi / self.grid_m).ceil() as i64;
                first..=last
            };
            let per_m = (1.0 / self.grid_m).round().max(1.0) as i64;
            for i in lines(min.x, max.x) {
                let x = i as f32 * self.grid_m;
                let stroke = if i % per_m == 0 { thick } else { thin };
                painter.line_segment(
                    [to_pos(Vec2::new(x, min.y)), to_pos(Vec2::new(x, max.y))],
                    stroke,
                );
            }
            for i in lines(min.y, max.y) {
                let y = i as f32 * self.grid_m;
                let stroke = if i % per_m == 0 { thick } else { thin };
                painter.line_segment(
                    [to_pos(Vec2::new(min.x, y)), to_pos(Vec2::new(max.x, y))],
                    stroke,
                );
            }
        }
        let Some(f) = house.floors.get(self.floor) else {
            return;
        };
        let accent = tk.accent;
        self.draw_openings(&painter, f, viewport, background);
        for g in &self.gaps {
            if let Some(&p) = f.nodes.get(g) {
                painter.circle_stroke(
                    to_pos(Vec2::from(p)),
                    10.0,
                    egui::Stroke::new(2.5, tk.alert),
                );
            }
        }
        for (id, &p) in &f.nodes {
            let selected = self.selection == Some(Hit::Node(id.clone()));
            let r = if selected { 6.0 } else { 3.0 };
            let c = if selected { accent } else { tk.dim };
            painter.circle_filled(to_pos(Vec2::from(p)), r, c);
        }
        // the wall being drawn, the live segment and its length
        let draft = egui::Stroke::new(2.0, accent);
        for pair in self.wall.points.windows(2) {
            painter.line_segment([to_pos(pair[0].1), to_pos(pair[1].1)], draft);
        }
        if self.tool == tools::Tool::Wall
            && let Some(hover) = self.hover
        {
            let cursor = self.plan.screen_to_floor(hover, viewport);
            if let Some((a, b)) = self.wall.preview(f, cursor, self.snap_opts()) {
                painter.line_segment([to_pos(a), to_pos(b)], egui::Stroke::new(1.5, accent));
                let mid = to_pos((a + b) / 2.0);
                let label = if self.wall.typed.is_empty() {
                    format!("{:.2} m", a.distance(b))
                } else {
                    format!("{} m · Enter", self.wall.typed)
                };
                painter.text(
                    mid + egui::vec2(8.0, -8.0),
                    egui::Align2::LEFT_BOTTOM,
                    label,
                    crate::ds::text::font(crate::ds::text::Weight::Mono, tk.size.eyebrow),
                    tk.text,
                );
            } else {
                let s = floorlight_house::snap::snap(f, cursor, None, self.snap_opts());
                painter.circle_stroke(to_pos(s.pos), 5.0, egui::Stroke::new(1.5, accent));
            }
        }
        // the outdoor area being drawn (P9.4): its corners, the live edge, the closing edge
        if !self.area.points.is_empty() {
            for pair in self.area.points.windows(2) {
                painter.line_segment([to_pos(pair[0]), to_pos(pair[1])], draft);
            }
            for &p in &self.area.points {
                painter.circle_filled(to_pos(p), 3.5, accent);
            }
            if matches!(self.tool, tools::Tool::Area | tools::Tool::Void)
                && let Some(hover) = self.hover
            {
                let cursor = self.plan.screen_to_floor(hover, viewport);
                if let Some((a, b)) = self.area.preview(f, cursor, self.snap_opts()) {
                    let thin = egui::Stroke::new(1.5, accent);
                    painter.line_segment([to_pos(a), to_pos(b)], thin);
                    if self.area.points.len() >= 2 {
                        let back = egui::Stroke::new(1.0, accent.gamma_multiply(0.5));
                        painter.line_segment([to_pos(b), to_pos(self.area.points[0])], back);
                    }
                }
            }
            // the first corner closes the area
            painter.circle_stroke(
                to_pos(self.area.points[0]),
                7.0,
                egui::Stroke::new(1.5, accent),
            );
        }
        let along = |w: &floorlight_house::Wall, s: f32, e: f32| -> Option<[egui::Pos2; 2]> {
            let a = Vec2::from(*f.nodes.get(&w.from)?);
            let b = Vec2::from(*f.nodes.get(&w.to)?);
            let d = (b - a).normalize_or_zero();
            Some([to_pos(a + d * s), to_pos(a + d * e)])
        };
        if let Some((w, o, off)) = &self.drag
            && let Some(wall) = f.walls.iter().find(|x| &x.id == w)
            && let Some(op) = wall.openings.iter().find(|x| &x.id == o)
            && let Some(seg) = along(wall, *off, off + op.width)
        {
            painter.line_segment(seg, egui::Stroke::new(5.0, accent.gamma_multiply(0.6)));
        }
        // the placement ghost, exactly where a click would place (P8.12.1, D37)
        match self.ghost(house, viewport) {
            Some(Ghost::Opening {
                wall,
                offset,
                width,
            }) => {
                if let Some(w) = f.walls.iter().find(|x| x.id == wall)
                    && let Some(seg) = along(w, offset, offset + width)
                {
                    painter.line_segment(seg, egui::Stroke::new(5.0, accent.gamma_multiply(0.5)));
                }
            }
            Some(Ghost::Object { at, size, yaw }) => {
                let (s, c) = yaw.to_radians().sin_cos();
                let corner = |x: f32, y: f32| {
                    let v = Vec2::new(x * size.x / 2.0, y * size.y / 2.0);
                    to_pos(at + Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c))
                };
                let pts = vec![
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ];
                painter.add(egui::Shape::convex_polygon(
                    pts,
                    accent.gamma_multiply(0.25),
                    egui::Stroke::new(1.5, accent.gamma_multiply(0.5)),
                ));
            }
            None => {}
        }
        self.draw_gizmo(&painter, house, viewport);
        match &self.selection {
            Some(Hit::Opening(w, o)) => {
                if let Some(wall) = f.walls.iter().find(|x| &x.id == w)
                    && let Some(op) = wall.openings.iter().find(|x| &x.id == o)
                    && let Some(seg) = along(wall, op.offset, op.offset + op.width)
                {
                    // a halo in the background colour: the accent shows on dark walls too
                    painter.line_segment(seg, egui::Stroke::new(9.0, tk.bg));
                    painter.line_segment(seg, egui::Stroke::new(5.0, accent));
                }
            }
            Some(Hit::Wall(w)) => {
                if let Some(w) = f.walls.iter().find(|x| &x.id == w)
                    && let (Some(&a), Some(&b)) = (f.nodes.get(&w.from), f.nodes.get(&w.to))
                {
                    let seg = [to_pos(Vec2::from(a)), to_pos(Vec2::from(b))];
                    painter.line_segment(seg, egui::Stroke::new(7.0, tk.bg));
                    painter.line_segment(seg, egui::Stroke::new(3.0, accent));
                }
            }
            _ => {}
        }
    }
}
