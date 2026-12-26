import { detectLocale, tr, type Locale } from './i18n';
import { applyPaletteToDom, FALLBACK_DARK, resolveDarkMode, resolvePalette } from './theme';
import type {
  Alert,
  BackupEntry,
  BundleDiff,
  ConnectionStatus,
  CutawayMode,
  Dashboards,
  DeviceInfo,
  DeviceKey,
  EntityDiff,
  EntityInfo,
  EntityState,
  Finding,
  HeatmapMode,
  House,
  HouseObject,
  HubSettings,
  MarkerDensity,
  Notice,
  PageId,
  PresetCatalogue,
  Profile,
  ProfileEntry,
  ProfileView,
  QualityTier,
  RendererStats,
  Role,
  Room,
  SeriesHistory,
  SunState,
  ThemePalette,
  ThemeSpec,
  WebGeometry,
} from './types';
import {
  buildApiUrl,
  encodeImportBundleFrame,
  encodePutAssetFrame,
  HubSocket,
  isIngressContext,
  type BinaryServerFrame,
} from './ws';

export interface ToastItem {
  id: number;
  text: string;
  tone: 'info' | 'ok' | 'warn' | 'alert';
}

export interface ConfirmState {
  title: string;
  message: string;
  confirmLabel?: string;
  danger?: boolean;
  onConfirm: () => void;
}

export interface CameraSnap {
  url: string;
  width: number;
  height: number;
  takenMs: number;
}

interface OptimisticEntry {
  entity: string;
  state: string | null;
  setAttrs: Record<string, unknown>;
  expiresAt: number;
}

function rgbaToDataUrl(rgba: Uint8Array, width: number, height: number): string {
  if (width === 0 || height === 0 || rgba.length < width * height * 4) return '';
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) return '';
  const img = ctx.createImageData(width, height);
  img.data.set(rgba.subarray(0, width * height * 4));
  ctx.putImageData(img, 0, 0);
  return canvas.toDataURL('image/png');
}

function rgbToDataUrl(rgb: Uint8Array, width: number, height: number): string {
  if (width === 0 || height === 0 || rgb.length < width * height * 3) return '';
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) return '';
  const img = ctx.createImageData(width, height);
  const dst = img.data;
  for (let i = 0, j = 0; i < width * height * 3; i += 3, j += 4) {
    dst[j] = rgb[i];
    dst[j + 1] = rgb[i + 1];
    dst[j + 2] = rgb[i + 2];
    dst[j + 3] = 255;
  }
  ctx.putImageData(img, 0, 0);
  return canvas.toDataURL('image/jpeg', 0.88);
}

function lumaToDataUrl(luma: Uint8Array, width: number, height: number): string {
  if (width === 0 || height === 0 || luma.length < width * height) return '';
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) return '';
  const img = ctx.createImageData(width, height);
  const dst = img.data;
  for (let i = 0, j = 0; i < width * height; i += 1, j += 4) {
    const v = luma[i];
    dst[j] = v;
    dst[j + 1] = v;
    dst[j + 2] = v;
    dst[j + 3] = 255;
  }
  ctx.putImageData(img, 0, 0);
  return canvas.toDataURL('image/png');
}

export class FloorlightStore {
  // Connection & Session
  wsConnected = $state(false);
  haStatus = $state<ConnectionStatus>({ state: 'connecting' });
  role = $state<Role>('viewer');
  hubVersion = $state<string>('');
  haInfo = $state<{ version: string; entity_count: number } | null>(null);
  ownDevice = $state<DeviceInfo | null>(null);
  totalEntityCount = $state(0);

  // House & 3D Geometry
  house = $state<House | null>(null);
  houseRev = $state(0);
  findings = $state<Finding[]>([]);
  geometry = $state<WebGeometry | null>(null);
  geometryLoading = $state(false);
  presets = $state<PresetCatalogue | null>(null);

  // Live Entities (reassigned/version-bumped for fast Svelte 5 reactivity)
  entities = $state<Record<string, EntityState>>({});
  entityVersion = $state(0);
  private optimistic = new Map<number, OptimisticEntry>();
  private nextCmdId = 1;
  private nextReqId = 1;

  // Theme & Sun
  themeSpec = $state<ThemeSpec | null>(null);
  sun = $state<SunState | null>(null);
  palette = $state<ThemePalette>(FALLBACK_DARK);

