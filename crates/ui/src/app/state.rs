//! Platform-independent app logic: testable without winit or a GPU.

use std::collections::HashMap;

use floorlight_core::{ClientEnd, EntityKey, Replica};
use floorlight_house::{House, ObjectId, ObjectKind, PartRole};
use floorlight_protocol::{EntityRef, ServerMsg};
use floorlight_render::{BlockInstance, OrbitCamera, PickSet, SceneObjects, Tween, object_model};
use glam::{Vec2, Vec3, Vec4};

use super::redraw::{Class, Redraw, RedrawPolicy, Vis};
use crate::{DeviceKind, DeviceRegistry, Gesture};

/// What the next frame needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameNeeds {
    /// Request another frame right away (camera inertia, animations).
    pub keep_animating: bool,
    /// A door leaf or window sash moved this frame: the shadow map is stale (P5.2.2).
    pub leaves_moved: bool,
    /// A visible fan spins: draw again at the spin frame rate (30 FPS, P7.1.2).
    pub spinning: bool,
    /// Something in the 3D scene changed this frame (scene cache, P8.2.1).
    pub scene: bool,
}

/// What a gesture did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GestureOutcome {
    /// Something visible changed: draw a frame.
    pub redraw: bool,
    /// Open the detail panel of this object (long press or right click).
    pub open_panel: Option<ObjectId>,
    /// Ask the user before running this object's tap (`DeviceKind::requires_confirmation`).
    pub confirm: Option<ObjectId>,
    /// A tap or long press hit a device while controls are disabled (disconnected): show
    /// why.
    pub blocked: bool,
    /// Open the dashboard page on this server id (tap on a server object; P4.4.3 / P4.4.4).
    pub open_dashboard: Option<Box<str>>,
    /// Open the room sheet of this room (a tap on a room's floor, 1.3 room control).
    pub open_room: Option<(usize, floorlight_house::RoomId)>,
}

impl GestureOutcome {
    fn redraw(redraw: bool) -> Self {
        Self {
            redraw,
            ..Self::default()
        }
    }

    /// Combines the outcomes of several gestures handled in one batch.
    pub fn merge(&mut self, other: Self) {
        self.redraw |= other.redraw;
        self.blocked |= other.blocked;
        if other.open_panel.is_some() {
            self.open_panel = other.open_panel;
        }
        if other.confirm.is_some() {
            self.confirm = other.confirm;
        }
        if other.open_dashboard.is_some() {
            self.open_dashboard = other.open_dashboard;
        }
    }
}

pub struct AppState {
    pub replica: Replica,
    pub camera: OrbitCamera,
    pub picks: PickSet,
    /// What shows which entity, and whether it is visible (P4.1.2): only changes to
    /// visible bindings need a frame.
    pub policy: RedrawPolicy,
    /// The dashboard page was closed at the last `dashboards_shown`: the scene bits are
    /// current and need no rewrite (review I2).
    dash_closed: bool,
    /// Reused by `refresh_scene_visibility`.
    scene_vis_buf: Vec<floorlight_render::views::FloorVisual>,
    /// Every entity the 3D scene shows (objects, opening contacts) with its floor.
    scene_floors: Vec<(EntityRef, usize)>,
    /// Every entity presence shows (radar targets, occupancy) with its floor (P7.3.1).
    presence_floors: Vec<(EntityRef, usize)>,
    /// Presence is drawn this frame (not in the editor or on the dashboard page).
    presence_drawn: bool,
    /// Bound entities whose view changed since the last frame.
    dirty: Vec<EntityKey>,
    scratch: Vec<EntityKey>,
    pub registry: DeviceRegistry,
    /// Every object of the house, in `SceneObjects` order.
    bindings: Vec<ObjectBinding>,
    binding_of: HashMap<ObjectId, usize>,
    /// Door leaves and window sashes driven by contact sensors.
    leaves: Vec<LeafBinding>,
    /// Covers and fans (P7.1.1, P7.1.2).
    motions: Vec<MotionBinding>,
    /// Every pick box with its floor, to rebuild the pick set when the floor changes.
    all_picks: Vec<(ObjectId, glam::Mat4, usize)>,
    /// The floor taps reach; `None` = all floors.
    active_floor: Option<usize>,
    /// The cutaway: wall mode, walls and their animated caps.
    wall_mode: floorlight_render::views::WallMode,
    walls: Vec<floorlight_render::views::WallInfo>,
    caps: Vec<WallCap>,
    cap_targets: Vec<f32>,
    /// The cutaway's per-chain decisions (ADR 0063).
    cutaway: floorlight_render::views::Cutaway,
    /// Floor views: `(elevation, height)` and slot per floor, animations, and the last
    /// state sent for every slot.
    exploded: bool,
    floors: Vec<(f32, f32)>,
    floor_slots: Vec<u32>,
    /// Per floor index: hidden on this device (P10.6.3); empty when none is.
    hidden_floors: Vec<bool>,
    /// The roof slot of every floor and the user's roof toggle (P7.6.1).
    roof_slots: Vec<u32>,
    roofs_on: bool,
    floor_anims: Vec<FloorAnim>,
    floor_targets: Vec<floorlight_render::views::FloorVisual>,
    slot_cache: Vec<floorlight_render::slots::SlotState>,
    /// Room outlines per floor (for the double-tap focus) and the pose to return to.
    rooms: Vec<(f32, Vec<RoomOutline>)>,
    /// The room ids per floor, in the order of `rooms` (1.3 room control).
    room_ids: Vec<Vec<floorlight_house::RoomId>>,
    /// Direct manipulation (1.3): the binding a long press holds (and where), and the
    /// drag that adjusts it.
    adjust_hold: Option<(usize, Vec2)>,
    adjust: Option<crate::features::adjust::AdjustSession>,
    focus_return: Option<floorlight_render::CameraPose>,
    /// The entity list for the picker and the request it answers.
    entities: Option<(
        floorlight_protocol::ListSource,
        Vec<floorlight_protocol::EntityInfo>,
    )>,
    entity_req: u32,
    /// The hub refused the entity list (not an admin; P5.F.5).
    entities_refused: bool,
    /// The last test announcement's state (1.2.1).
    announce_test: Option<crate::panels::settings::AnnounceTest>,
    /// The last theme import's answer (P6.1.1).
    theme_imported: Option<Result<(), floorlight_protocol::Notice>>,
    /// Bundles (P6.1.2): an export to save, a preview, the last apply's notes.
    bundle_download: Option<(String, Vec<u8>)>,
    /// The house's backups (P6.1.3).
    backups: Option<Vec<floorlight_protocol::BackupEntry>>,
    /// The HA login's state (P6.2.1).
    ha_login: Option<floorlight_protocol::HaLoginState>,
    ha_login_wrong_code: bool,
    bundle_preview: Option<floorlight_protocol::BundleDiff>,
    bundle_result: Option<(bool, Vec<floorlight_protocol::Notice>)>,
    /// A refused backup restore (phase 6 review I5).
    restore_error: Option<floorlight_protocol::Notice>,
    /// A refused house switch (P7.6.3); cleared by the next hub settings.
    house_error: Option<floorlight_protocol::Notice>,
    /// The hub's paired devices and the last pairing code (admin, P3.1.2).
    devices: Option<Vec<floorlight_protocol::DeviceInfo>>,
    /// Every device with a profile (admin, `ServerMsg::Profiles`, P10.5.4).
    profiles: Option<Vec<floorlight_protocol::ProfileEntry>>,
    /// The profile of another device an admin opened (`Profile { mine: false }`).
    other_profile: Option<(
        floorlight_protocol::DeviceKey,
        floorlight_protocol::ProfileView,
    )>,
    /// What the hub asked this device to do (reload, identify), until the shell takes it.
    device_do: Option<floorlight_protocol::DeviceDoKind>,
    pair_code: Option<crate::panels::devices::ShownCode>,
    /// The hub-wide settings, once the core sent them (admin, P3.1.5).
    hub_settings: Option<floorlight_protocol::HubSettings>,
    /// The answer to the last `SetHaCredentials`, until the shell shows it.
    credentials_result: Option<(bool, Option<Box<str>>)>,
    /// The hub refused our protocol version (client role).
    protocol_error: Option<Box<str>>,
    /// Players whose sound settings were asked for on this connection (P8.G.5).
    controls_asked: Vec<floorlight_protocol::EntityRef>,
    /// Artwork answers until the shell turns them into textures (P4.2.1).
    artwork_inbox: Vec<(u64, (u16, u16), Vec<u8>)>,
    /// Camera snapshots from the core host not yet turned into textures (1.3).
    camera_inbox: Vec<CameraPicture>,
    /// Asset store answers (1.3 underlays): stored uploads and fetched images.
    asset_stored: Vec<AssetStored>,
    asset_inbox: Vec<AssetPicture>,
    /// A new sun the shell has not applied to the renderer yet (P5.2.2).
    sun_pending: bool,
    /// The theme last handed to the shell (P5.3.1).
    theme_shown: Option<floorlight_protocol::theme::ThemePalette>,
    /// This device's theme choice (themes v3): picks the palette from the hub's spec.
    theme_choice: super::theme::ThemeChoice,
    /// Entity → what shows it.
    slots_of: HashMap<EntityRef, Vec<Target>>,
    /// The instances as uploaded (emissive off), by slot.
    base: Vec<BlockInstance>,
    /// The entity behind each bound key seen so far, so a removed entity's instances can
    /// still be reset after the replica forgot its id.
    entity_of_key: HashMap<EntityKey, EntityRef>,
}

/// One object of the scene: the instance slot and role of each part, and what it shows.
#[derive(Debug)]
struct ObjectBinding {
    id: ObjectId,
    parts: Vec<(u32, PartRole)>,
    entity: Option<EntityRef>,
    /// A valid explicit device kind id from the house file.
    explicit: Option<&'static str>,
    object: ObjectKind,
    /// Dashboard server id linked to a server object (P4.4.4).
    server: Option<Box<str>>,
}

/// Which sash(es) of an opening leaf a contact sensor drives (F14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeafSash {
    /// Single-leaf openings, or a double window with one shared contact sensor.
    Both,
    /// Left sash (sash 0) of a double window with two separate contact sensors.
    Left,
    /// Right sash (sash 1) of a double window with two separate contact sensors.
    Right,
}

/// Something an entity drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Object(usize),
    Leaf(usize, LeafSash),
    Motion(usize),
}

/// How long a cover takes to follow a position change (ease-out, as doors).
pub const COVER_MS: u32 = 300;

/// The thinnest a fully open blind's slab gets (a rolled-up blind stays visible).
const COVER_MIN_SCALE: f32 = 0.03;

/// The moving parts of one object (P7.1.1, P7.1.2): cover slabs scale from their top,
/// fan blades spin around the object's +Z.
#[derive(Debug)]
struct MotionBinding {
    /// The object binding (for the device kind and the entity).
    binding: usize,
    /// Slot, object unit space → world, unit cube → object unit space, the part's top z.
    slots: Vec<(u32, glam::Mat4, glam::Mat4, f32)>,
    open: f32,
    tween: Option<Tween>,
    placed: bool,
    /// Revolutions per second; 0 = still.
    spin: f32,
    /// Radians.
    angle: f32,
    /// A new target arrived this frame: draw the models once.
    pending: bool,
}

impl MotionBinding {
    fn push_models(
        &self,
        open: f32,
        changes: &mut Vec<(u32, BlockInstance)>,
        base: &[BlockInstance],
    ) {
        let rot = glam::Mat4::from_rotation_z(self.angle);
        let k = (1.0 - open).clamp(COVER_MIN_SCALE, 1.0);
        for &(slot, pre, local, top) in &self.slots {
            let scale = glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.0, top))
                * glam::Mat4::from_scale(glam::Vec3::new(1.0, 1.0, k))
                * glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.0, -top));
            if let Some(b) = base.get(slot as usize) {
                changes.push((
                    slot,
                    BlockInstance {
                        model: (pre * rot * scale * local).to_cols_array_2d(),
                        ..*b
                    },
                ));
            }
        }
    }

    /// Heads for `open`: placed at once the first time, animated afterwards.
    fn set_open(&mut self, open: f32, now_ms: u64) -> bool {
        if !self.placed {
            self.placed = true;
            self.open = open;
            return true;
        }
        match &mut self.tween {
            Some(t) if t.to != open => t.retarget(open, now_ms),
            Some(_) => {}
            None if self.open != open => {
                self.tween = Some(Tween::new(self.open, open, now_ms, COVER_MS));
            }
            None => return false,
        }
        true
    }
}

/// A room's outline and its x/y bounds (min, max).
/// A camera snapshot as it arrived: (camera, size, RGB8, Unix ms of the picture).
/// An asset store answer to an upload (1.3): (request, stored id and size, or why not).
pub type AssetStored = (
    u32,
    Result<(Box<str>, (u32, u32)), floorlight_protocol::Notice>,
);
/// A stored image from the asset store (1.3): (id, size, grey pixels).
pub type AssetPicture = (Box<str>, (u32, u32), Vec<u8>);
pub type CameraPicture = (EntityRef, (u16, u16), Vec<u8>, u64);

type RoomOutline = (Vec<Vec2>, Vec2, Vec2);

/// One floor's animated look.
#[derive(Clone, Copy, Debug)]
struct FloorAnim {
    placed: bool,
    target: floorlight_render::views::FloorVisual,
    dim: Option<Tween>,
    offset: Option<Tween>,
    /// The drawn values while no tween runs.
    dim_now: f32,
    offset_now: f32,
}

impl FloorAnim {
    fn value(t: Option<Tween>, now: f32, now_ms: u64) -> f32 {
        t.map_or(now, |t| t.value(now_ms))
    }
}

/// One wall's cutaway cap: the drawn value, its target and a running tween.
#[derive(Clone, Copy, Debug)]
struct WallCap {
    placed: bool,
    target: f32,
    tween: Option<Tween>,
}

/// How long a door or window takes to swing (ease-out).
pub const SWING_MS: u32 = 300;

/// An animated opening leaf (up to two independent sashes for a double window, F14).
#[derive(Debug)]
struct LeafBinding {
    pivot: floorlight_house::OpeningPivot,
    /// Each slot with its sash (0 = left/only, 1 = right, 2 = fixed mullion) and part.
    slots: Vec<(u32, u8, glam::Mat4)>,
    /// The drawn open fraction per movable sash while no tween runs.
    open: [f32; 2],
    tween: [Option<Tween>; 2],
    /// Each sash has been placed once; until then a state is applied without animation.
    placed: [bool; 2],
    /// Pending immediate model push (initial placement), flushed once per frame so two
    /// contacts arriving in the same snapshot never emit duplicate slot entries.
    dirty: bool,
}

impl LeafBinding {
    fn push_models(
        &self,
        open: [f32; 2],
        base: &[BlockInstance],
        changes: &mut Vec<(u32, BlockInstance)>,
    ) {
        // at most three sashes (left, right, fixed mullion): their models once each, zero alloc
        let models: [glam::Mat4; 3] = [
            floorlight_house::sash_model(&self.pivot, open[0], 0),
            floorlight_house::sash_model(&self.pivot, open[1], 1),
            floorlight_house::sash_model(&self.pivot, 0.0, 2),
        ];
        for &(slot, sash, part) in &self.slots {
            let m = models[usize::from(sash).min(2)];
            if let Some(b) = base.get(slot as usize) {
                changes.push((
                    slot,
                    BlockInstance {
                        model: (m * part).to_cols_array_2d(),
                        ..*b
                    },
                ));
            }
        }
    }

    /// Heads the selected sash(es) for `target`: placed at once the first time, animated afterwards.
    fn set_target(&mut self, which: LeafSash, target: f32, now_ms: u64) {
        let range = match which {
            LeafSash::Both => 0..2,
            LeafSash::Left => 0..1,
            LeafSash::Right => 1..2,
        };
        for i in range {
            if !self.placed[i] {
                self.placed[i] = true;
                self.open[i] = target;
                self.dirty = true;
                continue;
            }
            match &mut self.tween[i] {
                Some(t) if t.to != target => t.retarget(target, now_ms),
                Some(_) => {}
                None if self.open[i] != target => {
                    self.tween[i] = Some(Tween::new(self.open[i], target, now_ms, SWING_MS));
                }
                None => {}
            }
        }
    }
}

impl ObjectBinding {
    /// The parts a visual applies to: the emitters, or every part if there are none.
    fn lit_parts(&self) -> impl Iterator<Item = u32> + '_ {
        let has_emitter = self.parts.iter().any(|(_, r)| *r == PartRole::Emitter);
        self.parts
            .iter()
            .filter(move |(_, r)| !has_emitter || *r == PartRole::Emitter)
            .map(|(slot, _)| *slot)
    }
}

