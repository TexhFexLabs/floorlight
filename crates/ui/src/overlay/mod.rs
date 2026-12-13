//! Overlays in the 3D scene (P4.1.1): information and controls anchored at a world point,
//! drawn at constant screen size over the 3D pass.
//!
//! [`OverlaySet`] holds the widgets of one house. Each drawn frame it selects the
//! candidates (visibility, marker density, floor, distance, zoom), projects them and hands
//! them to the [`layout::OverlayLayout`] solver, which fades them with distance and hides
//! the lower priority one of two overlapping overlays, with a hysteresis against flicker.
//! [`draw_overlays`] then paints the lamp markers and the placements with egui.
//!
//! Device overlays are callouts (P8.2.4): a pill above the anchor on a leader line, placed
//! to the right of the anchor or, when that is blocked, mirrored to its left.

pub mod artwork;
pub mod callout;
pub mod climate;
pub mod contact;
pub mod format;
pub mod lamps;
pub mod layout;
pub mod media;
pub mod room;
pub mod sensor;
pub mod server;
pub mod station;

use std::collections::HashMap;

use floorlight_core::Replica;
use floorlight_house::{House, ObjectId, OverlayVisibility};
use floorlight_protocol::{Command, EntityRef};
use floorlight_render::OrbitCamera;
use floorlight_render::views::{
    FloorView, FloorVisual, HIDDEN_ALPHA, HIDDEN_SCALE, Slabs, floor_states_into,
};
use glam::{Vec2, Vec3};

pub use layout::{Candidate, HYSTERESIS_PX, OverlayLayout, Placement};

use crate::{DeviceRegistry, I18n};

/// Overlays farther than this from the camera are hidden (phase 4 plan D5; raised from 30
/// to 50 m in phase 8, D25: the design's whole-house home view sits about 25 m away).
pub const OVERLAY_MAX_DIST_M: f32 = 50.0;

/// Media cards float this far above their object.
pub const MEDIA_CARD_LIFT_M: f32 = 0.2;

/// Text along a wall steeper than this on screen stands upright instead (radians, 65°).
pub const MAX_WALL_TEXT_ANGLE: f32 = 1.13;

/// Stable per house: the index in the [`OverlaySet`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct OverlayId(pub u32);

/// Whether an overlay is shown with the "Important" marker density and in the exploded view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Importance {
    Normal,
    Important,
}

/// The viewer's marker density (a per-device preference).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MarkerDensity {
    None,
    Important,
    #[default]
    All,
}

impl MarkerDensity {
    /// The `config.toml` / `localStorage` spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Important => "important",
            Self::All => "all",
        }
    }

    /// The inverse of [`MarkerDensity::as_str`].
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "none" => Some(Self::None),
            "important" => Some(Self::Important),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

/// Slider throttles and local values of the controls on overlays, per overlay.
#[derive(Default)]
pub struct OverlayMemory {
    panels: HashMap<OverlayId, crate::panel::PanelMemory>,
}

impl OverlayMemory {
    /// The memory of overlay `id`, created on first use.
    pub fn of(&mut self, id: OverlayId) -> &mut crate::panel::PanelMemory {
        self.panels.entry(id).or_default()
    }

    /// Forgets everything (a new house).
    pub fn clear(&mut self) {
        self.panels.clear();
    }
}

/// What a widget gets while it draws itself.
pub struct OverlayCtx<'a> {
    /// The overlay being drawn.
    pub id: OverlayId,
    pub replica: &'a Replica,
    pub i18n: &'a I18n,
    pub now_ms: u64,
    /// `false` while disconnected: controls are shown but disabled.
    pub enabled: bool,
    /// From the distance fade.
    pub alpha: f32,
    /// The projected anchor (a callout's leader starts here).
    pub anchor: egui::Pos2,
    /// The screen angle the overlay lies at (radians; the room tag along its wall, U38).
    pub angle: f32,
    /// The callout sits on the mirrored side of its anchor.
    pub mirrored: bool,
    /// The object of the open detail panel (its lamp gets the accent ring).
    pub selected: Option<&'a ObjectId>,
    /// Callouts may show a warning or alert tint (off when the device shows no alerts,
    /// P10.6.4).
    pub status_tint: bool,
    pub memory: &'a mut OverlayMemory,
    /// Commands the widget's controls produced this frame.
    pub commands: &'a mut Vec<Command>,
    /// Set to open an object's detail panel.
    pub open_panel: &'a mut Option<ObjectId>,
    /// Set to open a server's dashboard page (P4.4.4).
    pub open_dashboard: &'a mut Option<Box<str>>,
    /// Set to open the floating info card (P8.4.4).
    pub open_card: &'a mut Option<crate::info_card::InfoTarget>,
    /// Wall-clock time (ms since the Unix epoch), for "open for 4 min".
    pub unix_ms: u64,
    /// Media artwork textures (P4.2.1).
    pub artwork: &'a mut artwork::ArtworkCache,
    /// Overlays paint only here: the stage without the docked detail panel or sheet, so
    /// they stay behind it (preview 4).
    pub clip: egui::Rect,
}