  // Device Profile & Hub Settings
  profileView = $state<ProfileView | null>(null);
  profiles = $state<ProfileEntry[]>([]);
  hubSettings = $state<HubSettings | null>(null);
  pairedDevices = $state<DeviceInfo[]>([]);
  pairCode = $state<{ code: string; role: Role; expires_ms: number; fingerprint: string | null } | null>(null);
  backups = $state<BackupEntry[]>([]);
  bundlePreview = $state<BundleDiff | null>(null);
  haLoginState = $state<{ state: string; module?: string; code?: string } | null>(null);

  // Dashboards, Alerts, Quick Access, History, Media, Cameras, Assets
  dashboards = $state<Dashboards>({ servers: [] });
  alerts = $state<Alert[]>([]);
  quickList = $state<string[]>([]);
  history = $state<Record<string, SeriesHistory>>({});
  artwork = $state<Record<string, { key: string; url: string }>>({});
  cameraSnaps = $state<Record<string, CameraSnap>>({});
  assets = $state<Record<string, { url: string; width: number; height: number }>>({});
  deviceControls = $state<Record<string, string[]>>({});
  entityList = $state<EntityInfo[]>([]);
  entityListSource = $state<'registry' | 'states'>('states');
  lastSaveResult = $state<{ base_revision: number; status: string; rev?: number; current?: number; message?: string } | null>(null);
  liveValidation = $state<{ findings: Finding[]; error: string | null } | null>(null);
  lastAssetStored = $state<{ req: number; ok: boolean; id?: string; px?: [number, number]; error?: Notice } | null>(null);

  // Navigation & 3D View Controls
  page = $state<PageId>('home');
  activeFloorIdx = $state(0);
  selectedObjectId = $state<string | null>(null);
  selectedRoomId = $state<string | null>(null);
  cutawayMode = $state<CutawayMode>('auto');
  heatmapMode = $state<HeatmapMode>('off');
  showRoof = $state(false);
  showXray = $state(false);
  exploded = $state(false);
  searchOpen = $state(false);
  identifyBanner = $state(false);
  toasts = $state<ToastItem[]>([]);
  confirmDialog = $state<ConfirmState | null>(null);
  focusTarget = $state<{
    x: number;
    y: number;
    z: number;
    span?: number;
    kind?: 'room' | 'object';
    floorIdx?: number;
    seq: number;
  } | null>(null);
  cameraAction = $state<{ kind: 'zoomIn' | 'zoomOut' | 'north' | 'home'; seq: number } | null>(null);

  // Renderer live telemetry (never locked to low!)
  rendererStats = $state<RendererStats>({
    quality: 'high',
    dpr: typeof window !== 'undefined' ? Math.min(2, window.devicePixelRatio || 1) : 1,
    drawMs: 0,
    framesRendered: 0,
    gpuRenderer: '',
    active: true,
  });

  // Local instant prefs (synced with ProfileView when connected)
  localQuality = $state<QualityTier>(this.loadLocalPref('fl.quality', 'auto') as QualityTier);
  localLang = $state<string>(this.loadLocalPref('fl.lang', ''));
  localThemeMode = $state<string>(this.loadLocalPref('fl.theme.mode', ''));
  localThemeDark = $state<string>(this.loadLocalPref('fl.theme.dark', ''));
  localThemeLight = $state<string>(this.loadLocalPref('fl.theme.light', ''));
  localMarkerDensity = $state<MarkerDensity>(this.loadLocalPref('fl.markers', 'active') as MarkerDensity);
  localReducedMotion = $state<boolean>(this.loadLocalPref('fl.motion', '') === 'reduced');
  localUiScale = $state<number>(Number(this.loadLocalPref('fl.scale', '1')) || 1);
  localShowQuick = $state<boolean>(this.loadLocalPref('fl.quick', 'on') !== 'off');
  localShowMedia = $state<boolean>(this.loadLocalPref('fl.media', 'on') !== 'off');

  private socket: HubSocket | null = null;
  private toastSeq = 1;
  private actionSeq = 1;
  private fetchedGeometryRev = -1;
  private subscribedAll = false;

  get locale(): Locale {
    const profLang = this.profileField('language');
    return detectLocale(this.localLang || profLang);
  }