impl AppState {
    pub fn new(camera: OrbitCamera) -> Self {
        Self {
            replica: Replica::new(),
            camera,
            picks: PickSet::new(),
            policy: RedrawPolicy::new(),
            dash_closed: true, // the app starts on the scene page
            scene_vis_buf: Vec::new(),
            artwork_inbox: Vec::new(),
            camera_inbox: Vec::new(),
            asset_stored: Vec::new(),
            asset_inbox: Vec::new(),
            sun_pending: false,
            theme_shown: None,
            theme_choice: super::theme::ThemeChoice::default(),
            scene_floors: Vec::new(),
            presence_floors: Vec::new(),
            presence_drawn: true,
            dirty: Vec::new(),
            scratch: Vec::new(),
            registry: DeviceRegistry::builtin(),
            bindings: Vec::new(),
            binding_of: HashMap::new(),
            leaves: Vec::new(),
            motions: Vec::new(),
            all_picks: Vec::new(),
            active_floor: None,
            wall_mode: floorlight_render::views::WallMode::Auto,
            walls: Vec::new(),
            caps: Vec::new(),
            cap_targets: Vec::new(),
            cutaway: Default::default(),
            exploded: false,
            floors: Vec::new(),
            floor_slots: Vec::new(),
            hidden_floors: Vec::new(),
            roof_slots: Vec::new(),
            roofs_on: true,
            floor_anims: Vec::new(),
            floor_targets: Vec::new(),
            slot_cache: Vec::new(),
            rooms: Vec::new(),
            room_ids: Vec::new(),
            adjust_hold: None,
            adjust: None,
            focus_return: None,
            entities: None,
            entity_req: 0,
            entities_refused: false,
            announce_test: None,
            theme_imported: None,
            bundle_download: None,
            backups: None,
            ha_login: None,
            ha_login_wrong_code: false,
            bundle_preview: None,
            bundle_result: None,
            restore_error: None,
            house_error: None,
            devices: None,
            profiles: None,
            other_profile: None,
            device_do: None,
            pair_code: None,
            hub_settings: None,
            credentials_result: None,
            protocol_error: None,
            controls_asked: Vec::new(),
            slots_of: HashMap::new(),
            base: Vec::new(),
            entity_of_key: HashMap::new(),
        }
    }

    /// Takes the uploaded instances (slot = index, as `Renderer::set_house` assigns them),
    /// builds the pick set (one entry per part) and binds every object's entity.
    /// How many object instances the scene draws (tests, P10.6.3).
    pub fn instance_count(&self) -> usize {
        self.base.len()
    }

    pub fn set_scene(&mut self, house: &floorlight_house::House, scene: &SceneObjects) {
        self.base.clone_from(&scene.instances);
        self.bindings.clear();
        self.binding_of.clear();
        self.leaves.clear();
        self.motions.clear();
        self.slots_of.clear();
        let object_of: HashMap<&ObjectId, &floorlight_house::Object> = house
            .floors
            .iter()
            .flat_map(|f| f.objects.iter())
            .map(|o| (&o.id, o))
            .collect();
        for (id, parts) in &scene.objects {
            let Some(o) = object_of.get(id) else {
                continue;
            };
            let entity = o.entity.as_ref().map(floorlight_house::Entity::to_ref);
            let explicit = o.device.as_deref().and_then(|d| {
                let kind = self.registry.by_id(d).map(DeviceKind::id);
                if kind.is_none() {
                    tracing::warn!(object = %id, device = d, "unknown device kind, resolving by entity");
                }
                kind
            });
            let index = self.bindings.len();
            if let Some(e) = &entity {
                self.slots_of
                    .entry(e.clone())
                    .or_default()
                    .push(Target::Object(index));
            }
            self.binding_of.insert(id.clone(), index);
            self.bindings.push(ObjectBinding {
                id: id.clone(),
                parts: parts.clone(),
                entity,
                explicit,
                object: o.kind.clone(),
                server: o.server.clone(),
            });
        }
        for m in &scene.movers {
            let Some(&bi) = self.binding_of.get(&m.object) else {
                continue;
            };
            let top = m.local.transform_point3(glam::Vec3::new(0.0, 0.0, 0.5)).z;
            let part = (m.slot, m.pre, m.local, top);
            if let Some(mb) = self.motions.iter_mut().find(|mb| mb.binding == bi) {
                mb.slots.push(part);
                continue;
            }
            if let Some(e) = &self.bindings[bi].entity {
                self.slots_of
                    .entry(e.clone())
                    .or_default()
                    .push(Target::Motion(self.motions.len()));
            }
            self.motions.push(MotionBinding {
                binding: bi,
                slots: vec![part],
                open: 0.0,
                tween: None,
                placed: false,
                spin: 0.0,
                angle: 0.0,
                pending: false,
            });
        }
        for leaf in &scene.leaves {
            let idx = self.leaves.len();
            match (&leaf.contact, &leaf.contact_right) {
                (Some(left), Some(right)) if left != right => {
                    self.slots_of
                        .entry(left.to_ref())
                        .or_default()
                        .push(Target::Leaf(idx, LeafSash::Left));
                    self.slots_of
                        .entry(right.to_ref())
                        .or_default()
                        .push(Target::Leaf(idx, LeafSash::Right));
                }
                (Some(shared), _) => {
                    self.slots_of
                        .entry(shared.to_ref())
                        .or_default()
                        .push(Target::Leaf(idx, LeafSash::Both));
                }
                (None, Some(right)) => {
                    self.slots_of
                        .entry(right.to_ref())
                        .or_default()
                        .push(Target::Leaf(idx, LeafSash::Right));
                }
                (None, None) => continue,
            }
            self.leaves.push(LeafBinding {
                pivot: leaf.pivot.clone(),
                slots: leaf.slots.clone(),
                open: [0.0; 2],
                tween: [None; 2],
                placed: [false; 2],
                dirty: false,
            });
        }
        self.all_picks = scene
            .picks
            .iter()
            .zip(&scene.pick_floors)
            .map(|((id, m), f)| (id.clone(), *m, *f))
            .collect();
        self.refresh_picks();
        self.scene_floors.clear();
        for (fi, f) in house.floors.iter().enumerate() {
            let objects = f.objects.iter().filter_map(|o| o.entity.as_ref());
            let contacts = f
                .walls
                .iter()
                .flat_map(|w| &w.openings)
                .flat_map(floorlight_house::Opening::contacts);
            for e in objects.chain(contacts) {
                self.scene_floors.push((e.to_ref(), fi));
            }
        }
        self.policy.clear_bound(Vis::SCENE);
        for (e, _) in &self.scene_floors {
            self.policy.bind(e, Vis::SCENE, Class::Discrete);
        }
        self.refresh_scene_visibility();
        // anything already known must show up in the first frame
        for e in self.slots_of.keys() {
            if let Some(k) = self.replica.key_of(e)
                && !self.dirty.contains(&k)
            {
                self.dirty.push(k);
            }
        }
    }

    /// Asks the core for every entity (for the editor's picker).
    /// Asks the hub once per connection for a media player's sound settings (P8.G.5).
    pub fn ask_device_controls(&mut self, id: &floorlight_protocol::EntityRef, end: &ClientEnd) {
        if !self.controls_enabled() {
            self.controls_asked.clear();
            return;
        }
        if self.controls_asked.contains(id) || self.replica.device_controls(id).is_some() {
            return;
        }
        self.controls_asked.push(id.clone());
        if let Err(e) =
            end.send(floorlight_protocol::ClientMsg::GetDeviceControls { of: id.clone() })
        {
            tracing::warn!(error = %e, "device controls request could not be queued");
        }
    }

    pub fn request_entities(&mut self, end: &ClientEnd) {
        self.entity_req = self.entity_req.wrapping_add(1);
        self.entities_refused = false;
        if let Err(e) = end.send(floorlight_protocol::ClientMsg::ListEntities {
            req: self.entity_req,
        }) {
            tracing::warn!(error = %e, "entity list request could not be queued");
        }
    }

    /// The paired devices, once the hub sent them.
    pub fn devices(&self) -> Option<&[floorlight_protocol::DeviceInfo]> {
        self.devices.as_deref()
    }

    /// Every device with a profile, once the hub sent them (admin, P10.5.4).
    pub fn profiles(&self) -> Option<&[floorlight_protocol::ProfileEntry]> {
        self.profiles.as_deref()
    }

    /// The last profile of another device an admin asked for (P10.5.4).
    pub fn other_profile(
        &self,
    ) -> Option<(
        floorlight_protocol::DeviceKey,
        &floorlight_protocol::ProfileView,
    )> {
        self.other_profile.as_ref().map(|(k, v)| (*k, v))
    }

    /// What the hub asked this device to do, once (P10.5.4).
    pub fn take_device_do(&mut self) -> Option<floorlight_protocol::DeviceDoKind> {
        self.device_do.take()
    }

    /// The hub-wide settings, once the core sent them.
    pub fn hub_settings(&self) -> Option<&floorlight_protocol::HubSettings> {
        self.hub_settings.as_ref()
    }

    /// The hub's version error, once.
    pub fn take_protocol_error(&mut self) -> Option<Box<str>> {
        self.protocol_error.take()
    }

    /// The answer to the last `SetHaCredentials`, once.
    pub fn take_credentials_result(&mut self) -> Option<(bool, Option<Box<str>>)> {
        self.credentials_result.take()
    }

    /// The last pairing code the hub issued for this session.
    pub fn pair_code(&self) -> Option<&crate::panels::devices::ShownCode> {
        self.pair_code.as_ref()
    }

    /// The last entity list and where it came from.
    pub fn entities(
        &self,
    ) -> Option<(
        floorlight_protocol::ListSource,
        &[floorlight_protocol::EntityInfo],
    )> {
        self.entities.as_ref().map(|(s, l)| (*s, l.as_slice()))
    }

    /// The HA login's last state (P6.2.1).
    pub fn ha_login(&self) -> Option<&floorlight_protocol::HaLoginState> {
        self.ha_login.as_ref()
    }

    /// HA refused the last MFA code and asks again (review I2).
    pub fn ha_login_wrong_code(&self) -> bool {
        self.ha_login_wrong_code
    }

    /// A new login starts: forget the old answer.
    pub fn clear_ha_login(&mut self) {
        self.ha_login = None;
        self.ha_login_wrong_code = false;
    }

    /// The last refused house switch.
    pub fn house_error(&self) -> Option<&floorlight_protocol::Notice> {
        self.house_error.as_ref()
    }

    /// The last refused backup restore.
    pub fn restore_error(&self) -> Option<&floorlight_protocol::Notice> {
        self.restore_error.as_ref()
    }

    /// A theme file the client refused before sending it.
    pub fn theme_refused(&mut self, n: floorlight_protocol::Notice) {
        self.theme_imported = Some(Err(n));
    }

    /// A bundle the client refused before sending it (phase 6 review I1).
    pub fn bundle_refused(&mut self, n: floorlight_protocol::Notice) {
        self.bundle_preview = None;
        self.bundle_result = Some((false, vec![n]));
    }

    /// The house's backups, once the core host listed them (P6.1.3).
    pub fn backups(&self) -> Option<&[floorlight_protocol::BackupEntry]> {
        self.backups.as_deref()
    }

    /// An exported bundle to hand to the host once (P6.1.2).
    pub fn take_bundle_download(&mut self) -> Option<(String, Vec<u8>)> {
        self.bundle_download.take()
    }

    /// What the sent bundle would change.
    pub fn bundle_preview(&self) -> Option<&floorlight_protocol::BundleDiff> {
        self.bundle_preview.as_ref()
    }

    /// The last bundle apply: ok and its notes.
    pub fn bundle_result(&self) -> Option<&(bool, Vec<floorlight_protocol::Notice>)> {
        self.bundle_result.as_ref()
    }

    /// Forgets the preview (cancel).
    pub fn clear_bundle(&mut self) {
        self.bundle_preview = None;
        self.bundle_result = None;
    }

    /// The last theme import's answer (P6.1.1).
    pub fn theme_imported(&self) -> Option<&Result<(), floorlight_protocol::Notice>> {
        self.theme_imported.as_ref()
    }

    /// The hub refused the last entity list request: this device is not an admin.
    pub fn entities_refused(&self) -> bool {
        self.entities_refused
    }

    /// The last test announcement's state (1.2.1).
    pub fn announce_test(&self) -> Option<&crate::panels::settings::AnnounceTest> {
        self.announce_test.as_ref()
    }

    /// Sends a test announcement and waits for the hub's answer.
    pub fn send_announce_test(&mut self, end: &ClientEnd) {
        use crate::panels::settings::AnnounceTest;
        self.announce_test = Some(
            match end.send(floorlight_protocol::ClientMsg::TestAnnounce) {
                Ok(()) => AnnounceTest::Pending,
                Err(e) => AnnounceTest::Failed(e.to_string().into()),
            },
        );
    }

    /// Flies to the object `id` (the object list, P5.F.5): its room framed around it, the
    /// object in the middle (preview 3). `false` when the object is unknown.
    pub fn focus_object(
        &mut self,
        house: &floorlight_house::House,
        id: &floorlight_house::ObjectId,
    ) -> bool {
        let Some((f, o)) = house
            .floors
            .iter()
            .find_map(|f| f.objects.iter().find(|o| &o.id == id).map(|o| (f, o)))
        else {
            return false;
        };
        let centre = glam::Vec3::new(o.pos.0, o.pos.1, f.elevation + o.pos.2 + o.size.2 * 0.5);
        let size = o.size.0.max(o.size.1).max(o.size.2).max(1.0);
        // the object's room around it, as a double tap frames a room (preview 3); without
        // a room, a view of a few metres around the object
        let room_size =
            floorlight_house::rooms::room_at(f, Vec2::new(o.pos.0, o.pos.1)).and_then(|r| {
                let pts: Vec<Vec2> = r
                    .boundary
                    .iter()
                    .filter_map(|n| f.nodes.get(n))
                    .map(|p| Vec2::new(p.0, p.1))
                    .collect();
                let lo = pts.iter().copied().reduce(Vec2::min)?;
                let hi = pts.iter().copied().reduce(Vec2::max)?;
                Some((hi - lo).max_element())
            });
        let distance = match room_size {
            Some(s) => (s.max(size) * 1.6).max(6.0),
            None => (size * 4.0).max(8.0),
        };
        if self.focus_return.is_none() {
            self.focus_return = Some(self.camera.pose());
        }
        self.camera.animate_to(floorlight_render::CameraPose {
            target: centre,
            yaw_deg: self.camera.yaw_deg,
            pitch_deg: 58.0,
            distance,
        });
        true
    }

    /// Flies to room `room` of floor `floor` (the command palette, P8.5.3), framed like a
    /// double tap on it. `false` when it does not exist.
    pub fn focus_room(
        &mut self,
        house: &floorlight_house::House,
        floor: usize,
        room: usize,
    ) -> bool {
        let Some(f) = house.floors.get(floor) else {
            return false;
        };
        let Some(pose) = f
            .rooms
            .get(room)
            .and_then(|r| room_frame(f, r, self.camera.yaw_deg))
        else {
            return false;
        };
        if self.focus_return.is_none() {
            self.focus_return = Some(self.camera.pose());
        }
        self.camera.animate_to(pose);
        true
    }

    /// Flies to the door or window opening `id` (an alert, P8.5.2) and returns its
    /// contact entity; `None` when no opening with a contact has that id.
    pub fn focus_opening(
        &mut self,
        house: &floorlight_house::House,
        id: &str,
    ) -> Option<floorlight_protocol::EntityRef> {
        let (f, w, o) = house.floors.iter().find_map(|f| {
            f.walls.iter().find_map(|w| {
                w.openings
                    .iter()
                    .find(|o| o.id.as_str() == id)
                    .map(|o| (f, w, o))
            })
        })?;
        let contact = o.contacts().next()?.to_ref();
        let (a, b) = (f.nodes.get(&w.from)?, f.nodes.get(&w.to)?);
        let (a, b) = (glam::Vec2::new(a.0, a.1), glam::Vec2::new(b.0, b.1));
        let p = a + (b - a).normalize_or_zero() * (o.offset + o.width * 0.5);
        if self.focus_return.is_none() {
            self.focus_return = Some(self.camera.pose());
        }
        self.camera.animate_to(floorlight_render::CameraPose {
            target: glam::Vec3::new(p.x, p.y, f.elevation + o.sill + o.height * 0.5),
            yaw_deg: self.camera.yaw_deg,
            pitch_deg: 50.0,
            distance: 6.0,
        });
        Some(contact)
    }

    /// The room under `px`: (floor index, room index, the floor's drawn height). The
    /// active floor, or every shown floor in the exploded view: the nearest hit wins.
    pub fn room_at_px(&self, px: Vec2, viewport: Vec2) -> Option<(usize, usize, f32)> {
        let offsets = floorlight_render::views::floor_states(&self.floors, self.floor_view());
        let ray = self.camera.ray(px, viewport);
        let floors: Vec<usize> = match (self.exploded, self.active_floor) {
            (false, Some(a)) => vec![a],
            _ => (0..self.rooms.len()).collect(),
        };
        let mut best: Option<(f32, usize, usize, f32)> = None;
        for fi in floors {
            let Some((elevation, rooms)) = self.rooms.get(fi) else {
                continue;
            };
            if offsets.get(fi).is_some_and(|v| !v.visible) || ray.dir.z.abs() < 1e-6 {
                continue;
            }
            let z = elevation + offsets.get(fi).map_or(0.0, |v| v.z_offset);
            let t = (z - ray.origin.z) / ray.dir.z;
            if t <= 0.0 || best.is_some_and(|(bt, ..)| bt <= t) {
                continue;
            }
            let p = (ray.origin + ray.dir * t).truncate();
            let area = |r: &RoomOutline| (r.2 - r.1).x * (r.2 - r.1).y;
            if let Some((ri, _)) = rooms
                .iter()
                .enumerate()
                .filter(|(_, (pts, ..))| floorlight_house::rooms::contains(pts, p))
                .min_by(|a, b| area(a.1).total_cmp(&area(b.1)))
            {
                best = Some((t, fi, ri, z));
            }
        }
        best.map(|(_, fi, ri, z)| (fi, ri, z))
    }

    /// A double tap: flies to the room under `px`, or back to where it came from when the
    /// tap is outside every room. Returns `true` if the camera moves.
    fn focus(&mut self, px: Vec2, viewport: Vec2) -> bool {
        let room = self
            .room_at_px(px, viewport)
            .map(|(fi, ri, z)| (self.rooms[fi].1[ri].clone(), z));
        match room {
            Some(((_, lo, hi), z)) => {
                let size = (hi - lo).max_element().max(1.0);
                let centre = (lo + hi) / 2.0;
                if self.focus_return.is_none() {
                    self.focus_return = Some(self.camera.pose());
                }
                self.camera.animate_to(floorlight_render::CameraPose {
                    target: centre.extend(z),
                    yaw_deg: self.camera.yaw_deg,
                    pitch_deg: 60.0,
                    distance: size * 1.6,
                });
                true
            }
            None => match self.focus_return.take() {
                Some(back) => {
                    self.camera.animate_to(back);
                    true
                }
                None => false,
            },
        }
    }

