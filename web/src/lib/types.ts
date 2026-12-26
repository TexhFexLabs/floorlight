// Core TypeScript definitions matching crates/hub/src/server/web_api.rs

export type Role = 'viewer' | 'controller' | 'admin';

export type PageId = 'home' | 'dashboard' | 'devices' | 'editor' | 'settings';

export type QualityTier = 'auto' | 'high' | 'medium' | 'mobile' | 'low';
export type ResolvedQuality = 'high' | 'medium' | 'mobile' | 'low';

export type CutawayMode = 'auto' | 'high' | 'low';
export type HeatmapMode = 'off' | 'temperature' | 'humidity' | 'co2' | 'power' | 'signal';
export type MarkerDensity = 'all' | 'active' | 'minimal' | 'off';

export interface EntityState {
  state: string;
  attributes: Record<string, unknown>;
  last_changed: number;
  last_updated: number;
}

export type EntityDiff =
  | { op: 'add'; id: string; state: EntityState }
  | {
      op: 'change';
      id: string;
      state: string | null;
      set_attrs: Record<string, unknown>;
      remove_attrs: string[];
      last_changed: number | null;
      last_updated: number | null;
    }
  | { op: 'remove'; id: string };

export interface DeviceInfo {
  id: number;
  name: string;
  role: Role;
  paired_ms: number;
  last_seen_ms: number;
}

export type ConnectionStatus =
  | { state: 'connecting' }
  | { state: 'connected' }
  | { state: 'reconnecting'; attempt: number; retry_in_ms: number }
  | { state: 'auth_failed' }
  | { state: 'disconnected' }
  | { state: 'certificate_changed' };

export interface SunState {
  azimuth_deg: number;
  elevation_deg: number;
  day: boolean;
}

export interface ThemePalette {
  name: string;
  dark: boolean;
  background: [number, number, number, number];
  wall: [number, number, number, number];
  floor: [number, number, number, number];
  block: [number, number, number, number];
  edge: [number, number, number, number];
  accent: [number, number, number, number];
  text: [number, number, number, number];
  panel: [number, number, number, number];
  warn: [number, number, number, number];
  surface: [number, number, number, number];
  card: [number, number, number, number];
  dim: [number, number, number, number];
  faint: [number, number, number, number];
  on_accent: [number, number, number, number];
  ok: [number, number, number, number];
  alert: [number, number, number, number];
  info: [number, number, number, number];
  glow: [number, number, number, number];
  outdoor_floor: [number, number, number, number];
  mono: boolean;
  edge_glow: number;
  extra?: [string, [number, number, number, number]][];
}

export interface ThemeSpec {
  palettes: ThemePalette[];
  default_mode: 'Auto' | 'Dark' | 'Light';
  default_dark: string;
  default_light: string;
}

export interface Alert {
  key: string;
  severity: 'notice' | 'warning' | 'critical';
  rule: 'open' | 'threshold' | 'unavailable' | 'battery';
  entity: string;
  object: string | null;
  server: string | null;
  since_ms: number;
  value: number | null;
}

export interface AlertThresholds {
  open_min: number;
  unavailable_min: number;
  battery_pct: number;
}

export interface TtsVoice {
  engine: string;
  languages: string[];
}

export interface HubSettings {
  ha_url: string | null;
  theme: string | null;
  theme_dark: string | null;
  theme_light: string | null;
  port: number;
  web: boolean;
  has_token: boolean;
  credentials_allowed: boolean;
  house: string | null;
  houses: string[];
  alerts: AlertThresholds;
  quick: string[];
  addon: boolean;
  tts_engine: string | null;
  tts_language: string | null;
  tts_voices: TtsVoice[];
}

export type MetricKind =
  | 'cpu_percent'
  | 'load'
  | 'temperature'
  | 'ram_percent'
  | 'disk'
  | 'net_rx'
  | 'net_tx'
  | 'uptime'
  | 'services'
  | 'generic';

export interface DashTile {
  metric: MetricKind;
  label: string | null;
  entities: string[];
  warn: number | null;
  crit: number | null;
}

export interface ServerDash {
  id: string;
  name: string;
  tiles: DashTile[];
}

export interface Dashboards {
  servers: ServerDash[];
}