  t = (key: string, args?: Record<string, string | number>): string => {
    return tr(this.locale, key, args);
  };

  get canControl(): boolean {
    return this.role === 'controller' || this.role === 'admin';
  }

  get isAdmin(): boolean {
    return this.role === 'admin';
  }

  get activeFloor() {
    if (!this.house || this.house.floors.length === 0) return null;
    const idx = Math.max(0, Math.min(this.activeFloorIdx, this.house.floors.length - 1));
    return this.house.floors[idx] ?? null;
  }

  get selectedObject(): HouseObject | null {
    if (!this.selectedObjectId || !this.house) return null;
    for (const f of this.house.floors) {
      const hit = f.objects.find((o) => o.id === this.selectedObjectId);
      if (hit) return hit;
    }
    return null;
  }

  get selectedRoom(): Room | null {
    if (!this.selectedRoomId || !this.house) return null;
    for (const f of this.house.floors) {
      const hit = f.rooms.find((r) => r.id === this.selectedRoomId);
      if (hit) return hit;
    }
    return null;
  }

  get effectiveQuality(): QualityTier {
    const q = (this.localQuality || this.profileField('quality') || 'auto') as QualityTier;
    return ['auto', 'high', 'medium', 'mobile', 'low'].includes(q) ? q : 'auto';
  }

  get effectiveMarkerDensity(): MarkerDensity {
    const m = (this.localMarkerDensity || this.profileField('marker_density') || 'active') as MarkerDensity;
    return ['all', 'active', 'minimal', 'off'].includes(m) ? m : 'active';
  }

  start(): void {
    this.recomputeTheme();
    this.socket = new HubSocket({
      onOpen: () => {
        this.wsConnected = true;
      },
      onJson: (msg) => this.handleServerJson(msg),
      onBinary: (frame) => this.handleServerBinary(frame),
      onClose: () => {
        this.wsConnected = false;
      },
      onAuthLost: () => {
        this.wsConnected = false;
        if (isIngressContext()) {
          // Avoid reload loops inside HA Companion app
          const key = 'fl.ingress.reload';
          const last = Number(sessionStorage.getItem(key) || '0');
          if (Date.now() - last > 10_000) {
            sessionStorage.setItem(key, String(Date.now()));
            try {
              window.top?.location.reload();
            } catch {
              window.location.reload();
            }
          }
        } else {
          window.location.href = '/pair';
        }
      },
    });
    this.socket.connect();
  }

  destroy(): void {
    this.socket?.destroy();
    this.socket = null;
  }

  private loadLocalPref(key: string, fallback: string): string {
    try {
      return localStorage.getItem(key) ?? fallback;
    } catch {
      return fallback;
    }
  }

  private saveLocalPref(key: string, value: string): void {
    try {
      if (value === '') localStorage.removeItem(key);
      else localStorage.setItem(key, value);
    } catch {
      // ignore
    }
  }

  profileField(key: string): string | undefined {
    const pv = this.profileView;
    if (!pv) return undefined;
    const perHouse = ['default_view', 'location_room', 'hidden_floors', 'hidden_rooms'].includes(key);
    if (perHouse) {
      return pv.own.houses?.[pv.house]?.[key] ?? pv.defaults.houses?.[pv.house]?.[key];
    }
    return pv.own.values?.[key] ?? pv.defaults.values?.[key];
  }

  isFieldLocked(key: string): boolean {
    return this.profileView?.own.locks.includes(key) ?? false;
  }