    /// The walls the cutaway animates (after every scene upload).
    pub fn set_walls(&mut self, walls: Vec<floorlight_render::views::WallInfo>) {
        self.caps = vec![
            WallCap {
                placed: false,
                target: 0.0,
                tween: None,
            };
            walls.len()
        ];
        self.walls = walls;
        self.cutaway.reset();
    }

    pub fn wall_mode(&self) -> floorlight_render::views::WallMode {
        self.wall_mode
    }

    pub fn set_wall_mode(&mut self, mode: floorlight_render::views::WallMode) {
        self.wall_mode = mode;
    }

    /// The user's roof toggle (P7.6.1); roofs still show only with every wall high.
    pub fn set_roofs(&mut self, on: bool) {
        self.roofs_on = on;
    }

    /// The floors the views animate (after every scene upload).
    /// Hides floors on this device (P10.6.3): their meshes, walls and presence are not
    /// drawn. `mask` is per floor index; empty hides none.
    pub fn set_hidden_floors(&mut self, mask: &[bool]) {
        if self.hidden_floors != mask {
            self.hidden_floors = mask.to_vec();
            self.refresh_scene_visibility();
        }
    }

    /// Floor `i` is hidden on this device.
    pub fn floor_hidden(&self, i: usize) -> bool {
        self.hidden_floors.get(i).copied().unwrap_or(false)
    }

    pub fn set_floors(&mut self, house: &floorlight_house::House) {
        let layout = floorlight_render::slots::SlotLayout::of_house(house);
        self.floors = house
            .floors
            .iter()
            .map(|f| (f.elevation, f.height))
            .collect();
        self.floor_slots = (0..house.floors.len())
            .map(|i| layout.floor_slot(i))
            .collect();
        self.roof_slots = (0..house.floors.len())
            .map(|i| layout.roof_slot(i))
            .collect();
        self.floor_anims = vec![
            FloorAnim {
                placed: false,
                target: floorlight_render::views::FloorVisual::NORMAL,
                dim: None,
                offset: None,
                dim_now: 1.0,
                offset_now: 0.0,
            };
            house.floors.len()
        ];
        self.slot_cache = vec![floorlight_render::slots::SlotState::NORMAL; layout.len()];
        (self.rooms, self.room_ids) = house
            .floors
            .iter()
            .map(|f| {
                let (rooms, ids): (Vec<RoomOutline>, Vec<floorlight_house::RoomId>) = f
                    .rooms
                    .iter()
                    .filter_map(|r| {
                        let pts: Vec<Vec2> = r
                            .boundary
                            .iter()
                            .filter_map(|n| f.nodes.get(n).map(|&q| Vec2::from(q)))
                            .collect();
                        let (lo, hi) = floorlight_house::rooms::room_bounds(f, r)?;
                        Some(((pts, lo, hi), r.id.clone()))
                    })
                    .unzip();
                ((f.elevation, rooms), ids)
            })
            .unzip();
        // the first `views` call sends everything
        for s in &mut self.slot_cache {
            s.visible = -1.0;
        }
        self.refresh_picks();
        self.refresh_scene_visibility();
    }

    /// Stacks all floors (or not).
    pub fn set_exploded(&mut self, exploded: bool) {
        self.exploded = exploded;
        self.refresh_picks();
        self.refresh_scene_visibility();
    }

    pub fn exploded(&self) -> bool {
        self.exploded
    }

    /// The current floor view.
    pub fn floor_view(&self) -> floorlight_render::views::FloorView {
        use floorlight_render::views::FloorView;
        if self.exploded {
            FloorView::Exploded
        } else {
            FloorView::Normal {
                active: self.active_floor,
            }
        }
    }

    /// Advances the cutaway and the floor views and appends the slot states that changed.
    /// Returns `true` while an animation runs. Allocation-free in steady state.
    pub fn views(
        &mut self,
        now_ms: u64,
        out: &mut Vec<(u32, floorlight_render::slots::SlotState)>,
    ) -> bool {
        use floorlight_render::slots::SlotState;
        use floorlight_render::views::{CUTAWAY_MS, FLOOR_SWITCH_MS, floor_states_into};
        let view = self.floor_view();
        let mut animating = false;
        // floors
        floor_states_into(&self.floors, view, &mut self.floor_targets);
        mask_hidden(&self.hidden_floors, &mut self.floor_targets);
        for (anim, &target) in self.floor_anims.iter_mut().zip(&self.floor_targets) {
            let dim_target = if target.visible { target.dim } else { 0.0 };
            if !anim.placed {
                anim.placed = true;
                anim.target = target;
                anim.dim_now = dim_target;
                anim.offset_now = target.z_offset;
                continue;
            }
            if anim.target != target {
                let dim_from = FloorAnim::value(anim.dim, anim.dim_now, now_ms);
                let off_from = FloorAnim::value(anim.offset, anim.offset_now, now_ms);
                anim.dim = Some(Tween::new(dim_from, dim_target, now_ms, FLOOR_SWITCH_MS));
                anim.offset = Some(Tween::new(
                    off_from,
                    target.z_offset,
                    now_ms,
                    FLOOR_SWITCH_MS,
                ));
                anim.target = target;
            }
            for (t, now) in [
                (&mut anim.dim, &mut anim.dim_now),
                (&mut anim.offset, &mut anim.offset_now),
            ] {
                if let Some(tw) = *t {
                    if tw.done(now_ms) {
                        *now = tw.to;
                        *t = None;
                    } else {
                        animating = true;
                    }
                }
            }
        }
        let floor_state = |anims: &[FloorAnim], i: usize, cap_z: f32| {
            let Some(a) = anims.get(i) else {
                return SlotState {
                    cap_z,
                    ..SlotState::NORMAL
                };
            };
            let dim = FloorAnim::value(a.dim, a.dim_now, now_ms);
            SlotState {
                cap_z,
                z_offset: FloorAnim::value(a.offset, a.offset_now, now_ms),
                dim: dim.max(0.0),
                // a floor fading out stays visible until its dim reaches 0
                visible: if a.target.visible || dim > 1e-3 {
                    1.0
                } else {
                    0.0
                },
            }
        };
        // walls: cutaway caps on top of their floor's look
        let mode = view.wall_mode(self.wall_mode);
        let (eye, focus) = (self.camera.eye(), self.camera.pose().target);
        self.cutaway
            .targets(&self.walls, eye, focus, mode, &mut self.cap_targets);
        for ((w, cap), &target) in self.walls.iter().zip(&mut self.caps).zip(&self.cap_targets) {
            if !cap.placed {
                *cap = WallCap {
                    placed: true,
                    target,
                    tween: None,
                };
            } else if cap.target != target {
                let from = cap.tween.map_or(cap.target, |t| t.value(now_ms));
                cap.tween = Some(Tween::new(from, target, now_ms, CUTAWAY_MS));
                cap.target = target;
            }
            let cap_z = match cap.tween {
                Some(t) if t.done(now_ms) => {
                    cap.tween = None;
                    cap.target
                }
                Some(t) => {
                    animating = true;
                    t.value(now_ms)
                }
                None => cap.target,
            };
            let st = floor_state(&self.floor_anims, w.floor, cap_z);
            push_changed(&mut self.slot_cache, out, w.slot, st);
        }
        for (i, &slot) in self.floor_slots.iter().enumerate() {
            let st = floor_state(&self.floor_anims, i, SlotState::NORMAL.cap_z);
            push_changed(&mut self.slot_cache, out, slot, st);
        }
        // roofs follow their floor's look, but only show with every wall high (P7.6.1)
        let roofs = floorlight_render::views::roofs_shown(view, self.wall_mode, self.roofs_on);
        for (i, &slot) in self.roof_slots.iter().enumerate() {
            let mut st = floor_state(&self.floor_anims, i, SlotState::NORMAL.cap_z);
            if !roofs {
                st.visible = 0.0;
            }
            push_changed(&mut self.slot_cache, out, slot, st);
        }
        animating
    }

    /// The floor taps reach (`None` = all floors); later the floor view (P2.3.2).
    pub fn active_floor(&self) -> Option<usize> {
        self.active_floor
    }

    pub fn set_active_floor(&mut self, floor: Option<usize>) {
        self.active_floor = floor;
        self.refresh_picks();
        self.refresh_scene_visibility();
    }

    /// The scene's visibility bits follow the floor view: hidden floors are not visible,
    /// the exploded view shows every floor.
    fn refresh_scene_visibility(&mut self) {
        self.policy.clear_visible(Vis::SCENE);
        self.policy.clear_visible(Vis::PRESENCE);
        if !self.dash_closed {
            // the dashboard page covers the scene; closing it refreshes the bits
            return;
        }
        let mut states = std::mem::take(&mut self.scene_vis_buf);
        floorlight_render::views::floor_states_into(&self.floors, self.floor_view(), &mut states);
        mask_hidden(&self.hidden_floors, &mut states);
        for (e, f) in &self.scene_floors {
            // floors not known yet (no `set_floors`): visible
            let on = states.get(*f).is_none_or(|v| v.visible);
            self.policy.set_visible(e, Vis::SCENE, on);
        }
        // presence is drawn on shown floors only, never in the exploded view
        for (e, f) in &self.presence_floors {
            let on =
                self.presence_drawn && !self.exploded && states.get(*f).is_none_or(|v| v.visible);
            self.policy.set_visible(e, Vis::PRESENCE, on);
        }
        self.scene_vis_buf = states;
    }

    /// Binds the entities presence shows (P7.3.1, P7.3.2); call when it is rebuilt.
    pub fn bind_presence(&mut self, presence: &crate::presence::Presence) {
        self.policy.clear_bound(Vis::PRESENCE);
        self.presence_floors.clear();
        for (e, floor, fast) in presence.entities() {
            let class = if fast { Class::Fast } else { Class::Discrete };
            self.policy.bind(e, Vis::PRESENCE, class);
            self.presence_floors.push((e.clone(), floor));
        }
        self.refresh_scene_visibility();
    }

    /// Binds the entities of the 1.3 feature layer next to presence (call right after
    /// [`AppState::bind_presence`], which clears them): drawn with presence, on shown
    /// floors only.
    pub fn bind_feature_layer(&mut self, entities: &[(EntityRef, usize, Class)]) {
        for (e, floor, class) in entities {
            self.policy.bind(e, Vis::PRESENCE, *class);
            self.presence_floors.push((e.clone(), *floor));
        }
        self.refresh_scene_visibility();
    }

    /// Whether presence is drawn (review M2): while it is not, its entities ask for no
    /// frames. Cheap when unchanged (called every frame).
    pub fn set_presence_drawn(&mut self, drawn: bool) {
        if drawn != self.presence_drawn {
            self.presence_drawn = drawn;
            self.refresh_scene_visibility();
        }
    }

    /// Whether floor `i` is drawn at its own height now (shown, not exploded): presence
    /// draws only there.
    pub fn floor_shown(&self, i: usize) -> bool {
        !self.exploded && self.scene_vis_buf.get(i).is_none_or(|v| v.visible)
    }

    /// Floor `i`'s view lift ("All" lifts the upper floors, ADR 0044), or `None` when
    /// [`AppState::floor_shown`] is false.
    pub fn floor_lift(&self, i: usize) -> Option<f32> {
        self.floor_shown(i)
            .then(|| self.scene_vis_buf.get(i).map_or(0.0, |v| v.z_offset))
    }

    /// Binds the entities of every overlay (P4.1.2); call when the set is rebuilt.
    pub fn bind_overlays(&mut self, set: &crate::overlay::OverlaySet) {
        self.policy.clear_bound(Vis::OVERLAY);
        for (_, w) in set.iter() {
            for e in w.entities() {
                self.policy.bind(e, Vis::OVERLAY, w.class());
            }
        }
    }

    /// The overlays drawn this frame are visible, and so is every "when active" overlay:
    /// its device becoming active must bring it up at once. Allocation-free.
    pub fn overlays_shown(&mut self, set: &crate::overlay::OverlaySet) {
        self.policy.clear_visible(Vis::OVERLAY);
        for p in set.shown() {
            for e in set.widget(p.id).entities() {
                self.policy.set_visible(e, Vis::OVERLAY, true);
            }
        }
        for (_, w) in set.iter() {
            if w.visibility() == floorlight_house::OverlayVisibility::WhenActive {
                for e in w.entities() {
                    self.policy.set_visible(e, Vis::OVERLAY, true);
                }
            }
        }
    }

    /// The open detail panel's object, if any: its entity is visible.
    pub fn panel_shown(&mut self, object: Option<&ObjectId>) {
        self.policy.clear_visible(Vis::PANEL);
        let entity = object
            .and_then(|o| self.binding_of.get(o))
            .and_then(|&b| self.bindings[b].entity.as_ref());
        if let Some(e) = entity {
            self.policy.bind(e, Vis::PANEL, Class::Discrete);
            self.policy.set_visible(e, Vis::PANEL, true);
        }
    }

    /// Re-binds all dashboard tile entities in the redraw policy (`Vis::DASHBOARD`,
    /// `Class::Numeric` so live values refresh every 5 s; P4.4.3).
    pub fn bind_dashboards(&mut self) {
        self.policy.clear_bound(Vis::DASHBOARD);
        if let Some(d) = self.replica.dashboards() {
            for e in d.entities() {
                self.policy.bind(&e, Vis::DASHBOARD, Class::Numeric);
            }
        }
    }

    /// Updates `Vis::DASHBOARD` visibility for the dashboard page (P4.4.3).
    ///
    /// The shell calls this on every frame and every wake. With the page closed only the
    /// open → closed transition does work, so the steady path is allocation-free and
    /// leaves the scene bits alone (review I2).
    pub fn dashboards_shown(&mut self, open: bool, selected: usize) {
        if !open {
            if !self.dash_closed {
                self.dash_closed = true;
                self.policy.clear_visible(Vis::DASHBOARD);
                self.refresh_scene_visibility();
            }
            return;
        }
        self.dash_closed = false;
        self.policy.clear_visible(Vis::DASHBOARD);
        self.policy.clear_visible(Vis::SCENE);
        self.policy.clear_visible(Vis::OVERLAY);
        self.policy.clear_visible(Vis::HEAT);
        self.policy.clear_visible(Vis::HEAT_SOURCE);
        if let Some(d) = self.replica.dashboards()
            && !d.servers.is_empty()
        {
            let srv = &d.servers[selected.min(d.servers.len() - 1)];
            for e in srv.tiles.iter().flat_map(|t| &t.entities) {
                self.policy.set_visible(e, Vis::DASHBOARD, true);
            }
        }
    }

    /// Artwork answers received since the last call: (key, size, RGBA8).
    pub fn take_artwork(&mut self) -> Vec<(u64, (u16, u16), Vec<u8>)> {
        std::mem::take(&mut self.artwork_inbox)
    }

    /// Uploads the hub stored (or refused) since the last call: (request, result).
    pub fn take_asset_stored(&mut self) -> Vec<AssetStored> {
        std::mem::take(&mut self.asset_stored)
    }

    /// Stored images received since the last call: (id, size, grey pixels).
    pub fn take_assets(&mut self) -> Vec<AssetPicture> {
        std::mem::take(&mut self.asset_inbox)
    }

    /// Camera snapshots received since the last call: (camera, size, RGB8, Unix ms).
    pub fn take_camera(&mut self) -> Vec<CameraPicture> {
        std::mem::take(&mut self.camera_inbox)
    }