/// One kind of overlay.
pub trait OverlayWidget: Send + Sync {
    /// World-space anchor (the normal, not exploded, floor position).
    fn anchor(&self) -> Vec3;
    /// Higher wins collisions.
    fn priority(&self) -> u8;
    fn importance(&self, replica: &Replica) -> Importance;
    /// Logical px; constant on screen.
    fn size_hint(&self) -> egui::Vec2;
    fn ui(&self, ui: &mut egui::Ui, ctx: &mut OverlayCtx<'_>);
    /// Index of the floor in the house.
    fn floor(&self) -> usize;
    /// The entities it shows (for the redraw policy).
    fn entities(&self) -> &[EntityRef];
    /// How it shows them: numbers refresh at the numeric cadence (P4.1.2).
    fn class(&self) -> crate::app::redraw::Class {
        crate::app::redraw::Class::Discrete
    }
    fn visibility(&self) -> OverlayVisibility {
        OverlayVisibility::Always
    }
    /// For [`OverlayVisibility::WhenActive`]: whether the device is active now.
    fn active(&self, _replica: &Replica) -> bool {
        true
    }
    /// Shown only while the camera is closer than [`OverlayView::label_dist`].
    fn needs_zoom(&self) -> bool {
        false
    }
    /// Whether this overlay has something to show (e.g. a server overlay whose server id
    /// is unknown returns `false`, so it takes no space in layout; P4.4.4).
    fn has_content(&self, _replica: &Replica) -> bool {
        true
    }
    /// A callout sits above its anchor on a leader line and may mirror to the other side
    /// on collision; other overlays are centred on the anchor.
    fn callout(&self) -> bool {
        false
    }
    /// Where the overlay stands for a camera at `eye` (the room tag moves to the back
    /// corner, B6); [`OverlayWidget::anchor`] by default. Must not allocate.
    fn anchor_at(&self, _eye: Vec3) -> Vec3 {
        self.anchor()
    }
    /// A line in the world to lie along (the room tag on its back wall, U38): the overlay
    /// is drawn at its middle, turned to its screen angle. `None`: upright at
    /// [`OverlayWidget::anchor_at`]. Must not allocate.
    fn wall_line(&self, _eye: Vec3) -> Option<(Vec3, Vec3)> {
        None
    }
    /// The house object this overlay belongs to, if any: its open panel brings a faded
    /// overlay back to full strength (ADR 0044).
    fn object(&self) -> Option<&ObjectId> {
        None
    }
}

/// `(alpha factor, scale)` of a marker: faded and smaller while it is under a higher
/// floor's slab, full on hover, selection or an open panel (ADR 0044).
pub fn emphasis(hidden: bool, hovered: bool, selected: bool) -> (f32, f32) {
    if hidden && !hovered && !selected {
        (HIDDEN_ALPHA, HIDDEN_SCALE)
    } else {
        (1.0, 1.0)
    }
}

/// The gap overlays keep to the edge of the 3D view, logical px.
const EDGE_MARGIN_PX: f32 = 8.0;

/// The view state the selection rules depend on.
#[derive(Clone, Copy)]
pub struct OverlayView<'a> {
    pub replica: &'a Replica,
    pub density: MarkerDensity,
    pub active_floor: Option<usize>,
    pub exploded: bool,
    pub max_dist: f32,
    pub label_dist: f32,
}

/// The overlays of one house and the per-frame buffers.
#[derive(Default)]
pub struct OverlaySet {
    widgets: Vec<Box<dyn OverlayWidget>>,
    /// (elevation, height) per floor, for the exploded offsets.
    floors: Vec<(f32, f32)>,
    visuals: Vec<FloorVisual>,
    /// The room slabs, for the hidden-marker test (ADR 0044).
    slabs: Slabs,
    /// Per widget: under a higher floor's slab in the last update.
    hidden: Vec<bool>,
    /// Per widget: the screen angle it lies at (0 = upright; U38).
    angles: Vec<f32>,
    /// The walls are low (all low, or the exploded view): room tags stand upright in
    /// their corner instead of lying along a wall.
    walls_low: bool,
    cands: Vec<Candidate>,
    layout: OverlayLayout,
    lamps: Vec<lamps::LampMarker>,
    lamps_shown: Vec<lamps::ShownLamp>,
}