export interface SeriesHistory {
  id: string;
  end_minute: number;
  buckets: ([number, number, number] | null)[];
}

export interface EntityInfo {
  id: string;
  name: string;
  device: string | null;
  device_id: string | null;
  platform: string | null;
  category: string | null;
  hidden: boolean;
  area: string | null;
}

export type DeviceKey =
  | { kind: 'paired'; id: number }
  | { kind: 'local' }
  | { kind: 'browser'; id: string };

export interface Profile {
  values: Record<string, string>;
  houses: Record<string, Record<string, string>>;
  locks: string[];
}

export interface ProfileView {
  own: Profile;
  defaults: Profile;
  rev: number;
  house: string;
}

export interface ProfileEntry {
  key: DeviceKey;
  name: string;
  kind: 'app' | 'browser' | 'hub_display';
  role: Role;
  online: boolean;
  last_seen_ms: number;
  first_user: string | null;
}

export interface BackupEntry {
  name: string;
  unix_ms: number;
  kind: 'rolling' | 'daily' | 'migration';
  bytes: number;
}

export interface BundleDiff {
  houses_new: string[];
  themes_new: string[];
  themes_kept: string[];
  config_changes: string[];
  has_credentials: boolean;
  app_version: string;
}

export interface Notice {
  key: string;
  args: Record<string, string>;
}

export interface Finding {
  kind: string;
  problem: boolean;
  floor: string;
  walls: string[];
  nodes: string[];
  rooms: string[];
  at: [number, number];
}

// ---------------------------------------------------------------------------
// House JSON model (matches floorlight_house::House serde JSON)
// ---------------------------------------------------------------------------

export type ObjectKind =
  | 'Box'
  | 'Cylinder'
  | 'Server'
  | 'Camera'
  | 'Vacuum'
  | 'Stairs'
  | { Preset: string }
  | { Lamp: 'Ceiling' | 'Pendant' | 'FloorLamp' | 'TableLamp' | 'Spot' | 'LedStrip' | 'Generic' }
  | { Sensor: 'Climate' | 'Contact' | 'Presence' | 'Generic' | 'Station' }
  | { Appliance: 'Washer' | 'Dryer' | 'Dishwasher' | 'Oven' };

export interface Opening {
  id: string;
  kind: 'Door' | 'Window' | 'DoubleWindow';
  offset: number;
  width: number;
  sill: number;
  height: number;
  hinge?: 'Left' | 'Right';
  swing?: 'Inward' | 'Outward';
  contact?: string | null;
  contact_right?: string | null;
}

export interface Wall {
  id: string;
  from: string;
  to: string;
  thickness: number;
  height?: number | null;
  openings: Opening[];
}

export interface RoomClimate {
  temperature?: string | null;
  humidity?: string | null;
  co2?: string | null;
  values?: string[];
}

export interface Room {
  id: string;
  name: string;
  boundary: string[];
  climate?: RoomClimate | null;
  occupancy?: string | null;
  outdoor?: boolean;
  scenes?: string[];
  power?: string | null;
  vacuum_segment?: string | null;
}

export interface StationBinding {
  device?: string | null;
  entities?: string[];
  shown?: string[];
  profile?: string | null;
}

export interface ApplianceBinding {
  power?: string | null;
  threshold_w?: number | null;
  remaining?: string | null;
}

export interface HouseObject {
  id: string;
  kind: ObjectKind;
  pos: [number, number, number];
  yaw: number;
  size: [number, number, number];
  entity?: string | null;
  overlay?: { visibility?: 'Always' | 'WhenActive' | 'Never' } | null;
  fov?: { h_deg: number; range_m: number } | null;
  device?: string | null;
  points?: [number, number][];
  remote?: string | null;
  station?: StationBinding | null;
  server?: string | null;
  targets?: [string, string][];
  look?: string | null;
  power?: string | null;
  motion?: string | null;
  appliance?: ApplianceBinding | null;
  room_switch?: boolean;
}

export interface Measurement {
  id: string;
  pos: [number, number, number];
  entity?: string | null;
}

export interface Underlay {
  asset: string;
  px: [number, number];
  origin: [number, number];
  m_per_px: number;
  rotation_deg?: number;
  opacity: number;
  locked?: boolean;
}

export interface FloorVoid {
  id: string;
  points: [number, number][];
}