    /// When a throttled numeric change is due (the shell's timer draws it then).
    pub fn next_wake_ms(&self) -> Option<u64> {
        let adjust = self.adjust.as_ref().and_then(|s| s.next_due_ms());
        match (self.policy.next_due_ms(), adjust) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn refresh_picks(&mut self) {
        let view = self.floor_view();
        let targets = floorlight_render::views::floor_states(&self.floors, view);
        let items: Vec<(ObjectId, glam::Mat4)> = self
            .all_picks
            .iter()
            .filter_map(|(id, m, f)| {
                let shown = match view {
                    floorlight_render::views::FloorView::Normal { active } => {
                        active.is_none_or(|a| a == *f)
                    }
                    floorlight_render::views::FloorView::Exploded => true,
                };
                let offset = targets.get(*f).map_or(0.0, |v| v.z_offset);
                shown.then(|| {
                    (
                        id.clone(),
                        glam::Mat4::from_translation(glam::Vec3::Z * offset) * *m,
                    )
                })
            })
            .collect();
        self.picks.set(&items);
    }

    /// The entity bound to the object under `px`, if any.
    pub fn entity_at(&self, px: Vec2, viewport: Vec2) -> Option<&EntityRef> {
        let b = self.binding_at(px, viewport)?;
        self.bindings[b].entity.as_ref()
    }

    fn binding_at(&self, px: Vec2, viewport: Vec2) -> Option<usize> {
        let ray = self.camera.ray(px, viewport);
        let (id, _) = self.picks.pick_near(
            &ray,
            self.camera.rad_per_px(viewport),
            crate::editor::PICK_PX,
        )?;
        self.binding_of.get(id).copied()
    }

    /// The device kind that currently applies to a binding, if its entity has a view.
    fn kind_of(&self, b: &ObjectBinding) -> Option<&dyn DeviceKind> {
        let id = b.entity.as_ref()?;
        let view = self.replica.view(id)?;
        Some(
            self.registry
                .resolve(b.explicit, id.domain(), view, &b.object),
        )
    }

    /// Applies every queued server message. Returns `true` when something visible changed
    /// (a bound entity's view or the connection state), so a redraw is needed.
    pub fn on_server_msgs(&mut self, end: &ClientEnd, now_ms: u64) -> bool {
        let mut changed = false;
        while let Some(msg) = end.try_recv() {
            if let ServerMsg::ConnectionState(s) = &msg {
                changed |= *s != self.replica.connection();
            }
            let msg = match msg {
                ServerMsg::Devices(list) => {
                    self.devices = Some(list);
                    changed = true;
                    continue;
                }
                ServerMsg::HubSettings(s) => {
                    self.hub_settings = Some(s);
                    self.house_error = None;
                    changed = true;
                    continue;
                }
                ServerMsg::HaLoginState(st) => {
                    use floorlight_protocol::HaLoginState as L;
                    // a wrong MFA code keeps the code form; HA asks again (review I2)
                    let wrong_code = matches!(&st, L::Failed { code } if &**code == "invalid-code")
                        && matches!(self.ha_login, Some(L::NeedMfa { .. }));
                    if wrong_code {
                        self.ha_login_wrong_code = true;
                    } else {
                        // HA asking again keeps the "wrong code" line
                        if !matches!(st, L::NeedMfa { .. }) {
                            self.ha_login_wrong_code = false;
                        }
                        self.ha_login = Some(st);
                    }
                    changed = true;
                    continue;
                }
                ServerMsg::Backups(list) => {
                    self.backups = Some(list);
                    self.restore_error = None;
                    changed = true;
                    continue;
                }
                ServerMsg::Bundle { name, bytes } => {
                    self.bundle_download = Some((name.into(), bytes));
                    changed = true;
                    continue;
                }
                ServerMsg::BundlePreview(d) => {
                    self.bundle_preview = Some(d);
                    self.bundle_result = None;
                    changed = true;
                    continue;
                }
                ServerMsg::BundleApplied { ok, notes } => {
                    self.bundle_preview = None;
                    self.bundle_result = Some((ok, notes));
                    changed = true;
                    continue;
                }
                ServerMsg::RestoreFailed(n) => {
                    self.restore_error = Some(n);
                    changed = true;
                    continue;
                }
                ServerMsg::HouseRefused(n) => {
                    self.house_error = Some(n);
                    changed = true;
                    continue;
                }
                ServerMsg::Profiles(list) => {
                    self.profiles = Some(list);
                    changed = true;
                    continue;
                }
                ServerMsg::Profile {
                    key: Some(key),
                    mine: false,
                    view,
                } => {
                    self.other_profile = Some((key, view));
                    changed = true;
                    continue;
                }
                ServerMsg::DeviceDo(kind) => {
                    self.device_do = Some(kind);
                    changed = true;
                    continue;
                }
                ServerMsg::ThemeImported { ok, error } => {
                    self.theme_imported = Some(if ok {
                        Ok(())
                    } else {
                        Err(error
                            .unwrap_or_else(|| floorlight_protocol::Notice::new("error-unknown")))
                    });
                    changed = true;
                    continue;
                }
                ServerMsg::Artwork {
                    key, size, rgba, ..
                } => {
                    self.artwork_inbox.push((key, size, rgba));
                    changed = true;
                    continue;
                }
                ServerMsg::CameraSnapshot {
                    entity,
                    size,
                    rgb,
                    taken_ms,
                } => {
                    self.camera_inbox.push((entity, size, rgb, taken_ms));
                    changed = true;
                    continue;
                }
                ServerMsg::AssetStored { req, result } => {
                    self.asset_stored.push((req, result));
                    changed = true;
                    continue;
                }
                ServerMsg::Asset { id, px, luma } => {
                    self.asset_inbox.push((id, px, luma));
                    changed = true;
                    continue;
                }
                ServerMsg::Hello { error: Some(e), .. } => {
                    self.protocol_error = Some(e);
                    changed = true;
                    continue;
                }
                ServerMsg::TestAnnounceResult { error } => {
                    use crate::panels::settings::AnnounceTest;
                    self.announce_test =
                        Some(error.map_or(AnnounceTest::Played, AnnounceTest::Failed));
                    changed = true;
                    continue;
                }
                ServerMsg::CredentialsResult { ok, error } => {
                    self.credentials_result = Some((ok, error));
                    changed = true;
                    continue;
                }
                ServerMsg::Refused { what } => {
                    if &*what == "list-entities" {
                        self.entities_refused = true;
                    }
                    if &*what == "test-announce" {
                        self.announce_test = Some(crate::panels::settings::AnnounceTest::Refused);
                    }
                    if &*what == "test-announce-no-speaker" {
                        self.announce_test = Some(crate::panels::settings::AnnounceTest::NoSpeaker);
                    }
                    changed = true;
                    continue;
                }
                ServerMsg::PairCode {
                    code,
                    role,
                    expires_ms,
                    fingerprint,
                } => {
                    self.pair_code = Some(crate::panels::devices::ShownCode {
                        code,
                        role,
                        expires_ms,
                        fingerprint,
                    });
                    changed = true;
                    continue;
                }
                other => other,
            };
            if let ServerMsg::EntityList {
                req,
                source,
                entities,
            } = msg
            {
                if req == self.entity_req {
                    self.entities = Some((source, entities));
                    changed = true;
                }
                continue;
            }
            // a new sun changes the shading and the shadows (P5.2.2)
            if let ServerMsg::Sun(sun) = &msg
                && *sun != self.replica.sun()
            {
                self.sun_pending = true;
                changed = true;
            }
            // forwarded HA events, history and dashboard updates ask for a frame at once
            let is_dash = matches!(msg, ServerMsg::Dashboards(_));
            changed |= matches!(
                msg,
                ServerMsg::HaEvent(_)
                    | ServerMsg::History(_)
                    | ServerMsg::Dashboards(_)
                    | ServerMsg::Theme(_)
            );
            self.replica.apply(&msg, now_ms);
            if is_dash {
                self.bind_dashboards();
            }
        }
        changed | self.collect_dirty(now_ms)
    }

    /// This device's theme choice (its profile, themes v3); the next
    /// [`AppState::take_theme`] follows it.
    pub fn set_theme_choice(&mut self, choice: super::theme::ThemeChoice) {
        self.theme_choice = choice;
    }

    /// `p` is on screen already (a pick applied at once): the next
    /// [`AppState::take_theme`] does not hand it out again.
    pub fn mark_theme_shown(&mut self, p: &floorlight_protocol::theme::ThemePalette) {
        self.theme_shown = Some(p.clone());
    }

    /// The palette to switch to, once per change (P5.3.1): new themes, a new mode or
    /// theme choice, or a day/night flip under Auto. Cheap to call every frame.
    pub fn take_theme(&mut self) -> Option<floorlight_protocol::theme::ThemePalette> {
        let spec = self.replica.theme()?;
        let active = super::theme::active_palette(spec, &self.theme_choice, self.replica.sun())?;
        if self.theme_shown.as_ref() == Some(active) {
            return None;
        }
        self.theme_shown = Some(active.clone());
        self.theme_shown.clone()
    }

    /// The sun to hand the renderer, once per change (P5.2.2).
    pub fn take_sun(&mut self) -> Option<Option<floorlight_protocol::SunState>> {
        std::mem::take(&mut self.sun_pending).then(|| self.replica.sun())
    }

    /// Moves the replica's dirty keys that are bound (or no longer resolvable, i.e.
    /// removed) into `self.dirty`, so the next frame applies them whether or not they are
    /// visible. Returns `true` if one of them needs a frame now ([`Redraw::Now`]); a
    /// throttled one is kept as the policy's due time.
    fn collect_dirty(&mut self, now_ms: u64) -> bool {
        self.scratch.clear();
        self.replica.drain_dirty(&mut self.scratch);
        let mut now = false;
        for &key in &self.scratch {
            let redraw = match self.replica.id_of(key) {
                Some(id) if self.policy.is_bound(id) => {
                    // clones only the first time a key is seen
                    self.entity_of_key.entry(key).or_insert_with(|| id.clone());
                    Some(
                        self.policy
                            .on_change(id, self.replica.view_by_key(key), now_ms),
                    )
                }
                Some(_) => None,
                // removed: shown again in its uploaded look if it was bound
                None => self
                    .entity_of_key
                    .get(&key)
                    .map(|id| self.policy.on_change(id, None, now_ms)),
            };
            let Some(redraw) = redraw else {
                continue;
            };
            now |= redraw == Redraw::Now;
            if !self.dirty.contains(&key) {
                self.dirty.push(key);
            }
        }
        now
    }

    /// Reverts timed-out commands and collects what became visible, without drawing.
    /// The shell calls it when a deadline is due, so an overdue deadline never lingers
    /// (and never spins the event loop) while no frame can be drawn. Returns `true` if a
    /// frame is needed.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        self.replica.tick(now_ms);
        self.collect_dirty(now_ms)
    }

    /// Bound entities whose view changed since the last frame.
    pub fn dirty_bound(&self) -> &[EntityKey] {
        &self.dirty
    }

    /// Applies a gesture: camera moves, taps, and requests to open a panel.
    pub fn on_gesture(
        &mut self,
        g: Gesture,
        viewport: Vec2,
        end: &ClientEnd,
        now_ms: u64,
    ) -> GestureOutcome {
        // a held device only lives from its long press to the drag or release that
        // follows; any other gesture forgets it (phase 12 review I1)
        if !matches!(
            g,
            Gesture::LongPress(_)
                | Gesture::AdjustStart(_)
                | Gesture::Adjust { .. }
                | Gesture::AdjustEnd
                | Gesture::HoldEnd(_)
        ) {
            self.adjust_hold = None;
            self.adjust = None;
        }
        match g {
            Gesture::Orbit(d) => self.camera.orbit(d.x, d.y),
            Gesture::Pan(d) => self.camera.pan(d.x, d.y, viewport),
            Gesture::Zoom { factor, center } => self.camera.zoom(factor, center, viewport),
            Gesture::Swipe(_) => return GestureOutcome::default(),
            Gesture::Release => self.camera.release(),
            Gesture::Tap(px) | Gesture::LongPress(px) if !self.controls_enabled() => {
                if let Gesture::Tap(p) = g
                    && let Some(b) = self.binding_at(p, viewport)
                    && let Some(srv) = self.bindings[b].server.clone()
                {
                    return GestureOutcome {
                        redraw: true,
                        open_dashboard: Some(srv),
                        ..GestureOutcome::default()
                    };
                }
                return GestureOutcome {
                    blocked: self
                        .binding_at(px, viewport)
                        .is_some_and(|b| self.bindings[b].entity.is_some()),
                    ..GestureOutcome::default()
                };
            }
            Gesture::AdjustStart(_)
            | Gesture::Adjust { .. }
            | Gesture::AdjustEnd
            | Gesture::HoldEnd(_)
                if !self.controls_enabled() =>
            {
                self.adjust_hold = None;
                self.adjust = None;
                return GestureOutcome::default();
            }
            Gesture::Tap(px) => return self.tap(px, viewport, end, now_ms),
            Gesture::LongPress(px) if self.adjustable_at(px, viewport).is_some() => {
                // a lamp or blind: hold to drag its value, release without a drag for the
                // panel (1.3 direct manipulation)
                self.adjust_hold = self.adjustable_at(px, viewport).map(|b| (b, px));
                return GestureOutcome::redraw(true);
            }
            Gesture::AdjustStart(_) => {
                let session = self.adjust_hold.and_then(|(b, _)| {
                    let id = self.bindings[b].entity.as_ref()?;
                    let view = self.replica.view(id)?;
                    let kind = crate::features::adjust::adjust_kind(id, view)?;
                    let start = crate::features::adjust::current_value(kind, view);
                    Some(crate::features::adjust::AdjustSession::new(
                        id.clone(),
                        kind,
                        start,
                    ))
                });
                let started = session.is_some();
                self.adjust = session;
                return GestureOutcome::redraw(started);
            }
            Gesture::Adjust { dy } => {
                let cmd = self.adjust.as_mut().and_then(|s| s.drag(dy, now_ms));
                if let Some(cmd) = cmd {
                    self.send_command(cmd, end, now_ms);
                }
                return GestureOutcome::redraw(self.adjust.is_some());
            }
            Gesture::AdjustEnd => {
                let cmd = self.adjust.take().and_then(|mut s| s.finish());
                self.adjust_hold = None;
                if let Some(cmd) = cmd {
                    self.send_command(cmd, end, now_ms);
                }
                return GestureOutcome::redraw(true);
            }
            Gesture::HoldEnd(_) => {
                // held without a drag: the detail panel, as a long press always opened it
                let open_panel = self
                    .adjust_hold
                    .take()
                    .filter(|_| self.adjust.is_none())
                    .map(|(b, _)| self.bindings[b].id.clone());
                return GestureOutcome {
                    redraw: open_panel.is_some(),
                    open_panel,
                    ..GestureOutcome::default()
                };
            }
            Gesture::LongPress(px) => {
                self.adjust_hold = None;
                return GestureOutcome {
                    open_panel: self
                        .binding_at(px, viewport)
                        .filter(|&b| self.bindings[b].entity.is_some())
                        .map(|b| self.bindings[b].id.clone()),
                    ..GestureOutcome::default()
                };
            }
            Gesture::DoubleTap(px) => return GestureOutcome::redraw(self.focus(px, viewport)),
        }
        GestureOutcome::redraw(true)
    }

    /// Whether a long press holds an adjustable device (the gesture recognizer then turns
    /// a drag into an adjustment, phase 12 review I2).
    pub fn holds_adjustable(&self) -> bool {
        self.adjust_hold.is_some()
    }

    /// The binding under `px` whose value a drag can change (a dimmable light, a blind
    /// with a position), while commands may go out.
    fn adjustable_at(&self, px: Vec2, viewport: Vec2) -> Option<usize> {
        if !self.can_command() {
            return None;
        }
        let b = self.binding_at(px, viewport)?;
        let id = self.bindings[b].entity.as_ref()?;
        let view = self.replica.view(id)?;
        crate::features::adjust::adjust_kind(id, view).map(|_| b)
    }

    /// The value bubble of a running drag: where the press was, the value (0–100) and
    /// what it changes.
    pub fn adjust_bubble(&self) -> Option<(Vec2, f32, crate::features::adjust::AdjustKind)> {
        let (_, at) = self.adjust_hold?;
        let s = self.adjust.as_ref()?;
        Some((at, s.value(), s.kind()))
    }

    /// Sends a drag value held back by the throttle once its time has come (the finger
    /// rests). Returns `true` if a command went out.
    pub fn adjust_poll(&mut self, end: &ClientEnd, now_ms: u64) -> bool {
        match self.adjust.as_mut().and_then(|s| s.poll(now_ms)) {
            Some(cmd) => self.send_command(cmd, end, now_ms),
            None => false,
        }
    }

    /// A tap runs the device kind's tap command under it: the optimistic state is in the
    /// replica at once (so the next frame shows it), the command goes to the core. A kind
    /// that requires confirmation gets a `confirm` request instead.
    fn tap(&mut self, px: Vec2, viewport: Vec2, end: &ClientEnd, now_ms: u64) -> GestureOutcome {
        let Some(b) = self.binding_at(px, viewport) else {
            // no device: a room's floor opens its room sheet (1.3 room control)
            let open_room = self.room_at_px(px, viewport).and_then(|(fi, ri, _)| {
                let id = self.room_ids.get(fi)?.get(ri)?.clone();
                Some((fi, id))
            });
            return GestureOutcome {
                redraw: open_room.is_some(),
                open_room,
                ..GestureOutcome::default()
            };
        };
        let binding = &self.bindings[b];
        // ADR 0012 / P4.4.4: a tap on a server object opens its dashboard page (no toggle).
        if let Some(server) = binding.server.clone() {
            return GestureOutcome {
                redraw: true,
                open_dashboard: Some(server),
                ..GestureOutcome::default()
            };
        }
        let (Some(kind), Some(entity)) = (self.kind_of(binding), binding.entity.as_ref()) else {
            return GestureOutcome::default();
        };
        // a thermostat has no single action: a tap shows its controls (P7.1.2)
        if kind.tap_opens_panel() {
            return GestureOutcome {
                redraw: true,
                open_panel: Some(binding.id.clone()),
                ..GestureOutcome::default()
            };
        }
        if self
            .replica
            .view(entity)
            .is_some_and(|v| kind.requires_confirmation(v))
        {
            return GestureOutcome {
                confirm: Some(binding.id.clone()),
                ..GestureOutcome::default()
            };
        }
        GestureOutcome::redraw(self.run_tap(b, end, now_ms))
    }

    /// Runs an object's tap after the user confirmed it. Returns `true` if a command went
    /// out (and a frame is needed).
    pub fn confirm_tap(&mut self, object: &ObjectId, end: &ClientEnd, now_ms: u64) -> bool {
        match self.binding_of.get(object) {
            Some(&b) => self.run_tap(b, end, now_ms),
            None => false,
        }
    }

    fn run_tap(&mut self, b: usize, end: &ClientEnd, now_ms: u64) -> bool {
        let binding = &self.bindings[b];
        let (Some(kind), Some(entity)) = (self.kind_of(binding), binding.entity.as_ref()) else {
            return false;
        };
        let Some(cmd) = kind.on_tap(&self.replica, entity) else {
            return false;
        };
        self.send_command(cmd, end, now_ms)
    }

    /// What an object's detail panel shows: its entity, the current view and the kind
    /// that applies. `None` for objects without an entity or with an unknown entity.
    pub fn panel_target(
        &self,
        object: &ObjectId,
    ) -> Option<(
        &EntityRef,
        &floorlight_protocol::EntityState,
        &dyn DeviceKind,
    )> {
        let b = &self.bindings[*self.binding_of.get(object)?];
        let id = b.entity.as_ref()?;
        let view = self.replica.view(id)?;
        Some((
            id,
            view,
            self.registry
                .resolve(b.explicit, id.domain(), view, &b.object),
        ))
    }