impl OverlaySet {
    /// The built-in overlays of `house`: room labels, climate badges, station widgets,
    /// media cards and server mini overlays.
    pub fn from_house(house: &House, registry: &DeviceRegistry) -> Self {
        Self::from_house_with_dashboards(house, registry, None, None)
    }

    /// Like [`OverlaySet::from_house`], also binding each server object's dashboard tile
    /// entities so the redraw policy knows about them (P4.4.4), and placing room climate
    /// badges for sensor objects whose kind the replica knows (P5.F.3).
    pub fn from_house_with_dashboards(
        house: &House,
        registry: &DeviceRegistry,
        dashboards: Option<&floorlight_protocol::dash::Dashboards>,
        replica: Option<&Replica>,
    ) -> Self {
        let _ = registry;
        let mut widgets: Vec<Box<dyn OverlayWidget>> = Vec::new();
        // explicit room climate, plus sensor objects once their kind is known (P5.F.3)
        let empty = Replica::new();
        let climate = crate::climate::effective_climate(house, replica.unwrap_or(&empty));
        for (fi, f) in house.floors.iter().enumerate() {
            for (ri, r) in f.rooms.iter().enumerate() {
                let pts: Vec<glam::Vec2> = r
                    .boundary
                    .iter()
                    .filter_map(|n| f.nodes.get(n).map(|&(x, y)| glam::Vec2::new(x, y)))
                    .collect();
                let Some(corners) = room::RoomCorners::new(&pts, f.elevation + room::TAG_LIFT_M)
                else {
                    continue;
                };
                // one tag per room: with values when it has sensors (B6)
                let badge = climate
                    .iter()
                    .find(|c| c.floor == fi && c.room == ri)
                    .and_then(|c| climate::ClimateBadge::new(corners.clone(), fi, &r.name, c));
                match badge {
                    Some(b) => widgets.push(Box::new(b)),
                    None => widgets.push(Box::new(room::RoomLabel {
                        corners,
                        floor: fi,
                        name: r.name.clone(),
                    })),
                }
            }
        }
        // station widgets (P4.3.1), indoors or outdoors
        let profiles = std::sync::Arc::new(crate::profiles::ProfileRegistry::builtin());
        for (fi, f) in house.floors.iter().enumerate() {
            for o in &f.objects {
                let Some(b) = &o.station else { continue };
                if b.shown.is_empty() {
                    continue;
                }
                let top = f.elevation + o.pos.2 + o.size.2 + MEDIA_CARD_LIFT_M;
                widgets.push(Box::new(station::StationWidget::new(
                    Vec3::new(o.pos.0, o.pos.1, top),
                    fi,
                    o.id.clone(),
                    b.clone(),
                    profiles.clone(),
                )));
            }
        }
        // value badges above bound sensor objects (phase 6 plan, Task 5.F.2)
        for (fi, f) in house.floors.iter().enumerate() {
            for o in &f.objects {
                let floorlight_house::ObjectKind::Sensor(
                    floorlight_house::SensorKind::Climate | floorlight_house::SensorKind::Generic,
                ) = &o.kind
                else {
                    continue;
                };
                let Some(e) = &o.entity else { continue };
                let e = e.to_ref();
                if e.domain() != "sensor" {
                    continue;
                }
                let top = f.elevation + o.pos.2 + o.size.2 + MEDIA_CARD_LIFT_M;
                widgets.push(Box::new(sensor::SensorBadge::new(
                    Vec3::new(o.pos.0, o.pos.1, top),
                    fi,
                    o.id.clone(),
                    e,
                )));
            }
        }
        // media cards above media players (P4.2.1)
        for (fi, f) in house.floors.iter().enumerate() {
            for o in &f.objects {
                let Some(e) = &o.entity else { continue };
                let e = e.to_ref();
                let explicit_media = o.device.as_deref() == Some("media");
                if e.domain() != "media_player" && !explicit_media {
                    continue;
                }
                let top = f.elevation + o.pos.2 + o.size.2 + MEDIA_CARD_LIFT_M;
                widgets.push(Box::new(media::MediaCard::new(
                    Vec3::new(o.pos.0, o.pos.1, top),
                    fi,
                    o.id.clone(),
                    e,
                    o.overlay
                        .as_ref()
                        .map_or_else(Default::default, |p| p.visibility),
                )));
            }
        }
        // door and window contacts, while open (P8.4.4)
        for (fi, f) in house.floors.iter().enumerate() {
            for w in &f.walls {
                let (Some(a), Some(b)) = (f.nodes.get(&w.from), f.nodes.get(&w.to)) else {
                    continue;
                };
                let (a, b) = (glam::Vec2::new(a.0, a.1), glam::Vec2::new(b.0, b.1));
                let dir = (b - a).normalize_or_zero();
                for o in &w.openings {
                    let door = o.kind == floorlight_house::OpeningKind::Door;
                    match (&o.contact, &o.contact_right) {
                        (Some(left), Some(right)) if left != right => {
                            for (c, frac) in [(left, 0.25), (right, 0.75)] {
                                let p = a + dir * (o.offset + o.width * frac);
                                widgets.push(Box::new(contact::ContactCallout::new(
                                    Vec3::new(p.x, p.y, f.elevation + o.sill + o.height),
                                    fi,
                                    door,
                                    c.to_ref(),
                                )));
                            }
                        }
                        (Some(c), _) | (None, Some(c)) => {
                            let p = a + dir * (o.offset + o.width * 0.5);
                            widgets.push(Box::new(contact::ContactCallout::new(
                                Vec3::new(p.x, p.y, f.elevation + o.sill + o.height),
                                fi,
                                door,
                                c.to_ref(),
                            )));
                        }
                        (None, None) => {}
                    }
                }
            }
        }
        // server object mini overlays (P4.4.4)
        for (fi, f) in house.floors.iter().enumerate() {
            for o in &f.objects {
                let Some(srv_id) = &o.server else { continue };
                let top = f.elevation + o.pos.2 + o.size.2 + MEDIA_CARD_LIFT_M;
                let entities = dashboards
                    .and_then(|d| d.server(srv_id))
                    .map(|s| {
                        let mut out = Vec::new();
                        for e in s.tiles.iter().flat_map(|t| &t.entities) {
                            if !out.contains(e) {
                                out.push(e.clone());
                            }
                        }
                        out
                    })
                    .unwrap_or_default();
                widgets.push(Box::new(server::ServerMini::new(
                    Vec3::new(o.pos.0, o.pos.1, top),
                    fi,
                    srv_id.clone(),
                    o.overlay
                        .as_ref()
                        .map_or_else(Default::default, |p| p.visibility),
                    entities,
                )));
            }
        }
        Self::with_widgets(house, widgets)
    }