  recomputeTheme(): void {
    const mode = this.localThemeMode || this.profileField('theme_mode');
    const darkName = this.localThemeDark || this.profileField('theme_dark');
    const lightName = this.localThemeLight || this.profileField('theme_light');
    const isDark = resolveDarkMode(mode, this.themeSpec, this.sun);
    const pal = resolvePalette(this.themeSpec, isDark, darkName, lightName);
    this.palette = pal;
    applyPaletteToDom(pal, this.localUiScale);
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.reducedMotion = String(this.localReducedMotion);
    }
  }

  setLocalDevicePref(patch: {
    quality?: QualityTier;
    language?: string;
    themeMode?: string;
    themeDark?: string;
    themeLight?: string;
    markerDensity?: MarkerDensity;
    reducedMotion?: boolean;
    uiScale?: number;
    showQuick?: boolean;
    showMedia?: boolean;
  }): void {
    if (patch.quality !== undefined) {
      this.localQuality = patch.quality;
      this.saveLocalPref('fl.quality', patch.quality);
    }
    if (patch.language !== undefined) {
      this.localLang = patch.language;
      this.saveLocalPref('fl.lang', patch.language);
    }
    if (patch.themeMode !== undefined) {
      this.localThemeMode = patch.themeMode;
      this.saveLocalPref('fl.theme.mode', patch.themeMode);
    }
    if (patch.themeDark !== undefined) {
      this.localThemeDark = patch.themeDark;
      this.saveLocalPref('fl.theme.dark', patch.themeDark);
    }
    if (patch.themeLight !== undefined) {
      this.localThemeLight = patch.themeLight;
      this.saveLocalPref('fl.theme.light', patch.themeLight);
    }
    if (patch.markerDensity !== undefined) {
      this.localMarkerDensity = patch.markerDensity;
      this.saveLocalPref('fl.markers', patch.markerDensity);
    }
    if (patch.reducedMotion !== undefined) {
      this.localReducedMotion = patch.reducedMotion;
      this.saveLocalPref('fl.motion', patch.reducedMotion ? 'reduced' : 'full');
    }
    if (patch.uiScale !== undefined) {
      this.localUiScale = patch.uiScale;
      this.saveLocalPref('fl.scale', String(patch.uiScale));
    }
    if (patch.showQuick !== undefined) {
      this.localShowQuick = patch.showQuick;
      this.saveLocalPref('fl.quick', patch.showQuick ? 'on' : 'off');
    }
    if (patch.showMedia !== undefined) {
      this.localShowMedia = patch.showMedia;
      this.saveLocalPref('fl.media', patch.showMedia ? 'on' : 'off');
    }
    this.recomputeTheme();
  }

  toast(text: string, tone: ToastItem['tone'] = 'info'): void {
    const id = this.toastSeq++;
    this.toasts = [...this.toasts.slice(-3), { id, text, tone }];
    window.setTimeout(() => {
      this.toasts = this.toasts.filter((t) => t.id !== id);
    }, 3800);
  }

  confirm(state: ConfirmState): void {
    this.confirmDialog = state;
  }

  // -------------------------------------------------------------------------
  // Entity helpers (with optimistic overlay)
  // -------------------------------------------------------------------------

  getEntity(id: string | null | undefined): EntityState | null {
    if (!id) return null;
    const base = this.entities[id];
    const now = Date.now();
    let patched = base ?? null;
    for (const [cmdId, opt] of this.optimistic) {
      if (opt.expiresAt < now) {
        this.optimistic.delete(cmdId);
        continue;
      }
      if (opt.entity === id && patched) {
        patched = {
          ...patched,
          state: opt.state ?? patched.state,
          attributes: { ...patched.attributes, ...opt.setAttrs },
        };
      }
    }
    return patched;
  }

  isEntityOn(id: string | null | undefined): boolean {
    const e = this.getEntity(id);
    if (!e) return false;
    return ['on', 'open', 'opening', 'playing', 'home', 'heat', 'cool', 'auto', 'heat_cool', 'cleaning', 'unlocked'].includes(
      e.state,
    );
  }

  friendlyName(id: string | null | undefined, fallback = ''): string {
    if (!id) return fallback;
    const e = this.getEntity(id);
    const fn = e?.attributes?.friendly_name;
    if (typeof fn === 'string' && fn.trim()) return fn;
    return fallback || id.split('.').slice(1).join('.').replaceAll('_', ' ') || id;
  }

  // -------------------------------------------------------------------------
  // Hub Commands & Requests
  // -------------------------------------------------------------------------

  send(payload: Record<string, unknown>): boolean {
    return this.socket?.sendJson(payload) ?? false;
  }

  callService(
    domain: string,
    service: string,
    target: string,
    data: Record<string, unknown> = {},
    optimistic?: { state?: string | null; set_attrs?: Record<string, unknown> },
  ): number {
    const id = this.nextCmdId++;
    if (optimistic) {
      this.optimistic.set(id, {
        entity: target,
        state: optimistic.state ?? null,
        setAttrs: optimistic.set_attrs ?? {},
        expiresAt: Date.now() + 5000,
      });
      this.entityVersion++;
    }
    this.send({
      type: 'command',
      id,
      domain,
      service,
      target,
      data,
      optimistic: optimistic
        ? { state: optimistic.state ?? null, set_attrs: optimistic.set_attrs ?? {} }
        : null,
    });
    return id;
  }

  toggleEntity(entityId: string): void {
    const domain = entityId.split('.')[0];
    const on = this.isEntityOn(entityId);
    if (domain === 'scene' || domain === 'script') {
      this.callService(domain, 'turn_on', entityId);
      return;
    }
    if (domain === 'button' || domain === 'input_button') {
      this.callService(domain, 'press', entityId);
      return;
    }
    if (domain === 'cover') {
      this.callService('cover', on ? 'close_cover' : 'open_cover', entityId, {}, { state: on ? 'closed' : 'open' });
      return;
    }
    if (domain === 'lock') {
      const action = on ? 'lock' : 'unlock';
      if (action === 'unlock') {
        this.confirm({
          title: this.t('panel.unlock'),
          message: this.t('panel.confirm_unlock', { name: this.friendlyName(entityId) }),
          confirmLabel: this.t('panel.unlock'),
          danger: true,
          onConfirm: () => this.callService('lock', 'unlock', entityId, {}, { state: 'unlocked' }),
        });
      } else {
        this.callService('lock', 'lock', entityId, {}, { state: 'locked' });
      }
      return;
    }
    if (domain === 'vacuum') {
      if (on) {
        this.callService('vacuum', 'return_to_base', entityId, {}, { state: 'returning' });
      } else {
        this.confirm({
          title: this.friendlyName(entityId),
          message: this.t('panel.confirm_vacuum', { name: this.friendlyName(entityId) }),
          confirmLabel: this.t('common.confirm'),
          onConfirm: () => this.callService('vacuum', 'start', entityId, {}, { state: 'cleaning' }),
        });
      }
      return;
    }
    if (domain === 'media_player') {
      this.callService('media_player', 'media_play_pause', entityId);
      return;
    }
    const nextState = on ? 'off' : 'on';
    this.callService(domain, on ? 'turn_off' : 'turn_on', entityId, {}, { state: nextState });
  }

  requestHistory(entities: string[]): void {
    const clean = entities.filter(Boolean);
    if (clean.length > 0) this.send({ type: 'get_history', entities: clean });
  }

  requestArtwork(entity: string): void {
    this.send({ type: 'get_artwork', entity });
  }

  requestCameraSnapshot(entity: string): void {
    this.send({ type: 'get_camera_snapshot', entity });
  }

  requestDeviceControls(entity: string): void {
    this.send({ type: 'get_device_controls', of: entity });
  }

  requestEntityList(): number {
    const req = this.nextReqId++;
    this.send({ type: 'list_entities', req });
    return req;
  }

  subscribeAllEntities(): void {
    if (!this.subscribedAll) {
      this.subscribedAll = true;
      this.send({ type: 'subscribe_all' });
    }
  }

  subscribeEntities(entities: string[]): void {
    if (entities.length > 0) this.send({ type: 'subscribe_entities', entities });
  }

  saveProfile(own: Profile, target: DeviceKey | null = null): void {
    const pv = this.profileView;
    this.send({
      type: 'set_profile',
      target,
      house: pv?.house ?? '',
      own,
      base_rev: pv?.rev ?? 0,
    });
  }

  saveHouseJson(house: House, baseRevision: number): void {
    this.send({
      type: 'save_house_json',
      base_revision: baseRevision,
      house,
    });
  }

  validateHouseDraft(house: House): void {
    this.send({ type: 'validate_house', house });
  }

  uploadAsset(name: string, bytes: Uint8Array): number {
    const req = this.nextReqId++;
    this.socket?.sendBinary(encodePutAssetFrame(req, name, bytes));
    return req;
  }

  uploadBundle(bytes: Uint8Array, withSecrets: boolean, apply: boolean): void {
    this.socket?.sendBinary(encodeImportBundleFrame(bytes, withSecrets, apply));
  }

  selectObject(id: string | null): void {
    this.selectedRoomId = null;
    this.selectedObjectId = id;
    if (id && this.house) {
      for (let i = 0; i < this.house.floors.length; i++) {
        const obj = this.house.floors[i].objects.find((o) => o.id === id);
        if (obj) {
          this.activeFloorIdx = i;
          const elev = this.house.floors[i].elevation;
          let span = Math.max(2.6, Math.hypot(obj.size[0], obj.size[1]) * 2.4);
          const fg = this.geometry?.floors[i];
          const op = fg?.objects.find((o) => o.id === id);
          if (fg && op && op.room_index !== null) {
            const rm = fg.rooms.find((r) => r.index === op.room_index);
            if (rm) {
              const rSpan = Math.hypot(rm.bounds[1][0] - rm.bounds[0][0], rm.bounds[1][1] - rm.bounds[0][1]);
              span = Math.max(span, rSpan * 0.72);
            }
          }
          this.focusTarget = {
            x: obj.pos[0],
            y: obj.pos[1],
            z: elev + obj.pos[2],
            span,
            kind: 'object',
            floorIdx: i,
            seq: this.actionSeq++,
          };
          if (obj.entity) {
            const dom = obj.entity.split('.')[0];
            if (dom === 'media_player') {
              this.requestArtwork(obj.entity);
              this.requestDeviceControls(obj.entity);
            } else if (dom === 'camera') {
              this.requestCameraSnapshot(obj.entity);
            } else if (dom === 'sensor' || dom === 'climate') {
              this.requestHistory([obj.entity]);
            }
          }
          if (obj.station?.shown?.length) {
            this.requestHistory(obj.station.shown);
          }
          break;
        }
      }
    }
  }

  selectRoom(id: string | null): void {
    this.selectedObjectId = null;
    this.selectedRoomId = id;
    if (id && this.geometry) {
      for (let i = 0; i < this.geometry.floors.length; i++) {
        const rm = this.geometry.floors[i].rooms.find((r) => r.id === id);
        if (rm) {
          this.activeFloorIdx = i;
          const rSpan = Math.hypot(rm.bounds[1][0] - rm.bounds[0][0], rm.bounds[1][1] - rm.bounds[0][1]);
          this.focusTarget = {
            x: rm.label[0],
            y: rm.label[1],
            z: this.geometry.floors[i].elevation + 0.85,
            span: Math.max(3.2, rSpan),
            kind: 'room',
            floorIdx: i,
            seq: this.actionSeq++,
          };
          break;
        }
      }
    }
  }

  triggerCamera(kind: 'zoomIn' | 'zoomOut' | 'north' | 'home'): void {
    this.cameraAction = { kind, seq: this.actionSeq++ };
  }

  async fetchGeometry(rev: number): Promise<void> {
    if (this.fetchedGeometryRev === rev && this.geometry) return;
    this.geometryLoading = true;
    try {
      const res = await fetch(buildApiUrl(`api/web/geometry?rev=${rev}`), { cache: 'default' });
      if (res.ok) {
        this.geometry = (await res.json()) as WebGeometry;
        this.fetchedGeometryRev = rev;
      }
    } catch {
      // retry on next rev or reconnect
    } finally {
      this.geometryLoading = false;
    }
  }

  async fetchPreviewGeometry(house: House): Promise<WebGeometry | null> {
    try {
      const res = await fetch(buildApiUrl('api/web/geometry'), {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(house),
      });
      if (res.ok) return (await res.json()) as WebGeometry;
    } catch {
      // ignore
    }
    return null;
  }

  async fetchPresets(): Promise<void> {
    if (this.presets) return;
    try {
      const res = await fetch(buildApiUrl('api/web/presets'));
      if (res.ok) this.presets = (await res.json()) as PresetCatalogue;
    } catch {
      // ignore
    }
  }

  // -------------------------------------------------------------------------
  // Incoming Hub Messages
  // -------------------------------------------------------------------------

  private handleServerJson(msg: Record<string, unknown>): void {
    const type = msg.type as string;
    switch (type) {
      case 'welcome': {
        this.role = (msg.role as Role) ?? 'viewer';
        this.ownDevice = (msg.device as DeviceInfo | null) ?? null;
        if (typeof msg.house_rev === 'number' && msg.house_rev > 0) {
          this.houseRev = msg.house_rev;
          void this.fetchGeometry(msg.house_rev);
        }
        break;
      }
      case 'hub_info': {
        this.hubVersion = String(msg.version ?? '');
        break;
      }
      case 'connection_state': {
        this.haStatus = msg.status as ConnectionStatus;
        break;
      }
      case 'ha_info': {
        this.haInfo = {
          version: String(msg.version ?? ''),
          entity_count: Number(msg.entity_count ?? 0),
        };
        break;
      }
      case 'house': {
        this.houseRev = Number(msg.rev ?? 0);
        this.house = msg.house as House;
        this.findings = (msg.findings as Finding[]) ?? [];
        void this.fetchGeometry(this.houseRev);
        break;
      }
      case 'house_revision': {
        const rev = Number(msg.rev ?? 0);
        if (rev !== this.houseRev) {
          this.send({ type: 'get_house' });
        }
        break;
      }
      case 'snapshot': {
        this.entities = (msg.entities as Record<string, EntityState>) ?? {};
        this.totalEntityCount = Number(msg.total_count ?? Object.keys(this.entities).length);
        this.entityVersion++;
        break;
      }
      case 'entity_delta': {
        const changes = (msg.changes as EntityDiff[]) ?? [];
        if (changes.length === 0) break;
        const next = { ...this.entities };
        for (const ch of changes) {
          if (ch.op === 'add') {
            next[ch.id] = ch.state;
          } else if (ch.op === 'remove') {
            delete next[ch.id];
          } else if (ch.op === 'change') {
            const cur = next[ch.id];
            if (cur) {
              const attrs = { ...cur.attributes, ...ch.set_attrs };
              for (const rem of ch.remove_attrs) delete attrs[rem];
              next[ch.id] = {
                state: ch.state ?? cur.state,
                attributes: attrs,
                last_changed: ch.last_changed ?? cur.last_changed,
                last_updated: ch.last_updated ?? cur.last_updated,
              };
            }
          }
        }
        this.entities = next;
        this.entityVersion++;
        break;
      }
      case 'command_result': {
        const id = Number(msg.id ?? 0);
        this.optimistic.delete(id);
        this.entityVersion++;
        if (msg.ok === false) {
          this.toast(String(msg.message || msg.code || 'Command failed'), 'alert');
        }
        break;
      }
      case 'theme': {
        this.themeSpec = msg.spec as ThemeSpec;
        this.recomputeTheme();
        break;
      }
      case 'sun': {
        this.sun = (msg.sun as SunState | null) ?? null;
        this.recomputeTheme();
        break;
      }
      case 'dashboards': {
        this.dashboards = (msg.dashboards as Dashboards) ?? { servers: [] };
        break;
      }
      case 'alerts': {
        this.alerts = (msg.alerts as Alert[]) ?? [];
        break;
      }
      case 'quick_list': {
        this.quickList = (msg.entities as string[]) ?? [];
        break;
      }
      case 'history': {
        const list = (msg.series as SeriesHistory[]) ?? [];
        const next = { ...this.history };
        for (const s of list) next[s.id] = s;
        this.history = next;
        break;
      }
      case 'device_controls': {
        const of = String(msg.of ?? '');
        const controls = (msg.controls as string[]) ?? [];
        this.deviceControls = { ...this.deviceControls, [of]: controls };
        break;
      }
      case 'entity_list': {
        this.entityList = (msg.entities as EntityInfo[]) ?? [];
        this.entityListSource = (msg.source as 'registry' | 'states') ?? 'states';
        break;
      }
      case 'hub_settings': {
        this.hubSettings = msg.settings as HubSettings;
        break;
      }
      case 'devices': {
        this.pairedDevices = (msg.devices as DeviceInfo[]) ?? [];
        break;
      }
      case 'pair_code': {
        this.pairCode = {
          code: String(msg.code ?? ''),
          role: (msg.role as Role) ?? 'controller',
          expires_ms: Number(msg.expires_ms ?? 0),
          fingerprint: (msg.fingerprint as string | null) ?? null,
        };
        break;
      }
      case 'backups': {
        this.backups = (msg.backups as BackupEntry[]) ?? [];
        break;
      }
      case 'bundle_preview': {
        this.bundlePreview = msg.diff as BundleDiff;
        break;
      }
      case 'bundle_applied': {
        this.bundlePreview = null;
        this.toast(msg.ok ? this.t('common.done') : 'Import failed', msg.ok ? 'ok' : 'alert');
        break;
      }
      case 'ha_login_state': {
        this.haLoginState = msg.status as { state: string; module?: string; code?: string };
        break;
      }
      case 'credentials_result': {
        if (msg.ok) this.toast(this.t('common.done'), 'ok');
        else this.toast(String(msg.error ?? 'Error'), 'alert');
        break;
      }
      case 'profile': {
        if (msg.mine) {
          this.profileView = msg.view as ProfileView;
          this.recomputeTheme();
        }
        break;
      }
      case 'profiles': {
        this.profiles = (msg.profiles as ProfileEntry[]) ?? [];
        break;
      }
      case 'device_do': {
        if (msg.kind === 'reload') {
          window.location.reload();
        } else if (msg.kind === 'identify') {
          this.identifyBanner = true;
          window.setTimeout(() => (this.identifyBanner = false), 5000);
        }
        break;
      }
      case 'save_result': {
        const outcome = msg.outcome as Record<string, unknown>;
        this.lastSaveResult = {
          base_revision: Number(msg.base_revision ?? 0),
          status: String(outcome?.status ?? ''),
          rev: typeof outcome?.rev === 'number' ? outcome.rev : undefined,
          current: typeof outcome?.current === 'number' ? outcome.current : undefined,
          message: typeof outcome?.message === 'string' ? outcome.message : undefined,
        };
        if (this.lastSaveResult.status === 'saved') {
          this.toast(this.t('editor.saved'), 'ok');
        } else if (this.lastSaveResult.status === 'conflict') {
          this.toast(this.t('editor.conflict'), 'warn');
        } else if (this.lastSaveResult.message) {
          this.toast(this.lastSaveResult.message, 'alert');
        }
        break;
      }
      case 'validation': {
        this.liveValidation = {
          findings: (msg.findings as Finding[]) ?? [],
          error: (msg.error as string | null) ?? null,
        };
        break;
      }
      case 'asset_stored': {
        const r = msg.result as Record<string, unknown>;
        this.lastAssetStored = {
          req: Number(msg.req ?? 0),
          ok: Boolean(r?.ok),
          id: typeof r?.id === 'string' ? r.id : undefined,
          px: Array.isArray(r?.px) ? (r.px as [number, number]) : undefined,
          error: r?.error as Notice | undefined,
        };
        break;
      }
      case 'theme_imported': {
        if (msg.ok) this.toast(this.t('common.done'), 'ok');
        else this.toast(String((msg.error as Notice | undefined)?.key ?? 'Theme error'), 'alert');
        break;
      }
      case 'test_announce_result': {
        if (msg.error) this.toast(String(msg.error), 'alert');
        else this.toast(this.t('common.done'), 'ok');
        break;
      }
      case 'refused': {
        this.toast(`Refused: ${String(msg.what ?? '')}`, 'warn');
        break;
      }
      default:
        break;
    }
  }

  private handleServerBinary(frame: BinaryServerFrame): void {
    if (frame.kind === 'artwork') {
      const url = rgbaToDataUrl(frame.rgba, frame.width, frame.height);
      this.artwork = {
        ...this.artwork,
        [frame.entity]: { key: frame.key.toString(), url },
      };
    } else if (frame.kind === 'camera') {
      const url = rgbToDataUrl(frame.rgb, frame.width, frame.height);
      if (url) {
        this.cameraSnaps = {
          ...this.cameraSnaps,
          [frame.entity]: {
            url,
            width: frame.width,
            height: frame.height,
            takenMs: frame.takenMs,
          },
        };
      }
    } else if (frame.kind === 'asset') {
      const url = lumaToDataUrl(frame.luma, frame.width, frame.height);
      if (url) {
        this.assets = {
          ...this.assets,
          [frame.id]: { url, width: frame.width, height: frame.height },
        };
      }
    } else if (frame.kind === 'bundle') {
      const blob = new Blob([new Uint8Array(frame.bytes)], { type: 'application/octet-stream' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = frame.name || 'floorlight-backup.floorlight';
      a.click();
      window.setTimeout(() => URL.revokeObjectURL(url), 10_000);
    }
  }
}

export const store = new FloorlightStore();