    /// The objects with a panel of `current`'s device kind on the visible floors, in
    /// reading order: floor, then room name, then display name (P8.4.1).
    pub fn kind_list(&self, house: &floorlight_house::House, current: &ObjectId) -> Vec<ObjectId> {
        let Some((_, _, kind)) = self.panel_target(current) else {
            return Vec::new();
        };
        let want = kind.id();
        let mut list: Vec<(usize, String, String, ObjectId)> = Vec::new();
        for (fi, f) in house.floors.iter().enumerate() {
            if self.active_floor.is_some_and(|a| a != fi) {
                continue;
            }
            for o in &f.objects {
                let Some((id, st, k)) = self.panel_target(&o.id) else {
                    continue;
                };
                if k.id() != want {
                    continue;
                }
                let room = floorlight_house::rooms::room_at(f, glam::Vec2::new(o.pos.0, o.pos.1))
                    .map(|r| r.name.to_lowercase())
                    .unwrap_or_default();
                let name = crate::panel::display_name(id, st).to_lowercase();
                list.push((fi, room, name, o.id.clone()));
            }
        }
        list.sort();
        list.into_iter().map(|(_, _, _, id)| id).collect()
    }

    /// The next (`dir` > 0) or previous object of `current`'s kind, wrapping around.
    pub fn kind_cycle(
        &self,
        house: &floorlight_house::House,
        current: &ObjectId,
        dir: i8,
    ) -> Option<ObjectId> {
        let list = self.kind_list(house, current);
        let i = list.iter().position(|o| o == current)?;
        let n = list.len();
        let j = if dir >= 0 {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        (j != i).then(|| list[j].clone())
    }

    /// `current`'s 1-based position among its kind and the count ("Lamp 1 of 9").
    pub fn kind_position(
        &self,
        house: &floorlight_house::House,
        current: &ObjectId,
    ) -> Option<(usize, usize)> {
        let list = self.kind_list(house, current);
        let i = list.iter().position(|o| o == current)?;
        Some((i + 1, list.len()))
    }

    /// Taps, panels and commands work only while connected (SPEC §9: no command queue).
    pub fn controls_enabled(&self) -> bool {
        self.replica.connection() == floorlight_protocol::ConnectionState::Connected
    }

    /// Commands may go out: connected, and the role is not `viewer` (review M6). Unlike
    /// [`AppState::controls_enabled`] this does not grey the scene or close panels; a
    /// viewer sees the command surfaces disabled.
    pub fn can_command(&self) -> bool {
        self.controls_enabled() && self.replica.role() != Some(floorlight_protocol::Role::Viewer)
    }

    /// Sends a command: the optimistic state is in the replica at once (so the next frame
    /// shows it), the command goes to the core. Returns `true` (a frame is needed); `false`
    /// and nothing is sent (no optimistic flip) while disconnected or for a viewer.
    pub fn send_command(
        &mut self,
        cmd: floorlight_protocol::Command,
        end: &ClientEnd,
        now_ms: u64,
    ) -> bool {
        if !self.can_command() {
            return false;
        }
        let msg = self.replica.command(cmd, now_ms);
        if let Err(e) = end.send(msg) {
            // the optimistic state reverts on the timeout
            tracing::warn!(error = %e, "command could not be queued");
        }
        // the optimistic patch changed the view, whether or not the key was dirty already
        self.collect_dirty(now_ms);
        true
    }

    /// Advances time (command timeouts, camera inertia) and appends the instance updates
    /// for every bound entity whose view changed. Reuses `changes`; does not allocate in
    /// steady state.
    pub fn frame(
        &mut self,
        now_ms: u64,
        dt_ms: f32,
        changes: &mut Vec<(u32, BlockInstance)>,
    ) -> FrameNeeds {
        let changes_before = changes.len();
        self.replica.tick(now_ms);
        self.collect_dirty(now_ms);
        self.policy.frame_drawn(now_ms);
        let mut leaves_moved = false;
        for &key in &self.dirty {
            let Some(id) = self.replica.id_of(key).or(self.entity_of_key.get(&key)) else {
                continue;
            };
            let Some(bindings) = self.slots_of.get(id) else {
                continue;
            };
            let view = self.replica.view_by_key(key);
            for &target in bindings {
                let bi = match target {
                    Target::Object(bi) => bi,
                    Target::Motion(mi) => {
                        let b = &self.bindings[self.motions[mi].binding];
                        let visual = view
                            .map(|v| {
                                self.registry
                                    .resolve(b.explicit, id.domain(), v, &b.object)
                                    .visual(v)
                            })
                            .unwrap_or_default();
                        let m = &mut self.motions[mi];
                        m.spin = visual.spin;
                        // drawn once below, after the tween and spin advanced
                        m.pending |= m.set_open(visual.open, now_ms);
                        continue;
                    }
                    Target::Leaf(li, which) => {
                        // an opening contact is a contact whatever its device class
                        let open = match (view, self.registry.by_id("contact")) {
                            (Some(v), Some(k)) => k.visual(v).open,
                            _ => 0.0,
                        };
                        self.leaves[li].set_target(which, open, now_ms);
                        leaves_moved = true;
                        continue;
                    }
                };
                let b = &self.bindings[bi];
                // removed: back to the uploaded look; a lamp on a switch lights (ADR 0052)
                let visual = view
                    .map(|v| {
                        self.registry
                            .resolve(b.explicit, id.domain(), v, &b.object)
                            .visual_on(v, &b.object)
                    })
                    .unwrap_or_default();
                for slot in b.lit_parts() {
                    let Some(base) = self.base.get(slot as usize) else {
                        continue;
                    };
                    let color = if visual.color[3] > 0.0 {
                        visual.color
                    } else {
                        base.color
                    };
                    changes.push((
                        slot,
                        BlockInstance {
                            color,
                            emissive: visual.emissive,
                            ..*base
                        },
                    ));
                }
            }
        }
        let mut animating = false;
        for leaf in &mut self.leaves {
            if !leaf.dirty && leaf.tween[0].is_none() && leaf.tween[1].is_none() {
                continue;
            }
            leaf.dirty = false;
            leaves_moved = true;
            let mut open = leaf.open;
            for (i, slot) in leaf.tween.iter_mut().enumerate() {
                if let Some(t) = *slot {
                    open[i] = t.value(now_ms);
                    if t.done(now_ms) {
                        leaf.open[i] = t.to;
                        *slot = None;
                    } else {
                        animating = true;
                    }
                }
            }
            leaf.push_models(open, &self.base, changes);
        }
        let mut spinning = false;
        for m in &mut self.motions {
            let entity = self.bindings[m.binding].entity.as_ref();
            let spins =
                m.spin > 0.0 && entity.is_some_and(|e| self.policy.is_visible_in(e, Vis::SCENE));
            if m.tween.is_none() && !spins && !m.pending {
                continue;
            }
            m.pending = false;
            if spins {
                spinning = true;
                // dt is capped, so a long pause does not jump the blades
                let dt = dt_ms.clamp(0.0, 100.0) / 1000.0;
                m.angle = (m.angle + m.spin * std::f32::consts::TAU * dt) % std::f32::consts::TAU;
            }
            let open = match m.tween {
                Some(t) if t.done(now_ms) => {
                    m.open = t.to;
                    m.tween = None;
                    m.open
                }
                Some(t) => {
                    animating = true;
                    t.value(now_ms)
                }
                None => m.open,
            };
            // a cover's slab casts a visible shadow; fan blades do not at this scale, and a
            // shadow re-render in every spin frame costs ~6 ms on the ZimaBoard (review I3)
            if m.spin == 0.0 || m.tween.is_some() {
                leaves_moved = true;
            }
            m.push_models(open, changes, &self.base);
        }
        self.dirty.clear();
        changes.sort_unstable_by_key(|(slot, _)| *slot);
        let cam_moved = self.camera.update(dt_ms);
        let scene = cam_moved || animating || leaves_moved || changes.len() > changes_before;
        FrameNeeds {
            keep_animating: cam_moved | animating,
            leaves_moved,
            spinning,
            scene,
        }
    }
}

/// Hides the floors `mask` marks (P10.6.3); allocation-free.
fn mask_hidden(mask: &[bool], visuals: &mut [floorlight_render::views::FloorVisual]) {
    for (v, &hidden) in visuals.iter_mut().zip(mask) {
        if hidden {
            v.visible = false;
        }
    }
}

/// The camera pose of a floor's home view, if it has one.
pub fn home_pose(
    house: &floorlight_house::House,
    floor: usize,
) -> Option<floorlight_render::CameraPose> {
    let f = house.floors.get(floor)?;
    let v = house.views.iter().find(|v| v.home && v.floor == f.id)?;
    Some(view_pose(v))
}

/// The pose that frames `room` of floor `f` from `yaw_deg` (a double tap on it, the
/// palette, the location room); `None` for a room without corners.
pub fn room_frame(
    f: &floorlight_house::Floor,
    room: &floorlight_house::Room,
    yaw_deg: f32,
) -> Option<floorlight_render::CameraPose> {
    let mut pts = room
        .boundary
        .iter()
        .filter_map(|n| f.nodes.get(n))
        .map(|p| Vec2::new(p.0, p.1))
        .peekable();
    pts.peek()?;
    let (lo, hi) = pts.fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    );
    let size = (hi - lo).max_element().max(1.0);
    Some(floorlight_render::CameraPose {
        target: ((lo + hi) / 2.0).extend(f.elevation),
        yaw_deg,
        pitch_deg: 60.0,
        distance: size * 1.6,
    })
}

/// How much farther the location room's home view stands than a double tap on the room.
pub const HOME_ROOM_WIDEN: f32 = 1.4;

/// Where this device's camera goes at start and when the kiosk returns home (P10.6.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HomeTarget {
    /// The device's location room, on its floor.
    Room {
        floor: usize,
        pose: floorlight_render::CameraPose,
    },
    /// The device's default view or the floor's home view (widened for the window).
    View(floorlight_render::CameraPose),
}

/// This device's home: its location room, else its default view, else the home view of
/// `floor`. A room or view the house no longer has is skipped (review focus 4).
pub fn home_target(
    house: &floorlight_house::House,
    location_room: Option<&str>,
    default_view: Option<&str>,
    floor: usize,
    yaw_deg: f32,
) -> Option<HomeTarget> {
    let room = location_room.and_then(|id| {
        house.floors.iter().enumerate().find_map(|(fi, f)| {
            let r = f.rooms.iter().find(|r| r.id.as_str() == id)?;
            room_frame(f, r, yaw_deg).map(|pose| HomeTarget::Room {
                floor: fi,
                // a home view: the room with some of its surroundings, wider than a
                // double tap (the chrome covers the edges)
                pose: floorlight_render::CameraPose {
                    distance: pose.distance * HOME_ROOM_WIDEN,
                    ..pose
                },
            })
        })
    });
    room.or_else(|| {
        default_view
            .and_then(|n| house.views.iter().find(|v| v.name == n))
            .map(|v| HomeTarget::View(view_pose(v)))
    })
    .or_else(|| home_pose(house, floor).map(HomeTarget::View))
}

/// The camera pose of a saved view.
pub fn view_pose(v: &floorlight_house::View) -> floorlight_render::CameraPose {
    floorlight_render::CameraPose {
        target: glam::Vec3::new(v.target.0, v.target.1, v.target.2),
        yaw_deg: v.yaw,
        pitch_deg: v.pitch,
        distance: v.dist,
    }
}

/// Appends a slot state if it differs from the one sent last.
fn push_changed(
    cache: &mut [floorlight_render::slots::SlotState],
    out: &mut Vec<(u32, floorlight_render::slots::SlotState)>,
    slot: u32,
    st: floorlight_render::slots::SlotState,
) {
    match cache.get_mut(slot as usize) {
        Some(c) if *c == st => {}
        Some(c) => {
            *c = st;
            out.push((slot, st));
        }
        // no cache (no `set_floors` yet): always send
        None => out.push((slot, st)),
    }
}

/// What to do with the surface after a resize or a surface error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceAction {
    /// Minimised (0 × 0): leave the surface alone and do not draw until restored.
    Suspend,
    /// Same size: nothing to do.
    Keep,
    /// Reconfigure to the new size and draw once.
    Reconfigure((u32, u32)),
}

/// Review focus 5: a 0 × 0 size never touches the surface and never busy-loops.
pub fn surface_action(size: (u32, u32), last: (u32, u32)) -> SurfaceAction {
    if size.0 == 0 || size.1 == 0 {
        SurfaceAction::Suspend
    } else if size == last {
        SurfaceAction::Keep
    } else {
        SurfaceAction::Reconfigure(size)
    }
}

/// The result of acquiring the next surface texture, without the texture itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquireStatus {
    Success,
    Suboptimal,
    Timeout,
    Occluded,
    Outdated,
    Lost,
    Validation,
}

/// What the shell does after acquiring a surface texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquireAction {
    /// Draw and present.
    Draw,
    /// Draw and present, then reconfigure for the next frame.
    DrawThenReconfigure,
    /// Reconfigure the surface and request one more redraw.
    Reconfigure,
    /// Recreate the surface from the window, configure it and request one more redraw.
    Recreate,
    /// Skip this frame; a later event (resize, un-occlude, input) brings the next one.
    Skip,
}

/// At most this many redraws in a row are requested to recover the surface; then the
/// shell waits for the next event instead of busy-looping (review focus 5).
pub const MAX_SURFACE_RETRIES: u32 = 3;

/// Maps an acquire result to an action. `retries` counts recovery redraws in a row.
pub fn acquire_action(status: AcquireStatus, retries: u32) -> AcquireAction {
    let recover = |a| {
        if retries >= MAX_SURFACE_RETRIES {
            AcquireAction::Skip
        } else {
            a
        }
    };
    match status {
        AcquireStatus::Success => AcquireAction::Draw,
        AcquireStatus::Suboptimal => AcquireAction::DrawThenReconfigure,
        AcquireStatus::Outdated => recover(AcquireAction::Reconfigure),
        AcquireStatus::Lost => recover(AcquireAction::Recreate),
        AcquireStatus::Timeout | AcquireStatus::Occluded | AcquireStatus::Validation => {
            AcquireAction::Skip
        }
    }
}

/// The earliest of the optional deadlines (gesture long-press poll, command timeout):
/// the time the event loop must wake up without any input. `None` = sleep until an event.
pub fn next_wake_ms(deadlines: &[Option<u64>]) -> Option<u64> {
    deadlines.iter().flatten().copied().min()
}

/// [`house_bounds`], or a 10 × 10 m box when the house has no wall nodes yet (an empty
/// import), so the camera always has something to frame.
pub fn bounds_or_default(house: &floorlight_house::House) -> floorlight_render::Aabb {
    house_bounds(house).unwrap_or(floorlight_render::Aabb {
        min: glam::Vec3::new(-5.0, -5.0, 0.0),
        max: glam::Vec3::new(5.0, 5.0, 2.6),
    })
}

/// The bounding box of all floors: every wall node from floor elevation to ceiling.
pub fn house_bounds(house: &floorlight_house::House) -> Option<floorlight_render::Aabb> {
    floorlight_render::Aabb::of_points(house.floors.iter().flat_map(|f| {
        f.nodes.values().flat_map(move |&(x, y)| {
            [
                glam::Vec3::new(x, y, f.elevation),
                glam::Vec3::new(x, y, f.elevation + f.height),
            ]
        })
    }))
}