export interface Roof {
  kind:
    | { Flat: { thickness: number } }
    | { Gable: { ridge_deg: number; pitch_deg: number } }
    | { Hip: { pitch_deg: number } }
    | { Shed: { dir_deg: number; pitch_deg: number } };
  overhang: number;
}

export interface Floor {
  id: string;
  name: string;
  elevation: number;
  height: number;
  nodes: Record<string, [number, number]>;
  walls: Wall[];
  rooms: Room[];
  objects: HouseObject[];
  measurements?: Measurement[];
  roof?: Roof | null;
  underlay?: Underlay | null;
  voids?: FloorVoid[];
}

export interface SavedView {
  name: string;
  floor: string;
  target: [number, number, number];
  yaw: number;
  pitch: number;
  dist: number;
  home?: boolean;
}

export interface Person {
  entity: string;
  area?: string | null;
}

export interface EnergyFlow {
  grid?: string | null;
  solar?: string | null;
  battery?: string | null;
  home?: string | null;
}

export interface House {
  schema: number;
  name: string;
  north_deg: number;
  units?: 'Metric' | 'Imperial';
  floors: Floor[];
  views?: SavedView[];
  triggers?: string[];
  people?: Person[];
  area_map?: [string, string][];
  energy?: EnergyFlow | null;
}

// ---------------------------------------------------------------------------
// Pre-triangulated 3D Geometry API (/api/web/geometry)
// ---------------------------------------------------------------------------

export interface WebShapeMesh {
  positions: number[];
  normals: number[];
  indices: number[];
}

export interface WebWallMesh {
  positions: number[];
  normals: number[];
  wall_index: number[];
  wall_rooms: number[];
  indices: number[];
}

export interface WebFloorSlab {
  positions: number[];
  normals: number[];
  outdoor: number[];
  floor_rooms: number[];
  indices: number[];
}

export interface WebSimpleMesh {
  positions: number[];
  normals: number[];
  indices: number[];
}

export interface WebEdges {
  positions: number[];
  tag: number[];
  tag2: number[];
  kind: number[];
}

export interface WebRoomMeta {
  id: string;
  name: string;
  outdoor: boolean;
  index: number;
  label: [number, number];
  bounds: [[number, number], [number, number]];
  polygon: [number, number][];
}

export interface WebPartInstance {
  shape_id: number;
  role: number; // 0=Body, 1=Emitter, 2=Leaf, 3=Moving
  space: number; // 0=Unit, 1=Floor
  local: number[];
  world: number[];
}

export interface WebObjectParts {
  id: string;
  room_index: number | null;
  object_pose: number[];
  parts: WebPartInstance[];
}

export interface WebOpeningPivot {
  id: string;
  wall_index: number;
  kind: number; // 0=Door, 1=Window, 2=DoubleWindow
  hinge_pos: [number, number, number];
  axis: [number, number, number];
  closed_dir: [number, number, number];
  inward: [number, number, number];
  width: number;
  height: number;
  sill: number;
  swing: number; // 0=Inward, 1=Outward
  contact: string | null;
  contact_right: string | null;
  leaf_parts: [number, number[]][];
}

export interface WebFloorGeometry {
  id: string;
  name: string;
  elevation: number;
  height: number;
  walls: WebWallMesh;
  floor: WebFloorSlab;
  ceiling: WebSimpleMesh;
  roof: WebSimpleMesh;
  edges: WebEdges;
  wall_chains: number[];
  wall_centers: [number, number][];
  wall_normals: [number, number][];
  rooms: WebRoomMeta[];
  objects: WebObjectParts[];
  openings: WebOpeningPivot[];
}

export interface WebGeometry {
  schema: number;
  bounds: { min: [number, number, number]; max: [number, number, number] };
  shapes: WebShapeMesh[];
  floors: WebFloorGeometry[];
}

export interface PresetCatalogItem {
  id: string;
  group: string;
  default_size: [number, number, number];
}

export interface PresetCatalogue {
  catalogue: PresetCatalogItem[];
  looks: {
    lamp: string[];
    sensor: string[];
    server: string[];
  };
}

export interface RendererStats {
  quality: ResolvedQuality;
  dpr: number;
  drawMs: number;
  framesRendered: number;
  gpuRenderer: string;
  active: boolean;
}