    /// A set with the given widgets (tests and custom builds).
    pub fn with_widgets(house: &House, widgets: Vec<Box<dyn OverlayWidget>>) -> Self {
        let n = widgets.len();
        let lamps = lamps::from_house(house);
        Self {
            lamps_shown: Vec::with_capacity(lamps.len()),
            lamps,
            widgets,
            floors: house
                .floors
                .iter()
                .map(|f| (f.elevation, f.height))
                .collect(),
            visuals: Vec::with_capacity(house.floors.len()),
            slabs: Slabs::from_house(house),
            hidden: vec![false; n],
            angles: vec![0.0; n],
            walls_low: false,
            cands: Vec::with_capacity(n),
            layout: OverlayLayout::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.widgets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }

    /// All widgets with their ids.
    pub fn iter(&self) -> impl Iterator<Item = (OverlayId, &dyn OverlayWidget)> {
        self.widgets
            .iter()
            .enumerate()
            .map(|(i, w)| (OverlayId(i as u32), w.as_ref()))
    }

    pub fn widget(&self, id: OverlayId) -> &dyn OverlayWidget {
        self.widgets[id.0 as usize].as_ref()
    }

    /// Whether `w` passes the selection rules that do not depend on the camera.
    pub fn selected(w: &dyn OverlayWidget, view: &OverlayView<'_>) -> bool {
        if !w.has_content(view.replica) {
            return false;
        }
        match w.visibility() {
            OverlayVisibility::Never => return false,
            OverlayVisibility::WhenActive if !w.active(view.replica) => return false,
            _ => {}
        }
        match view.density {
            MarkerDensity::None => return false,
            MarkerDensity::Important => {
                if w.importance(view.replica) != Importance::Important {
                    return false;
                }
            }
            MarkerDensity::All => {}
        }
        if view.exploded {
            let filter = FloorView::Exploded.overlays();
            if filter == floorlight_render::views::OverlayFilter::ImportantOnly
                && w.importance(view.replica) != Importance::Important
            {
                return false;
            }
        } else if let Some(a) = view.active_floor
            && w.floor() != a
        {
            return false;
        }
        true
    }

    /// Selects, projects and lays out the overlays for this frame. Allocation-free once
    /// the buffers have grown.
    /// Screen areas the chrome takes (logical px): overlays keep clear of them.
    pub fn set_keep_out(&mut self, rects: impl IntoIterator<Item = (Vec2, Vec2)>) {
        self.layout.set_keep_out(rects);
    }

    pub fn update(
        &mut self,
        camera: &OrbitCamera,
        viewport: Vec2,
        view: OverlayView<'_>,
    ) -> &[Placement] {
        let view_proj = camera.view_proj(viewport);
        let eye = camera.eye();
        let fv = if view.exploded {
            FloorView::Exploded
        } else {
            FloorView::Normal {
                active: view.active_floor,
            }
        };
        floor_states_into(&self.floors, fv, &mut self.visuals);
        self.cands.clear();
        self.hidden.fill(false);
        self.angles.fill(0.0);
        for (i, w) in self.widgets.iter().enumerate() {
            let w = w.as_ref();
            if !Self::selected(w, &view) {
                continue;
            }
            let lift = self.visuals.get(w.floor()).map_or(0.0, |v| v.z_offset);
            let mut anchor = w.anchor_at(eye) + Vec3::Z * lift;
            // along the back wall when it stands and reads well (U38)
            if !self.walls_low
                && !view.exploded
                && let Some((a, b)) = w.wall_line(eye)
            {
                let (a, b) = (a + Vec3::Z * lift, b + Vec3::Z * lift);
                let project = |p| crate::app::state::project(view_proj, p, viewport);
                if let (Some(pa), Some(pb)) = (project(a), project(b)) {
                    let d = pb - pa;
                    let mut ang = d.y.atan2(d.x);
                    if ang > std::f32::consts::FRAC_PI_2 {
                        ang -= std::f32::consts::PI;
                    } else if ang < -std::f32::consts::FRAC_PI_2 {
                        ang += std::f32::consts::PI;
                    }
                    // a wall seen almost end-on would set the text on its side
                    if ang.abs() <= MAX_WALL_TEXT_ANGLE && d.length() > 40.0 {
                        anchor = (a + b) * 0.5;
                        self.angles[i] = ang;
                    }
                }
            }
            let dist = anchor.distance(eye);
            if dist.is_nan() || dist >= view.max_dist {
                continue;
            }
            // zoomed in = near the overlay's home (the room's middle for a tag in its
            // back corner)
            if w.needs_zoom() && (w.anchor() + Vec3::Z * lift).distance(eye) > view.label_dist {
                continue;
            }
            let Some(at) = crate::app::state::project(view_proj, anchor, viewport) else {
                continue;
            };
            let s = w.size_hint();
            let size = Vec2::new(s.x, s.y);
            let (centre, alts) = if w.callout() {
                (
                    callout::centre(at, size, false),
                    [Some(callout::centre(at, size, true))],
                )
            } else {
                (at, [None])
            };
            // entirely off screen
            let (min, max) = (centre - size * 0.5, centre + size * 0.5);
            if max.x < 0.0 || max.y < 0.0 || min.x > viewport.x || min.y > viewport.y {
                continue;
            }
            self.hidden[i] = self.slabs.occluded(eye, anchor, w.floor(), &self.visuals);
            self.cands.push(Candidate {
                id: OverlayId(i as u32),
                anchor: at,
                centre,
                alts,
                size,
                priority: w.priority(),
                dist,
            });
        }
        self.update_lamps(view_proj, eye, viewport, &view);
        // a callout must not stick out of the screen edge (owner test 1.3.0-rc.1)
        self.layout.set_bounds(
            Vec2::splat(EDGE_MARGIN_PX),
            viewport - Vec2::splat(EDGE_MARGIN_PX),
        );
        self.layout.solve(&self.cands, view.max_dist)
    }

    /// Projects the lamp markers: none with density None, only lit ones with Important,
    /// on the floors the overlays use.
    fn update_lamps(
        &mut self,
        view_proj: glam::Mat4,
        eye: Vec3,
        viewport: Vec2,
        view: &OverlayView<'_>,
    ) {
        self.lamps_shown.clear();
        if view.density == MarkerDensity::None {
            return;
        }
        for (index, l) in self.lamps.iter().enumerate() {
            if !view.exploded && view.active_floor.is_some_and(|a| a != l.floor) {
                continue;
            }
            if view.density == MarkerDensity::Important && lamps::lit(view.replica, l).is_none() {
                continue;
            }
            let lift = Vec3::Z * self.visuals.get(l.floor).map_or(0.0, |v| v.z_offset);
            let top = l.top + lift;
            if top.distance(eye) >= view.max_dist {
                continue;
            }
            let project = |p: Vec3| crate::app::state::project(view_proj, p, viewport);
            let (Some(t), Some(f)) = (project(top), project(l.foot + lift)) else {
                continue;
            };
            if t.x < 0.0 || t.y < 0.0 || t.x > viewport.x || t.y > viewport.y {
                continue;
            }
            self.lamps_shown.push(lamps::ShownLamp {
                index,
                top: t,
                foot: f,
                hidden: self.slabs.occluded(eye, top, l.floor, &self.visuals),
            });
        }
    }

    /// The lamp markers of the last [`OverlaySet::update`].
    pub fn lamps_shown(&self) -> &[lamps::ShownLamp] {
        &self.lamps_shown
    }

    /// The placements of the last [`OverlaySet::update`].
    pub fn shown(&self) -> &[Placement] {
        self.layout.placed()
    }

    /// The screen angle overlay `id` lies at (radians, 0 = upright).
    pub fn angle(&self, id: OverlayId) -> f32 {
        self.angles.get(id.0 as usize).copied().unwrap_or(0.0)
    }

    /// Room tags stand upright in their corner while the walls are low (U38).
    pub fn set_walls_low(&mut self, low: bool) {
        self.walls_low = low;
    }

    /// Whether the overlay was under a higher floor's slab in the last update.
    pub fn is_hidden(&self, id: OverlayId) -> bool {
        self.hidden.get(id.0 as usize).copied().unwrap_or(false)
    }
}

/// The egui id of an overlay's area.
pub fn area_id(id: OverlayId) -> egui::Id {
    egui::Id::unique(("overlay", id.0))
}

/// The egui id of the overlay underlay: lamp markers, callout leaders and anchor dots.
/// An area created before every callout, never interactive, so it stays under them
/// (preview 5: a plain painter layer is drawn after all areas and covered callout text).
pub fn underlay_id() -> egui::Id {
    egui::Id::unique("overlay-underlay")
}

/// The painter of the overlay underlay (see [`underlay_id`]).
pub fn underlay_painter(ctx: &egui::Context) -> egui::Painter {
    ctx.layer_painter(egui::LayerId::new(egui::Order::Background, underlay_id()))
}

/// Paints the shown overlays behind every panel and dialog (`Order::Background`).
pub fn draw_overlays(ctx: &egui::Context, set: &OverlaySet, octx: &mut OverlayCtx<'_>) {
    let clip = octx.clip;
    egui::Area::new(underlay_id())
        .order(egui::Order::Background)
        .fixed_pos(clip.min)
        .interactable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            if !set.lamps_shown.is_empty() {
                let t = crate::ds::tokens(ctx);
                lamps::paint(
                    &ui.painter().with_clip_rect(clip),
                    &set.lamps,
                    &set.lamps_shown,
                    octx.replica,
                    octx.selected,
                    ui.ctx().pointer_hover_pos(),
                    &t,
                );
            }
        });
    let pointer = ctx.pointer_hover_pos();
    for p in set.shown() {
        let w = set.widget(p.id);
        let rect =
            egui::Rect::from_min_max(egui::pos2(p.min.x, p.min.y), egui::pos2(p.max.x, p.max.y));
        let hovered = pointer.is_some_and(|q| rect.contains(q));
        let selected = w.object().is_some_and(|o| octx.selected == Some(o));
        let (fade, scale) = emphasis(set.is_hidden(p.id), hovered, selected);
        octx.id = p.id;
        octx.angle = set.angle(p.id);
        octx.alpha = p.alpha * fade;
        octx.anchor = egui::pos2(p.anchor.x, p.anchor.y);
        octx.mirrored = p.mirrored;
        let size = egui::vec2(p.max.x - p.min.x, p.max.y - p.min.y);
        egui::Area::new(area_id(p.id))
            .order(egui::Order::Background)
            .fixed_pos(egui::pos2(p.min.x, p.min.y))
            .constrain(false)
            // only callouts have controls; a label or badge on top must not swallow a
            // click meant for a callout under it (P8.4.4)
            .interactable(w.callout())
            // the distance fade is the only fade: egui's fade-in would cost frames each
            // time an overlay appears
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(octx.clip));
                ui.multiply_opacity(p.alpha * fade);
                ui.set_max_size(size);
                w.ui(ui, octx);
            });
        if scale != 1.0 {
            // smaller around the anchor; input keeps the full rect, so hovering the
            // faded overlay anywhere brings it back (ADR 0044)
            let a = octx.anchor.to_vec2();
            let t = egui::emath::TSTransform::from_translation(a)
                * egui::emath::TSTransform::from_scaling(scale)
                * egui::emath::TSTransform::from_translation(-a);
            ctx.transform_layer_shapes(
                egui::LayerId::new(egui::Order::Background, area_id(p.id)),
                t,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static DRAWN: AtomicUsize = AtomicUsize::new(0);

    struct Dot(Vec<EntityRef>);
    impl OverlayWidget for Dot {
        fn anchor(&self) -> Vec3 {
            Vec3::ZERO
        }
        fn priority(&self) -> u8 {
            1
        }
        fn importance(&self, _: &Replica) -> Importance {
            Importance::Normal
        }
        fn size_hint(&self) -> egui::Vec2 {
            egui::vec2(40.0, 20.0)
        }
        fn ui(&self, ui: &mut egui::Ui, _: &mut OverlayCtx<'_>) {
            DRAWN.fetch_add(1, Ordering::Relaxed);
            ui.label("dot");
        }
        fn floor(&self) -> usize {
            0
        }
        fn entities(&self) -> &[EntityRef] {
            &self.0
        }
    }

    fn house() -> House {
        floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
            .unwrap()
    }

    /// Plan Task 4.1.1 `overlays_draw_without_a_window`: one overlay paints one area with
    /// its id, and painting it does not ask egui for another frame (no repaint loop).
    #[test]
    fn overlays_draw_without_a_window() {
        let house = house();
        let mut set = OverlaySet::with_widgets(&house, vec![Box::new(Dot(vec![]))]);
        let bounds = crate::app::state::house_bounds(&house).unwrap();
        let camera = OrbitCamera::framing(bounds);
        let replica = Replica::new();
        let viewport = Vec2::new(800.0, 600.0);
        let shown = set.update(
            &camera,
            viewport,
            OverlayView {
                replica: &replica,
                density: MarkerDensity::All,
                active_floor: None,
                exploded: false,
                max_dist: OVERLAY_MAX_DIST_M,
                label_dist: 12.0,
            },
        );
        assert_eq!(shown.len(), 1);
        let ctx = egui::Context::default();
        let i18n = I18n::new("en");
        let mut memory = OverlayMemory::default();
        let mut commands = Vec::new();
        let mut open = None;
        let mut open_dash = None;
        let mut open_card = None;
        let mut art = artwork::ArtworkCache::default();
        let before = DRAWN.load(Ordering::Relaxed);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        // egui settles a new context in its first frames; the steady state is what matters
        const PASSES: usize = 3;
        let mut out = None;
        for _ in 0..PASSES {
            let mut full = ctx.run_ui(raw.clone(), |root| {
                let mut octx = OverlayCtx {
                    id: OverlayId(0),
                    replica: &replica,
                    i18n: &i18n,
                    now_ms: 0,
                    enabled: true,
                    alpha: 1.0,
                    anchor: egui::Pos2::ZERO,
                    angle: 0.0,
                    mirrored: false,
                    selected: None,
                    status_tint: true,
                    memory: &mut memory,
                    commands: &mut commands,
                    open_panel: &mut open,
                    open_dashboard: &mut open_dash,
                    open_card: &mut open_card,
                    unix_ms: 0,
                    artwork: &mut art,
                    clip: egui::Rect::EVERYTHING,
                };
                draw_overlays(root.ctx(), &set, &mut octx);
            });
            full.textures_delta.clear();
            out = Some(full);
        }
        assert_eq!(DRAWN.load(Ordering::Relaxed) - before, PASSES);
        let rect = ctx.memory(|m| m.area_rect(area_id(OverlayId(0))));
        assert!(rect.is_some());
        // P8.4.4: a label without controls never takes the pointer from a callout under it
        assert_ne!(
            ctx.layer_id_at(rect.unwrap().center()).map(|l| l.id),
            Some(area_id(OverlayId(0)))
        );
        let delay = out.unwrap().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(
            delay > std::time::Duration::from_secs(1),
            "overlays must not keep egui repainting: {delay:?}"
        );
    }

    /// A widget at a fixed anchor on a fixed floor.
    struct At(Vec3, usize);
    impl OverlayWidget for At {
        fn anchor(&self) -> Vec3 {
            self.0
        }
        fn priority(&self) -> u8 {
            1
        }
        fn importance(&self, _: &Replica) -> Importance {
            Importance::Important
        }
        fn size_hint(&self) -> egui::Vec2 {
            egui::vec2(40.0, 20.0)
        }
        fn ui(&self, _: &mut egui::Ui, _: &mut OverlayCtx<'_>) {}
        fn floor(&self) -> usize {
            self.1
        }
        fn entities(&self) -> &[EntityRef] {
            &[]
        }
    }

    #[test]
    fn hidden_marker_full_on_hover() {
        use floorlight_render::views::{HIDDEN_ALPHA, HIDDEN_SCALE};
        assert_eq!(emphasis(true, false, false), (HIDDEN_ALPHA, HIDDEN_SCALE));
        assert_eq!(emphasis(true, true, false), (1.0, 1.0), "hover");
        assert_eq!(emphasis(true, false, true), (1.0, 1.0), "selected or open");
        assert_eq!(emphasis(false, false, false), (1.0, 1.0));
    }

    /// ADR 0044: a ground-floor marker under the upper floor's slab fades in "All" and in
    /// the exploded view alike; with only the ground floor active it does not.
    #[test]
    fn exploded_uses_same_fade() {
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../app/assets/demo.house.ron"))
                .unwrap();
        // the demo has one floor since 1.1.1: an upper floor over it, as in a real house
        let mut upper = house.floors[0].clone();
        upper.id = "og".into();
        upper.elevation = house.floors[0].elevation + house.floors[0].height + 0.3;
        upper.objects.clear();
        house.floors.push(upper);
        let up = &house.floors[1];
        let p = floorlight_house::rooms::label_point(up, &up.rooms[0]).unwrap();
        let ground = house.floors[0].elevation + 1.0;
        let mut set =
            OverlaySet::with_widgets(&house, vec![Box::new(At(Vec3::new(p.x, p.y, ground), 0))]);
        let mut camera = OrbitCamera::framing(crate::app::state::house_bounds(&house).unwrap());
        camera.target = Vec3::new(p.x, p.y, ground);
        camera.pitch_deg = 80.0;
        let replica = Replica::new();
        let mut hidden = |active_floor, exploded| {
            let shown = set
                .update(
                    &camera,
                    Vec2::new(800.0, 600.0),
                    OverlayView {
                        replica: &replica,
                        density: MarkerDensity::All,
                        active_floor,
                        exploded,
                        max_dist: OVERLAY_MAX_DIST_M,
                        label_dist: 12.0,
                    },
                )
                .len();
            assert_eq!(shown, 1);
            set.is_hidden(OverlayId(0))
        };
        assert!(hidden(None, false), "all floors");
        assert!(hidden(None, true), "exploded");
        assert!(!hidden(Some(0), false), "ground floor only");
    }

    /// U38: a room tag is drawn along its back wall: the overlay set keeps the wall's
    /// screen angle (readable, within ±90°); with the walls low it stands upright in the
    /// corner (angle 0).
    #[test]
    fn wall_tag_angle_follows_the_wall() {
        let house = house();
        let f = &house.floors[0];
        let pts: Vec<glam::Vec2> = f.rooms[0]
            .boundary
            .iter()
            .map(|n| glam::Vec2::from(f.nodes[n]))
            .collect();
        let tag = room::RoomLabel {
            corners: room::RoomCorners::new(&pts, room::TAG_LIFT_M).unwrap(),
            floor: 0,
            name: "Living".into(),
        };
        let mut set = OverlaySet::with_widgets(&house, vec![Box::new(tag)]);
        let mut camera = OrbitCamera::framing(crate::app::state::house_bounds(&house).unwrap());
        camera.distance = 8.0;
        let replica = Replica::new();
        let view = OverlayView {
            replica: &replica,
            density: MarkerDensity::All,
            active_floor: None,
            exploded: false,
            max_dist: OVERLAY_MAX_DIST_M,
            label_dist: 50.0,
        };
        set.update(&camera, Vec2::new(800.0, 600.0), view);
        let a = set.angle(OverlayId(0));
        assert!(a.abs() > 0.05, "tilted along the wall: {a}");
        assert!(
            a.abs() <= std::f32::consts::FRAC_PI_2 + 1e-4,
            "readable: {a}"
        );
        set.set_walls_low(true);
        set.update(&camera, Vec2::new(800.0, 600.0), view);
        assert_eq!(set.angle(OverlayId(0)), 0.0, "upright in the corner");
    }

    #[test]
    fn density_round_trips() {
        for d in [
            MarkerDensity::None,
            MarkerDensity::Important,
            MarkerDensity::All,
        ] {
            assert_eq!(MarkerDensity::parse(d.as_str()), Some(d));
        }
        assert_eq!(MarkerDensity::parse("x"), None);
    }
}