/// Where a tap must land to hit `target` (world space): its projection in logical px.
pub fn project(view_proj: glam::Mat4, target: Vec3, viewport: Vec2) -> Option<Vec2> {
    let clip = view_proj * Vec4::new(target.x, target.y, target.z, 1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some(Vec2::new(
        (ndc.x + 1.0) * 0.5 * viewport.x,
        (1.0 - ndc.y) * 0.5 * viewport.y,
    ))
}

/// The centre of the first lamp's light-emitting part (its head), if the house has a lamp.
pub fn first_lamp_centre(house: &House) -> Option<Vec3> {
    house.floors.iter().find_map(|f| {
        let o = f
            .objects
            .iter()
            .find(|o| matches!(o.kind, ObjectKind::Lamp(_)))?;
        let mut parts = Vec::new();
        floorlight_house::object_parts(o, &mut parts);
        let head = parts
            .iter()
            .find(|p| p.role == floorlight_house::PartRole::Emitter)
            .or(parts.first())?;
        let local = head.local.transform_point3(Vec3::ZERO);
        Some(match head.space {
            floorlight_house::PartSpace::Unit => object_model(o.pos, o.yaw, o.size, f.elevation)
                .transform_point3(local - Vec3::new(0.0, 0.0, 0.5)),
            floorlight_house::PartSpace::Floor => local + Vec3::new(0.0, 0.0, f.elevation),
        })
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use floorlight_core::{ServerEnd, Waker, in_proc_pair};
    use floorlight_protocol::{ConnectionState, EntityRef, EntityState, SourceId};
    use floorlight_render::Aabb;
    use glam::Vec3;

    use super::*;

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) {}
    }

    fn setup() -> (AppState, ServerEnd, ClientEnd) {
        let (s, c) = in_proc_pair(Arc::new(NoWake), Arc::new(NoWake), 16);
        let cam = OrbitCamera::framing(Aabb {
            min: Vec3::ZERO,
            max: Vec3::new(5.0, 4.0, 2.6),
        });
        (AppState::new(cam), s, c)
    }

    const VP: Vec2 = Vec2::new(800.0, 600.0);

    /// P8.G.5: a player's sound settings are asked for once per connection, and not again
    /// once the hub answered.
    #[test]
    fn device_controls_asked_once() {
        use floorlight_protocol::{ClientMsg, EntityRef, SourceId};
        let (mut app, s, c) = setup();
        let tv = EntityRef::new(SourceId(0), "media_player.tv");
        let asks = |s: &ServerEnd| {
            std::iter::from_fn(|| s.try_recv())
                .filter(|m| matches!(m, ClientMsg::GetDeviceControls { .. }))
                .count()
        };
        app.ask_device_controls(&tv, &c);
        assert_eq!(asks(&s), 0, "not while disconnected");
        s.send(ServerMsg::ConnectionState(
            floorlight_protocol::ConnectionState::Connected,
        ))
        .unwrap();
        app.on_server_msgs(&c, 0);
        app.ask_device_controls(&tv, &c);
        app.ask_device_controls(&tv, &c);
        assert_eq!(asks(&s), 1);
        s.send(ServerMsg::DeviceControls {
            of: tv.clone(),
            controls: vec![],
        })
        .unwrap();
        app.on_server_msgs(&c, 0);
        assert_eq!(app.replica.device_controls(&tv), Some(&[][..]));
    }

    fn sun(az: f32, day: bool) -> ServerMsg {
        ServerMsg::Sun(Some(floorlight_protocol::SunState {
            azimuth_deg: az,
            elevation_deg: if day { 30.0 } else { -5.0 },
            day,
        }))
    }

    /// P5.2.2: a new sun asks for one frame and hands the shell the new sun once.
    #[test]
    fn sun_change_requests_one_frame() {
        let (mut app, s, c) = setup();
        assert_eq!(app.take_sun(), None, "nothing to apply yet");
        s.send(sun(180.0, true)).unwrap();
        assert!(app.on_server_msgs(&c, 0));
        let got = app.take_sun().expect("the shell applies it");
        assert_eq!(got.map(|x| x.azimuth_deg), Some(180.0));
        assert_eq!(app.take_sun(), None, "once");
        assert!(!app.on_server_msgs(&c, 1), "nothing new");
    }

    /// P5.3.1: a day flip under Auto switches the palette once; a sun without a flip
    /// does not.
    #[test]
    fn theme_flip_rebuilds_palette_once() {
        use floorlight_protocol::theme::ThemeMode;
        let (mut app, s, c) = setup();
        s.send(ServerMsg::Theme(Box::new(crate::app::theme::tests::spec(
            ThemeMode::Auto,
        ))))
        .unwrap();
        assert!(app.on_server_msgs(&c, 0), "new themes draw");
        assert_eq!(
            app.take_theme().map(|p| p.name),
            Some("D".into()),
            "no sun: dark"
        );
        assert_eq!(app.take_theme(), None, "once");
        s.send(sun(180.0, false)).unwrap();
        app.on_server_msgs(&c, 1);
        assert_eq!(app.take_theme(), None, "night: still dark");
        s.send(sun(185.0, true)).unwrap();
        assert!(app.on_server_msgs(&c, 2));
        assert_eq!(
            app.take_theme().map(|p| p.name),
            Some("L".into()),
            "sunrise"
        );
        s.send(sun(190.0, true)).unwrap();
        app.on_server_msgs(&c, 3);
        assert_eq!(app.take_theme(), None, "no flip, no rebuild");
    }

    #[test]
    fn idle_sun_tick_without_change_draws_nothing() {
        let (mut app, s, c) = setup();
        s.send(sun(180.0, true)).unwrap();
        app.on_server_msgs(&c, 0);
        app.take_sun();
        // the same sun again (a resync re-sends it): no frame, nothing to apply
        s.send(sun(180.0, true)).unwrap();
        assert!(!app.on_server_msgs(&c, 60_000));
        assert_eq!(app.take_sun(), None);
    }

    #[test]
    fn no_messages_no_redraw() {
        let (mut app, _s, c) = setup();
        assert!(!app.on_server_msgs(&c, 0));
    }

    #[test]
    fn state_messages_request_a_redraw() {
        let (mut app, s, c) = setup();
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        let st = EntityState {
            state: "on".into(),
            attributes: vec![],
            last_changed: 0.0,
            last_updated: 0.0,
        };
        s.send(ServerMsg::Snapshot {
            entities: vec![(EntityRef::new(SourceId(0), "light.demo"), st)],
        })
        .unwrap();
        assert!(app.on_server_msgs(&c, 0));
        assert_eq!(app.replica.connection(), ConnectionState::Connected);
        assert!(!app.on_server_msgs(&c, 1), "drained");
    }

    fn state(id: &str, s: &str) -> (EntityRef, EntityState) {
        (
            EntityRef::new(SourceId(0), id),
            EntityState {
                state: s.into(),
                attributes: vec![],
                last_changed: 0.0,
                last_updated: 0.0,
            },
        )
    }

    fn change(id: &str, s: &str) -> ServerMsg {
        ServerMsg::EntityDelta(vec![floorlight_protocol::EntityDiff::Change {
            id: EntityRef::new(SourceId(0), id),
            state: Some(s.into()),
            set_attrs: vec![],
            remove_attrs: vec![],
            last_changed: None,
            last_updated: None,
        }])
    }

    #[test]
    fn only_bound_entities_request_a_redraw() {
        let (mut app, s, c) = setup();
        let demo = EntityRef::new(SourceId(0), "light.demo");
        app.policy.bind(&demo, Vis::SCENE, Class::Discrete);
        app.policy.set_visible(&demo, Vis::SCENE, true);
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot {
            entities: vec![state("light.demo", "off"), state("sensor.noise_0", "0")],
        })
        .unwrap();
        assert!(app.on_server_msgs(&c, 0));
        app.frame(0, 16.0, &mut Vec::new());
        s.send(change("sensor.noise_0", "1")).unwrap();
        assert!(
            !app.on_server_msgs(&c, 1),
            "noise on an unbound entity: no frame"
        );
        s.send(change("light.demo", "on")).unwrap();
        assert!(app.on_server_msgs(&c, 2));
        assert_eq!(app.dirty_bound().len(), 1);
        app.frame(2, 16.0, &mut Vec::new());
        assert!(app.dirty_bound().is_empty());
    }

    #[test]
    fn repeated_connection_state_does_not_redraw() {
        let (mut app, s, c) = setup();
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        assert!(app.on_server_msgs(&c, 0));
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        assert!(!app.on_server_msgs(&c, 1));
    }

    #[test]
    fn idle_frame_does_not_request_more() {
        let (mut app, _s, c) = setup();
        assert!(!app.frame(0, 16.0, &mut Vec::new()).keep_animating);
        app.on_gesture(Gesture::Orbit(Vec2::new(30.0, 0.0)), VP, &c, 0);
        app.frame(16, 16.0, &mut Vec::new());
        app.on_gesture(Gesture::Release, VP, &c, 16);
        let mut t = 32;
        while app.frame(t, 16.0, &mut Vec::new()).keep_animating {
            t += 16;
            assert!(t < 2_000, "inertia must settle");
        }
        assert!(!app.frame(t + 16, 16.0, &mut Vec::new()).keep_animating);
    }

    #[test]
    fn camera_gestures_redraw_and_taps_do_not_yet() {
        let (mut app, _s, c) = setup();
        assert!(
            app.on_gesture(
                Gesture::Zoom {
                    factor: 1.2,
                    center: VP * 0.5
                },
                VP,
                &c,
                0
            )
            .redraw
        );
        assert!(
            app.on_gesture(Gesture::Pan(Vec2::new(5.0, 0.0)), VP, &c, 0)
                .redraw
        );
        assert!(!app.on_gesture(Gesture::Tap(VP * 0.5), VP, &c, 0).redraw);
    }

    fn minimal_scene() -> (AppState, ServerEnd, ClientEnd, floorlight_house::House) {
        let (mut app, s, c) = setup();
        let house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        app.camera = OrbitCamera::framing(house_bounds(&house).unwrap());
        let instances = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        app.set_scene(&house, &instances);
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot {
            entities: vec![state("light.demo", "off")],
        })
        .unwrap();
        app.on_server_msgs(&c, 0);
        let mut changes = Vec::new();
        app.frame(0, 16.0, &mut changes);
        assert_eq!(changes.len(), 1, "the lamp's initial state is uploaded");
        (app, s, c, house)
    }

    /// ADR 0052: a lamp on a smart plug (`switch`) is uploaded warm white at full
    /// brightness while on, so the renderer lights its room; off it is dark again.
    #[test]
    fn a_lamp_on_a_switch_is_uploaded_as_a_light() {
        let (mut app, s, c) = setup();
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        house.floors[0].objects[0].entity = Some(floorlight_house::Entity("switch.plug".into()));
        let instances = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        app.set_scene(&house, &instances);
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot {
            entities: vec![state("switch.plug", "on")],
        })
        .unwrap();
        app.on_server_msgs(&c, 0);
        let mut changes = Vec::new();
        app.frame(0, 16.0, &mut changes);
        assert!(!changes.is_empty());
        assert!(
            changes
                .iter()
                .any(|(_, i)| i.emissive == [1.0, 0.82, 0.48, 1.0]),
            "{changes:?}"
        );
    }

    fn lamp_px(app: &AppState, house: &floorlight_house::House) -> Vec2 {
        let centre = first_lamp_centre(house).unwrap();
        project(app.camera.view_proj(VP), centre, VP).unwrap()
    }

    #[test]
    fn tap_on_lamp_sends_command_and_lights_the_next_frame() {
        let (mut app, s, c, house) = minimal_scene();
        let px = lamp_px(&app, &house);
        assert_eq!(
            app.entity_at(px, VP),
            Some(&EntityRef::new(SourceId(0), "light.demo"))
        );
        assert!(app.on_gesture(Gesture::Tap(px), VP, &c, 10).redraw);
        assert!(matches!(
            s.try_recv(),
            Some(floorlight_protocol::ClientMsg::Command { .. })
        ));
        let mut changes = Vec::new();
        app.frame(11, 16.0, &mut changes);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].1.emissive, [1.0, 0.82, 0.48, 1.0]);
        let mut again = Vec::new();
        app.frame(12, 16.0, &mut again);
        assert!(again.is_empty(), "nothing changes without new input");
    }

    #[test]
    fn object_owns_a_part_range() {
        let (mut app, _s, _c) = setup();
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        let lamp = house.floors[0]
            .objects
            .iter_mut()
            .find(|o| o.id.as_str() == "lamp1")
            .unwrap();
        lamp.kind = floorlight_house::ObjectKind::Lamp(floorlight_house::LampKind::Generic);
        app.camera = OrbitCamera::framing(house_bounds(&house).unwrap());
        let objects = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        let parts = objects.slots_of(&ObjectId::from("lamp1")).unwrap();
        assert_eq!(parts.len(), 2, "body + emitter");
        app.set_scene(&house, &objects);
        // both parts pick to the lamp's entity
        for &(slot, _) in parts {
            let model = glam::Mat4::from_cols_array_2d(&objects.instances[slot as usize].model);
            let px = project(
                app.camera.view_proj(VP),
                model.transform_point3(glam::Vec3::ZERO),
                VP,
            )
            .unwrap();
            assert_eq!(
                app.entity_at(px, VP),
                Some(&EntityRef::new(SourceId(0), "light.demo")),
                "slot {slot}"
            );
        }
    }

    #[test]
    fn the_whole_object_box_is_tappable() {
        let (app, _s, _c, house) = minimal_scene();
        // a point inside the floor lamp's box but beside its thin stand (lamp1: pos
        // (4.2, 3.2), size 0.3 × 0.3 × 1.6)
        let side = glam::Vec3::new(4.2 + 0.12, 3.2 - 0.12, 0.5);
        let px = project(app.camera.view_proj(VP), side, VP).unwrap();
        assert_eq!(
            app.entity_at(px, VP),
            Some(&EntityRef::new(SourceId(0), "light.demo"))
        );
        let _ = house;
    }

    fn devices_scene(
        front_door: &str,
    ) -> (
        AppState,
        ServerEnd,
        ClientEnd,
        floorlight_render::SceneObjects,
    ) {
        let (mut app, s, c) = setup();
        let house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/devices.ron"))
                .unwrap();
        let objects = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        app.set_scene(&house, &objects);
        let mut door = state("binary_sensor.front_door", front_door);
        door.1.attributes = vec![(
            "device_class".into(),
            floorlight_protocol::AttrValue::Str("door".into()),
        )];
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot {
            entities: vec![door],
        })
        .unwrap();
        app.on_server_msgs(&c, 0);
        (app, s, c, objects)
    }

    /// The front door leaf's model after the frame's changes.
    fn leaf_of(
        objects: &floorlight_render::SceneObjects,
        changes: &[(u32, BlockInstance)],
    ) -> Option<glam::Mat4> {
        let leaf = objects
            .leaves
            .iter()
            .find(|l| l.id.as_str() == "d1")
            .unwrap();
        let slot = leaf.slots[0].0;
        changes
            .iter()
            .find(|(s, _)| *s == slot)
            .map(|(_, i)| glam::Mat4::from_cols_array_2d(&i.model))
    }

    fn front_door_pivot(
        objects: &floorlight_render::SceneObjects,
    ) -> floorlight_house::OpeningPivot {
        objects
            .leaves
            .iter()
            .find(|l| l.id.as_str() == "d1")
            .unwrap()
            .pivot
            .clone()
    }

    fn near(a: glam::Mat4, b: glam::Mat4) -> bool {
        a.abs_diff_eq(b, 1e-4)
    }

    /// F14: a double casement window/patio door opens both sashes (90° door swing) when
    /// only one contact is bound, and opens left and right sashes independently when both
    /// `contact` and `contact_right` are bound.
    #[test]
    fn double_window_one_contact_opens_both_sashes_two_contacts_open_independently() {
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        let w = &mut house.floors[0].walls[1].openings[0];
        w.kind = floorlight_house::OpeningKind::DoubleWindow;
        w.sill = 0.0;
        w.height = 2.1;
        w.width = 1.6;
        w.contact = Some(floorlight_house::Entity("binary_sensor.patio_left".into()));
        w.contact_right = None;

        // Case 1: single sensor opens BOTH sashes
        let (mut app, s, c) = setup();
        let objects = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        let leaf = objects.leaves[0].clone();
        app.set_scene(&house, &objects);
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot {
            entities: vec![state("binary_sensor.patio_left", "on")],
        })
        .unwrap();
        app.on_server_msgs(&c, 0);
        let mut changes = Vec::new();
        app.frame(0, 16.0, &mut changes);
        for &(slot, sash, part) in &leaf.slots {
            let expected =
                floorlight_house::sash_model(&leaf.pivot, if sash == 2 { 0.0 } else { 1.0 }, sash)
                    * part;
            let got = changes
                .iter()
                .find(|(sl, _)| *sl == slot)
                .map(|(_, i)| glam::Mat4::from_cols_array_2d(&i.model))
                .expect("slot updated");
            assert!(
                near(got, expected),
                "single sensor should swing sash {sash} to 90° open"
            );
        }

        // Case 2: two sensors open left and right sashes independently
        house.floors[0].walls[1].openings[0].contact_right =
            Some(floorlight_house::Entity("binary_sensor.patio_right".into()));
        let (mut app, s, c) = setup();
        let objects = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        let leaf = objects.leaves[0].clone();
        app.set_scene(&house, &objects);
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot {
            entities: vec![
                state("binary_sensor.patio_left", "on"),
                state("binary_sensor.patio_right", "off"),
            ],
        })
        .unwrap();
        app.on_server_msgs(&c, 0);
        let mut changes = Vec::new();
        app.frame(0, 16.0, &mut changes);
        // no duplicate slot updates in the same frame even when both contacts arrive together
        let unique_slots: std::collections::HashSet<u32> =
            changes.iter().map(|(sl, _)| *sl).collect();
        assert_eq!(unique_slots.len(), changes.len());
        for &(slot, sash, part) in &leaf.slots {
            let open = if sash == 0 { 1.0 } else { 0.0 };
            let expected = floorlight_house::sash_model(&leaf.pivot, open, sash) * part;
            let got = changes
                .iter()
                .find(|(sl, _)| *sl == slot)
                .map(|(_, i)| glam::Mat4::from_cols_array_2d(&i.model))
                .expect("slot updated");
            assert!(
                near(got, expected),
                "two sensors: only left sash (0) should be open, sash {sash} had wrong pose"
            );
        }

        // Now open the right sensor: right sash swings open while left stays open
        s.send(change("binary_sensor.patio_right", "on")).unwrap();
        app.on_server_msgs(&c, 100);
        changes.clear();
        app.frame(100, 16.0, &mut changes);
        changes.clear();
        app.frame(100 + u64::from(SWING_MS), 16.0, &mut changes);
        for &(slot, sash, part) in &leaf.slots {
            let open = if sash == 2 { 0.0 } else { 1.0 };
            let expected = floorlight_house::sash_model(&leaf.pivot, open, sash) * part;
            let got = changes
                .iter()
                .find(|(sl, _)| *sl == slot)
                .map(|(_, i)| glam::Mat4::from_cols_array_2d(&i.model))
                .expect("slot updated after right sash tween");
            assert!(
                near(got, expected),
                "after right sensor opens, both sashes should be open (sash {sash})"
            );
        }
    }

    #[test]
    fn contact_known_at_startup_does_not_animate() {
        let (mut app, _s, _c, objects) = devices_scene("on");
        let mut changes = Vec::new();
        let needs = app.frame(0, 16.0, &mut changes);
        assert!(!needs.keep_animating);
        let open = floorlight_house::leaf_model(&front_door_pivot(&objects), 1.0);
        assert!(near(leaf_of(&objects, &changes).unwrap(), open));
    }

    #[test]
    fn contact_flip_animates_then_stops() {
        let (mut app, s, c, objects) = devices_scene("off");
        let mut changes = Vec::new();
        app.frame(0, 16.0, &mut changes);
        s.send(change("binary_sensor.front_door", "on")).unwrap();
        assert!(app.on_server_msgs(&c, 1000), "a contact flip needs a frame");
        let mut running = Vec::new();
        for t in [1000, 1100, 1200, 1300] {
            changes.clear();
            let needs = app.frame(t, 16.0, &mut changes);
            assert!(needs.leaves_moved, "the shadow map follows the leaf at {t}");
            running.push(needs.keep_animating);
            assert!(
                leaf_of(&objects, &changes).is_some(),
                "the leaf moves at {t}"
            );
        }
        assert_eq!(running, [true, true, true, false]);
        let open = floorlight_house::leaf_model(&front_door_pivot(&objects), 1.0);
        assert!(near(leaf_of(&objects, &changes).unwrap(), open));
        changes.clear();
        let idle = app.frame(1316, 16.0, &mut changes);
        assert!(!idle.keep_animating && !idle.leaves_moved);
        assert!(changes.is_empty(), "idle after the swing");
    }

    /// `minimal.ron` plus a blind (`cover.blind`) and a fan (`fan.ceiling`).
    fn motion_scene(
        entities: Vec<(EntityRef, EntityState)>,
    ) -> (
        AppState,
        ServerEnd,
        ClientEnd,
        floorlight_render::SceneObjects,
    ) {
        let (mut app, s, c) = setup();
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        let base = house.floors[0].objects[0].clone();
        for (id, preset, entity) in [
            ("blind", "blind", "cover.blind"),
            ("fan", "fan", "fan.ceiling"),
        ] {
            let mut o = base.clone();
            o.id = id.into();
            o.kind = floorlight_house::ObjectKind::Preset(preset.into());
            o.entity = Some(floorlight_house::Entity(entity.into()));
            house.floors[0].objects.push(o);
        }
        let objects = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        app.set_scene(&house, &objects);
        app.set_floors(&house);
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        s.send(ServerMsg::Snapshot { entities }).unwrap();
        app.on_server_msgs(&c, 0);
        (app, s, c, objects)
    }

    fn mover_slots(objects: &floorlight_render::SceneObjects, object: &str) -> Vec<u32> {
        objects
            .movers
            .iter()
            .filter(|m| m.object.as_str() == object)
            .map(|m| m.slot)
            .collect()
    }

    #[test]
    fn cover_position_change_animates_then_stops() {
        let closed = state("cover.blind", "closed");
        let (mut app, s, c, objects) = motion_scene(vec![closed]);
        let slab = mover_slots(&objects, "blind")[0];
        let mut changes = Vec::new();
        app.frame(0, 16.0, &mut changes);
        assert!(
            changes.iter().any(|(sl, _)| *sl == slab),
            "placed in the first frame"
        );
        changes.clear();
        assert!(!app.frame(16, 16.0, &mut changes).keep_animating);
        s.send(change("cover.blind", "open")).unwrap();
        assert!(app.on_server_msgs(&c, 1000), "a cover change needs a frame");
        let mut running = Vec::new();
        for t in [1000, 1100, 1200, 1300] {
            changes.clear();
            let needs = app.frame(t, 16.0, &mut changes);
            running.push(needs.keep_animating);
            assert!(
                changes.iter().any(|(sl, _)| *sl == slab),
                "the slab moves at {t}"
            );
        }
        assert_eq!(running, [true, true, true, false]);
        // fully open: the slab is a thin strip at the top
        let m = glam::Mat4::from_cols_array_2d(
            &changes.iter().find(|(sl, _)| *sl == slab).unwrap().1.model,
        );
        let base = glam::Mat4::from_cols_array_2d(&objects.instances[slab as usize].model);
        let h = |m: glam::Mat4| m.transform_vector3(glam::Vec3::Z).length();
        assert!(h(m) < h(base) * 0.05, "open slab {} of {}", h(m), h(base));
        changes.clear();
        let idle = app.frame(1316, 16.0, &mut changes);
        assert!(!idle.keep_animating && !idle.spinning && changes.is_empty());
    }

    #[test]
    fn spinning_fan_keeps_drawing_until_off() {
        let mut fan = state("fan.ceiling", "on");
        fan.1.attributes = vec![(
            "percentage".into(),
            floorlight_protocol::AttrValue::Num(50.0),
        )];
        let (mut app, s, c, objects) = motion_scene(vec![fan]);
        let blades = mover_slots(&objects, "fan");
        assert_eq!(blades.len(), 2);
        let mut changes = Vec::new();
        let needs = app.frame(0, 16.0, &mut changes);
        assert!(needs.spinning, "a visible fan that is on spins");
        changes.clear();
        let spin = app.frame(16, 16.0, &mut changes);
        assert!(
            spin.spinning && !spin.leaves_moved,
            "spinning blades never re-render the shadow map (phase 7 review I3)"
        );
        assert!(
            !needs.keep_animating,
            "spinning is paced by the shell, not continuous"
        );
        changes.clear();
        let needs = app.frame(33, 33.0, &mut changes);
        assert!(needs.spinning);
        assert!(
            blades.iter().all(|b| changes.iter().any(|(sl, _)| sl == b)),
            "the blades turn"
        );
        s.send(change("fan.ceiling", "off")).unwrap();
        app.on_server_msgs(&c, 100);
        changes.clear();
        assert!(!app.frame(100, 16.0, &mut changes).spinning, "off: still");
        changes.clear();
        let idle = app.frame(200, 16.0, &mut changes);
        assert!(
            !idle.spinning && !idle.keep_animating && changes.is_empty(),
            "idle"
        );
    }

    #[test]
    fn presence_asks_for_no_frames_while_not_drawn() {
        let (mut app, _s, _c, _o) = motion_scene(vec![]);
        let mut h =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        h.floors[0].rooms[0].occupancy = Some(floorlight_house::Entity("binary_sensor.fp2".into()));
        app.bind_presence(&crate::presence::Presence::from_house(&h));
        let id = EntityRef::new(SourceId(0), "binary_sensor.fp2");
        assert!(app.policy.is_visible_in(&id, Vis::PRESENCE));
        app.set_presence_drawn(false);
        assert!(
            !app.policy.is_visible_in(&id, Vis::PRESENCE),
            "the editor is open"
        );
        app.set_presence_drawn(true);
        assert!(app.policy.is_visible_in(&id, Vis::PRESENCE));
    }

    #[test]
    fn hidden_floor_fan_does_not_spin() {
        let fan = state("fan.ceiling", "on");
        let (mut app, _s, _c, _objects) = motion_scene(vec![fan]);
        let fan_id = EntityRef::new(SourceId(0), "fan.ceiling");
        app.policy.set_visible(&fan_id, Vis::SCENE, false);
        // an overlay showing the fan's entity does not make the hidden blades spin (M1)
        app.policy.bind(&fan_id, Vis::OVERLAY, Class::Discrete);
        app.policy.set_visible(&fan_id, Vis::OVERLAY, true);
        let mut changes = Vec::new();
        assert!(!app.frame(0, 16.0, &mut changes).spinning);
    }

    #[test]
    fn panel_commands_go_out_optimistically() {
        let (mut app, s, c, _house) = minimal_scene();
        let lamp = ObjectId::from("lamp1");
        let (id, state, kind) = app.panel_target(&lamp).expect("the lamp has a panel");
        assert_eq!(id, &EntityRef::new(SourceId(0), "light.demo"));
        assert_eq!(&*state.state, "off");
        assert_eq!(kind.id(), "light");
        let id = id.clone();
        assert!(
            app.panel_target(&ObjectId::from("sofa")).is_none(),
            "no entity, no panel"
        );
        let cmd =
            crate::devices::light_command(&id, crate::devices::LightChange::BrightnessPct(50.0));
        assert!(app.send_command(cmd, &c, 20));
        assert!(matches!(
            s.try_recv(),
            Some(floorlight_protocol::ClientMsg::Command { .. })
        ));
        let mut changes = Vec::new();
        app.frame(21, 16.0, &mut changes);
        assert_eq!(
            changes.len(),
            1,
            "the optimistic brightness is drawn at once"
        );
        assert!((changes[0].1.emissive[3] - 128.0 / 255.0).abs() < 1e-3);
    }

    /// 1.3 direct manipulation: hold a dimmable lamp and drag up: brightness commands go
    /// out (optimistic), the bubble shows the value, the release sends the final value and
    /// no panel opens; a hold without a drag opens the panel on release.
    #[test]
    fn a_held_lamp_is_forgotten_by_any_other_gesture() {
        // phase 12 review I1: a right click or a pinch after a hold must not leave the
        // lamp held for a later drag on empty floor
        let (mut app, s, c, house) = minimal_scene();
        let mut dim = state("light.demo", "on").1;
        dim.attributes = vec![(
            "brightness".into(),
            floorlight_protocol::AttrValue::Num(51.0),
        )];
        s.send(ServerMsg::Snapshot {
            entities: vec![(
                floorlight_protocol::EntityRef::new(SourceId(0), "light.demo"),
                dim,
            )],
        })
        .unwrap();
        app.on_server_msgs(&c, 1);
        let px = lamp_px(&app, &house);
        app.on_gesture(Gesture::LongPress(px), VP, &c, 400);
        assert!(app.holds_adjustable());
        app.on_gesture(Gesture::Orbit(Vec2::new(4.0, 0.0)), VP, &c, 420);
        assert!(!app.holds_adjustable(), "an orbit forgets the hold");
        app.on_gesture(Gesture::AdjustStart(VP * 0.1), VP, &c, 440);
        assert!(
            app.adjust_bubble().is_none(),
            "no adjustment of the old lamp"
        );
        // a right click: long press and hold end at once opens the panel
        app.on_gesture(Gesture::LongPress(px), VP, &c, 500);
        let end = app.on_gesture(Gesture::HoldEnd(px), VP, &c, 500);
        assert!(end.open_panel.is_some());
        assert!(!app.holds_adjustable());
    }

    #[test]
    fn hold_and_drag_dims_a_lamp() {
        let (mut app, s, c, house) = minimal_scene();
        let mut dim = state("light.demo", "on").1;
        dim.attributes = vec![(
            "brightness".into(),
            floorlight_protocol::AttrValue::Num(51.0),
        )];
        s.send(ServerMsg::Snapshot {
            entities: vec![(
                floorlight_protocol::EntityRef::new(SourceId(0), "light.demo"),
                dim,
            )],
        })
        .unwrap();
        app.on_server_msgs(&c, 1);
        while s.try_recv().is_some() {}
        let px = lamp_px(&app, &house);
        let held = app.on_gesture(Gesture::LongPress(px), VP, &c, 400);
        assert!(held.open_panel.is_none(), "the panel waits for the release");
        app.on_gesture(Gesture::AdjustStart(px), VP, &c, 450);
        app.on_gesture(Gesture::Adjust { dy: 100.0 }, VP, &c, 460);
        let (at, value, kind) = app.adjust_bubble().expect("bubble");
        assert_eq!((at, value), (px, 70.0));
        assert_eq!(kind, crate::features::adjust::AdjustKind::Brightness);
        app.on_gesture(Gesture::Adjust { dy: 160.0 }, VP, &c, 480);
        let end = app.on_gesture(Gesture::AdjustEnd, VP, &c, 500);
        assert!(end.open_panel.is_none());
        assert!(app.adjust_bubble().is_none());
        let sent: Vec<f64> = std::iter::from_fn(|| s.try_recv())
            .filter_map(|m| match m {
                floorlight_protocol::ClientMsg::Command {
                    cmd: floorlight_protocol::Command::CallService { data, .. },
                    ..
                } => match data.first() {
                    Some((_, floorlight_protocol::AttrValue::Num(v))) => Some(*v),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(
            sent,
            [70.0, 100.0],
            "the first value at once, the last on release"
        );
        // a hold released without a drag opens the panel
        app.on_gesture(Gesture::LongPress(px), VP, &c, 2000);
        let out = app.on_gesture(Gesture::HoldEnd(px), VP, &c, 2300);
        assert_eq!(out.open_panel.as_ref().map(|o| o.as_str()), Some("lamp1"));
    }

    #[test]
    fn disconnected_taps_and_panels_are_blocked() {
        let (mut app, s, c, house) = minimal_scene();
        let px = lamp_px(&app, &house);
        assert!(app.controls_enabled());
        s.send(ServerMsg::ConnectionState(ConnectionState::Reconnecting {
            attempt: 1,
            retry_in_ms: 1000,
        }))
        .unwrap();
        assert!(app.on_server_msgs(&c, 5), "the banner needs a frame");
        assert!(!app.controls_enabled());
        let tap = app.on_gesture(Gesture::Tap(px), VP, &c, 10);
        assert!(tap.blocked && !tap.redraw);
        assert!(s.try_recv().is_none(), "no command while disconnected");
        let press = app.on_gesture(Gesture::LongPress(px), VP, &c, 10);
        assert!(press.blocked);
        assert_eq!(press.open_panel, None);
        // the camera still moves
        assert!(
            app.on_gesture(Gesture::Orbit(Vec2::new(3.0, 0.0)), VP, &c, 11)
                .redraw
        );
        // a tap on empty space is not "blocked" (nothing would have happened anyway)
        assert!(
            !app.on_gesture(Gesture::Tap(Vec2::new(2.0, 2.0)), VP, &c, 12)
                .blocked
        );
        // reconnect restores everything without a restart
        s.send(ServerMsg::ConnectionState(ConnectionState::Connected))
            .unwrap();
        app.on_server_msgs(&c, 20);
        assert!(app.controls_enabled());
        assert!(app.on_gesture(Gesture::Tap(px), VP, &c, 30).redraw);
        assert!(matches!(
            s.try_recv(),
            Some(floorlight_protocol::ClientMsg::Command { .. })
        ));
    }

    #[test]
    fn active_floor_limits_picking() {
        let (mut app, _s, _c) = setup();
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        let mut upper = house.floors[0].clone();
        upper.id = "og".into();
        upper.elevation = 2.6;
        upper.objects.retain(|o| o.id.as_str() == "lamp1");
        upper.objects[0].id = "lamp_og".into();
        upper.objects[0].entity = Some(floorlight_house::Entity("light.upper".into()));
        for w in &mut upper.walls {
            w.openings.clear();
        }
        house.floors.push(upper);
        house.views.clear();
        app.camera = OrbitCamera::framing(house_bounds(&house).unwrap());
        let objects = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        app.set_scene(&house, &objects);
        let lamp = first_lamp_centre(&house).unwrap();
        let vp = app.camera.view_proj(VP);
        let ground_px = project(vp, lamp, VP).unwrap();
        let upper_px = project(vp, lamp + glam::Vec3::Z * 2.6, VP).unwrap();
        let upper = EntityRef::new(SourceId(0), "light.upper");
        let ground = EntityRef::new(SourceId(0), "light.demo");
        // all floors
        assert_eq!(app.active_floor(), None);
        assert_eq!(app.entity_at(ground_px, VP), Some(&ground));
        assert_eq!(app.entity_at(upper_px, VP), Some(&upper));
        // only the ground floor
        app.set_active_floor(Some(0));
        assert_eq!(app.entity_at(ground_px, VP), Some(&ground));
        assert_eq!(app.entity_at(upper_px, VP), None);
        // only the upper floor
        app.set_active_floor(Some(1));
        assert_eq!(app.entity_at(ground_px, VP), None);
        assert_eq!(app.entity_at(upper_px, VP), Some(&upper));
    }

    #[test]
    fn entity_list_is_requested_and_kept() {
        use floorlight_protocol::{ClientMsg, EntityInfo, ListSource};
        let (mut app, s, c) = setup();
        assert!(app.entities().is_none());
        app.request_entities(&c);
        let Some(ClientMsg::ListEntities { req }) = s.try_recv() else {
            panic!("a request")
        };
        let list = vec![EntityInfo {
            id: EntityRef::new(SourceId(0), "light.a"),
            name: "A".into(),
            device: None,
            device_id: None,
            platform: None,
            category: None,
            hidden: false,
            area: None,
        }];
        // an answer to an older request is ignored
        s.send(ServerMsg::EntityList {
            req: req.wrapping_sub(1),
            source: ListSource::States,
            entities: vec![],
        })
        .unwrap();
        s.send(ServerMsg::EntityList {
            req,
            source: ListSource::Registry,
            entities: list.clone(),
        })
        .unwrap();
        assert!(app.on_server_msgs(&c, 0), "the picker redraws");
        assert_eq!(app.entities(), Some((ListSource::Registry, &list[..])));
    }

    #[test]
    fn devices_and_pairing_codes_are_kept() {
        use floorlight_protocol::{DeviceId, DeviceInfo, Role};
        let (mut app, s, c) = setup();
        assert!(app.devices().is_none() && app.pair_code().is_none());
        let list = vec![DeviceInfo {
            id: DeviceId(1),
            name: "Mac".into(),
            role: Role::Admin,
            paired_ms: 1,
            last_seen_ms: 2,
        }];
        s.send(ServerMsg::Devices(list.clone())).unwrap();
        s.send(ServerMsg::PairCode {
            code: "123456".into(),
            role: Role::Viewer,
            expires_ms: 9,
            fingerprint: None,
        })
        .unwrap();
        assert!(app.on_server_msgs(&c, 0), "the panel redraws");
        assert_eq!(app.devices(), Some(&list[..]));
        assert_eq!(app.pair_code().map(|p| &*p.code), Some("123456"));
    }

    fn walls_of(house: &floorlight_house::House) -> Vec<floorlight_render::views::WallInfo> {
        let geo = floorlight_house::build_geometry(house).unwrap();
        floorlight_render::views::wall_infos(house, &floorlight_render::slots::SlotLayout::of(&geo))
    }

    #[test]
    fn cutaway_animates_when_the_camera_turns() {
        use floorlight_render::views::{CUTAWAY_MS, PLINTH_M, WallMode};
        let (mut app, _s, _c, house) = minimal_scene();
        app.set_walls(walls_of(&house));
        app.set_floors(&house);
        let mut out = Vec::new();
        // the first frame places the walls without animating
        assert!(!app.views(0, &mut out));
        assert_eq!(
            out.len(),
            4 + 1 + 1,
            "every wall, the floor and its roof get their first state"
        );
        let low_before: Vec<u32> = out
            .iter()
            .filter(|(_, s)| (s.cap_z - PLINTH_M).abs() < 1e-4)
            .map(|(slot, _)| *slot)
            .collect();
        assert!(
            !low_before.is_empty(),
            "the default view lowers the walls facing it"
        );
        out.clear();
        assert!(!app.views(16, &mut out), "nothing moves");
        assert!(out.is_empty());
        // turn the camera around: other walls face it now
        app.camera.yaw_deg += 180.0;
        out.clear();
        assert!(app.views(100, &mut out), "the walls animate");
        out.clear();
        assert!(app.views(200, &mut out));
        assert!(!out.is_empty(), "mid-animation the caps change");
        out.clear();
        assert!(
            !app.views(100 + u64::from(CUTAWAY_MS), &mut out),
            "done after 250 ms"
        );
        // all high
        app.set_wall_mode(WallMode::AllHigh);
        out.clear();
        app.views(1000, &mut out);
        out.clear();
        app.views(1000 + u64::from(CUTAWAY_MS), &mut out);
        assert!(out.iter().all(|(_, s)| s.cap_z > 2.5), "{out:?}");
    }

    /// P7.6.1: the roof shows only with every wall high and the toggle on; the cutaway,
    /// "all low" and the exploded view hide it.
    #[test]
    fn roof_hidden_in_cutaway() {
        use floorlight_render::slots::SlotLayout;
        use floorlight_render::views::WallMode;
        let (mut app, _s, _c, mut house) = minimal_scene();
        house.floors[0].roof = Some(floorlight_house::Roof {
            kind: floorlight_house::RoofKind::Gable {
                ridge_deg: 0.0,
                pitch_deg: 30.0,
            },
            overhang: 0.3,
        });
        app.set_walls(walls_of(&house));
        app.set_floors(&house);
        let roof = SlotLayout::of_house(&house).roof_slot(0);
        let mut out = Vec::new();
        let mut shown = |app: &mut AppState, t: u64| {
            out.clear();
            app.views(t, &mut out);
            out.iter()
                .rev()
                .find(|(s, _)| *s == roof)
                .map(|(_, st)| st.visible)
        };
        assert_eq!(shown(&mut app, 0), Some(0.0), "the cutaway hides it");
        app.set_wall_mode(WallMode::AllHigh);
        assert_eq!(shown(&mut app, 10), Some(1.0), "all walls high: shown");
        assert_eq!(shown(&mut app, 20), None, "unchanged: nothing sent");
        app.set_roofs(false);
        assert_eq!(shown(&mut app, 30), Some(0.0), "the toggle hides it");
        app.set_roofs(true);
        assert_eq!(shown(&mut app, 40), Some(1.0));
        app.set_wall_mode(WallMode::AllLow);
        assert_eq!(shown(&mut app, 50), Some(0.0), "walls low hide it");
        app.set_wall_mode(WallMode::AllHigh);
        assert_eq!(shown(&mut app, 60), Some(1.0));
        app.set_exploded(true);
        assert_eq!(shown(&mut app, 70), Some(0.0), "the exploded view hides it");
    }

    fn two_floors() -> floorlight_house::House {
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        let mut upper = house.floors[0].clone();
        upper.id = "og".into();
        upper.elevation = 2.6;
        upper.objects.retain(|o| o.id.as_str() == "lamp1");
        upper.objects[0].id = "lamp_og".into();
        upper.objects[0].entity = Some(floorlight_house::Entity("light.upper".into()));
        for w in &mut upper.walls {
            w.openings.clear();
        }
        house.floors.push(upper);
        house.views.clear();
        house
    }

    #[test]
    fn floor_views_dim_hide_and_explode() {
        use floorlight_render::slots::SlotLayout;
        use floorlight_render::views::{FLOOR_SWITCH_MS, PLINTH_M};
        let (mut app, _s, c) = setup();
        let house = two_floors();
        app.camera = OrbitCamera::framing(house_bounds(&house).unwrap());
        let objects = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        app.set_scene(&house, &objects);
        app.set_walls(walls_of(&house));
        app.set_floors(&house);
        let layout = SlotLayout::of_house(&house);
        let (ground, upper) = (layout.floor_slot(0), layout.floor_slot(1));
        let mut out = Vec::new();
        app.views(0, &mut out);
        let state_of = |out: &[(u32, floorlight_render::slots::SlotState)], slot| {
            out.iter()
                .rev()
                .find(|(s, _)| *s == slot)
                .map(|(_, st)| *st)
        };
        // the ground floor only: the upper floor fades out and hides
        app.set_active_floor(Some(0));
        out.clear();
        assert!(app.views(10, &mut out), "the switch animates");
        let t_end = 10 + u64::from(FLOOR_SWITCH_MS);
        out.clear();
        assert!(!app.views(t_end, &mut out));
        assert_eq!(
            state_of(&out, upper).unwrap().visible,
            0.0,
            "hidden after the fade"
        );
        // the upper floor: the ground floor is dimmed to 25 %
        app.set_active_floor(Some(1));
        out.clear();
        app.views(t_end + 1, &mut out);
        out.clear();
        app.views(t_end + 1 + u64::from(FLOOR_SWITCH_MS), &mut out);
        assert!((state_of(&out, ground).unwrap().dim - 0.25).abs() < 1e-4);
        // exploded: stacked 1.5 × height apart, walls low
        app.set_exploded(true);
        out.clear();
        let t2 = t_end + 1000;
        app.views(t2, &mut out);
        out.clear();
        app.views(t2 + u64::from(FLOOR_SWITCH_MS), &mut out);
        let up = state_of(&out, upper).unwrap();
        assert!((up.z_offset - 1.3).abs() < 1e-4, "{up:?}");
        let w = layout.wall_slot(1, 0);
        let wall = state_of(&out, w).unwrap();
        assert!((wall.cap_z - (2.6 + PLINTH_M)).abs() < 1e-4, "{wall:?}");
        // taps reach the upper lamp at its exploded height
        let lamp = first_lamp_centre(&house).unwrap() + glam::Vec3::Z * (2.6 + 1.3);
        let px = project(app.camera.view_proj(VP), lamp, VP).unwrap();
        assert_eq!(
            app.entity_at(px, VP),
            Some(&EntityRef::new(SourceId(0), "light.upper"))
        );
        let _ = c;
    }

    /// 1.3 room control: a tap on a room's floor (no device there) opens its room sheet;
    /// a tap outside every room opens nothing.
    #[test]
    fn tap_on_a_room_floor_opens_the_room() {
        let (mut app, _s, c, house) = minimal_scene();
        app.set_floors(&house);
        let inside = project(app.camera.view_proj(VP), glam::Vec3::new(1.0, 1.0, 0.0), VP).unwrap();
        let out = app.on_gesture(Gesture::Tap(inside), VP, &c, 0);
        assert_eq!(
            out.open_room,
            Some((0, floorlight_house::RoomId::from("r1")))
        );
        assert!(out.redraw);
        let out = app.on_gesture(Gesture::Tap(Vec2::new(2.0, 2.0)), VP, &c, 1000);
        assert_eq!(out.open_room, None);
    }

    #[test]
    fn double_tap_room_focuses_and_back_returns() {
        let (mut app, _s, c, house) = minimal_scene();
        app.set_floors(&house);
        let before = app.camera.pose();
        // a point on the living room floor, away from the furniture
        let inside = project(app.camera.view_proj(VP), glam::Vec3::new(1.0, 1.0, 0.0), VP).unwrap();
        assert!(app.on_gesture(Gesture::DoubleTap(inside), VP, &c, 0).redraw);
        for _ in 0..40 {
            app.camera.update(16.0);
        }
        let focused = app.camera.pose();
        assert!(
            focused.target.distance(glam::Vec3::new(2.5, 2.0, 0.0)) < 1e-3,
            "{focused:?}"
        );
        assert!((focused.pitch_deg - 60.0).abs() < 1e-3);
        assert!(focused.distance < before.distance);
        // a double tap outside any room returns to where we were
        assert!(
            app.on_gesture(Gesture::DoubleTap(Vec2::new(2.0, 2.0)), VP, &c, 1000)
                .redraw
        );
        for _ in 0..40 {
            app.camera.update(16.0);
        }
        assert!(app.camera.pose().target.distance(before.target) < 1e-3);
        // and once more outside: nothing to return to
        assert!(
            !app.on_gesture(Gesture::DoubleTap(Vec2::new(2.0, 2.0)), VP, &c, 2000)
                .redraw
        );
    }

    fn house_with_home() -> floorlight_house::House {
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        house.views[0].home = true;
        house
    }

    /// P10.6.1: the location room is framed like a double tap on it.
    #[test]
    fn start_frames_location_room() {
        let house = house_with_home();
        let t = home_target(&house, Some("r1"), None, 0, 30.0).unwrap();
        let HomeTarget::Room { floor, pose } = t else {
            panic!("{t:?}");
        };
        assert_eq!(floor, 0);
        assert_eq!(pose.target, glam::Vec3::new(2.5, 2.0, 0.0), "room centre");
        assert_eq!(pose.yaw_deg, 30.0);
        assert!(
            (pose.distance - 8.0 * HOME_ROOM_WIDEN).abs() < 1e-4,
            "5 m room × 1.6, widened"
        );
    }

    #[test]
    fn location_room_beats_default_view() {
        let mut house = house_with_home();
        let mut v = house.views[0].clone();
        v.name = "Sofa".into();
        v.home = false;
        v.yaw = 200.0;
        house.views.push(v);
        assert!(matches!(
            home_target(&house, Some("r1"), Some("Sofa"), 0, 0.0),
            Some(HomeTarget::Room { .. })
        ));
        let Some(HomeTarget::View(p)) = home_target(&house, None, Some("Sofa"), 0, 0.0) else {
            panic!("default view");
        };
        assert_eq!(p.yaw_deg, 200.0);
    }

    /// Review focus 4: a deleted room (or another house's room) and a deleted view fall
    /// back to the floor's home view.
    #[test]
    fn deleted_location_room_falls_back_to_home() {
        let house = house_with_home();
        let t = home_target(&house, Some("gone"), Some("gone too"), 0, 0.0);
        assert_eq!(t, Some(HomeTarget::View(home_pose(&house, 0).unwrap())));
    }

    #[test]
    fn home_view_pose() {
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        assert!(home_pose(&house, 0).is_none(), "no home view yet");
        house.views[0].home = true;
        let p = home_pose(&house, 0).unwrap();
        assert_eq!((p.yaw_deg, p.pitch_deg, p.distance), (45.0, 55.0, 10.0));
        assert_eq!(p.target, glam::Vec3::new(2.5, 2.0, 0.0));
    }

    /// Phase 2 review M6: with "All floors" a double tap focuses rooms on any floor (the
    /// nearest hit along the ray).
    #[test]
    fn room_focus_works_on_upper_floors_in_all_view() {
        let (mut app, _s, c) = setup();
        let mut house = two_floors();
        house.floors[1].rooms[0].id = "r_og".into();
        app.camera = OrbitCamera::framing(house_bounds(&house).unwrap());
        let objects = floorlight_render::object_instances(
            &house,
            &floorlight_render::Palette::blueprint_dark_placeholder(),
        );
        app.set_scene(&house, &objects);
        app.set_floors(&house);
        assert_eq!(app.active_floor(), None);
        // a point on the upper floor's floor, lifted in "All" (ADR 0044)
        let z = 2.6 + floorlight_render::views::ALL_FLOORS_GAP_M;
        let p = glam::Vec3::new(1.0, 1.0, z);
        let px = project(app.camera.view_proj(VP), p, VP).unwrap();
        assert!(app.on_gesture(Gesture::DoubleTap(px), VP, &c, 0).redraw);
        for _ in 0..40 {
            app.camera.update(16.0);
        }
        assert!(
            (app.camera.pose().target.z - z).abs() < 1e-3,
            "{:?}",
            app.camera.pose()
        );
    }

    /// Phase 2 review M7: a house without walls (an empty import) still gets a camera.
    #[test]
    fn empty_house_gets_default_bounds() {
        let mut house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        house.floors[0].walls.clear();
        house.floors[0].rooms.clear();
        house.floors[0].nodes.clear();
        let b = bounds_or_default(&house);
        assert!(b.max.x > b.min.x && b.max.z > b.min.z);
        let real =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        assert_eq!(bounds_or_default(&real), house_bounds(&real).unwrap());
    }

    #[test]
    fn tap_redraws_even_if_the_lamp_is_already_dirty() {
        let (mut app, s, c, house) = minimal_scene();
        s.send(change("light.demo", "off")).unwrap();
        // a pending, not yet drawn change for the lamp
        s.send(change("light.demo", "on")).unwrap();
        app.on_server_msgs(&c, 5);
        assert!(!app.dirty_bound().is_empty());
        let px = lamp_px(&app, &house);
        assert!(app.on_gesture(Gesture::Tap(px), VP, &c, 10).redraw);
    }

    /// Review I1: a timed-out command is reverted by `tick` even when no frame is drawn
    /// (minimised window), so the deadline cannot stay overdue and spin the event loop.
    #[test]
    fn overdue_deadline_is_consumed_without_a_frame() {
        let (mut app, _s, c, house) = minimal_scene();
        let px = lamp_px(&app, &house);
        app.on_gesture(Gesture::Tap(px), VP, &c, 10);
        let deadline = app.replica.next_deadline_ms().unwrap();
        assert!(app.tick(deadline), "the revert is visible");
        assert_eq!(app.replica.next_deadline_ms(), None);
        assert_eq!(
            app.replica.next_deadline_ms(),
            None,
            "nothing left to wake for"
        );
        let mut changes = Vec::new();
        app.frame(deadline + 2, 16.0, &mut changes);
        assert_eq!(
            changes.len(),
            1,
            "the revert is still drawn in the next frame"
        );
        assert_eq!(changes[0].1.emissive, [0.0; 4]);
    }

    /// Review I3: a lamp whose entity disappears must not keep glowing.
    #[test]
    fn removed_entity_turns_its_lamp_off() {
        let (mut app, s, c, _) = minimal_scene();
        s.send(change("light.demo", "on")).unwrap();
        app.on_server_msgs(&c, 1);
        let mut changes = Vec::new();
        app.frame(1, 16.0, &mut changes);
        assert_eq!(changes[0].1.emissive[3], 1.0);
        s.send(ServerMsg::EntityDelta(vec![
            floorlight_protocol::EntityDiff::Remove {
                id: EntityRef::new(SourceId(0), "light.demo"),
            },
        ]))
        .unwrap();
        assert!(app.on_server_msgs(&c, 2));
        changes.clear();
        app.frame(2, 16.0, &mut changes);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].1.emissive, [0.0; 4]);
    }

    #[test]
    fn tap_on_empty_floor_does_nothing() {
        let (mut app, s, c, _) = minimal_scene();
        assert!(
            !app.on_gesture(Gesture::Tap(Vec2::new(2.0, 2.0)), VP, &c, 10)
                .redraw
        );
        assert!(s.try_recv().is_none());
    }

    #[test]
    fn surface_errors_recover_without_busy_loop() {
        use AcquireAction as A;
        use AcquireStatus as S;
        assert_eq!(acquire_action(S::Success, 0), A::Draw);
        assert_eq!(acquire_action(S::Suboptimal, 0), A::DrawThenReconfigure);
        assert_eq!(acquire_action(S::Outdated, 0), A::Reconfigure);
        assert_eq!(acquire_action(S::Lost, 0), A::Recreate);
        assert_eq!(acquire_action(S::Timeout, 0), A::Skip);
        assert_eq!(acquire_action(S::Occluded, 0), A::Skip);
        assert_eq!(acquire_action(S::Validation, 0), A::Skip);
        assert_eq!(
            acquire_action(S::Outdated, MAX_SURFACE_RETRIES),
            A::Skip,
            "give up after a few retries instead of spinning"
        );
        assert_eq!(acquire_action(S::Lost, MAX_SURFACE_RETRIES), A::Skip);
    }

    #[test]
    fn next_wake_is_the_earliest_deadline() {
        assert_eq!(next_wake_ms(&[None, None]), None);
        assert_eq!(next_wake_ms(&[Some(500), None, Some(120)]), Some(120));
    }

    #[test]
    fn bounds_cover_all_floors() {
        let house =
            floorlight_house::from_ron_str(include_str!("../../../../examples/houses/minimal.ron"))
                .unwrap();
        let b = house_bounds(&house).unwrap();
        assert_eq!(b.min, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(b.max, Vec3::new(5.0, 4.0, 2.6));
    }

    #[test]
    fn zero_size_resize_is_noop() {
        assert_eq!(surface_action((0, 0), (800, 600)), SurfaceAction::Suspend);
        assert_eq!(surface_action((800, 0), (800, 600)), SurfaceAction::Suspend);
        assert_eq!(surface_action((800, 600), (800, 600)), SurfaceAction::Keep);
        assert_eq!(
            surface_action((1024, 768), (800, 600)),
            SurfaceAction::Reconfigure((1024, 768))
        );
        assert_eq!(
            surface_action((800, 600), (0, 0)),
            SurfaceAction::Reconfigure((800, 600)),
            "restore after minimise"
        );
    }
}
