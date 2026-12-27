import * as THREE from 'three';
import type {
  CutawayMode,
  EntityState,
  HeatmapMode,
  House,
  HouseObject,
  QualityTier,
  RendererStats,
  ResolvedQuality,
  ThemePalette,
  WebFloorGeometry,
  WebGeometry,
  WebObjectParts,
} from '../lib/types';
import { CameraController } from './CameraController';
import { resolvePartMaterial, shouldCastContactShadow } from './furnitureMaterials';
import {
  createArchitectureMaterial,
  createContactShadowTexture,
  createCutawayTexture,
  createEdgeMaterial,
  createFurnitureMaterial,
  createGroundGridMaterial,
  createLampHaloTexture,
  MAX_LIGHTS,
  MAX_ROOMS,
  MAX_WALLS,
} from './shaders';

export interface ProjectedLabel {
  id: string;
  kind: 'room' | 'object';
  x: number;
  y: number;
  visible: boolean;
  dist: number;
}

export interface SceneCallbacks {
  onPickObject: (id: string) => void;
  onPickRoom: (id: string) => void;
  onClearSelection: () => void;
  onStats: (stats: RendererStats) => void;
  onProjectOverlays: (labels: ProjectedLabel[], cameraDist: number) => void;
}

interface FloorRuntime {
  group: THREE.Group;
  data: WebFloorGeometry;
  wallMat: THREE.ShaderMaterial;
  floorMat: THREE.ShaderMaterial;
  furnitureMat: THREE.ShaderMaterial;
  contactShadowMat: THREE.MeshBasicMaterial | null;
  edgeMat: THREE.ShaderMaterial;
  haloMat: THREE.ShaderMaterial;
  xrayMat: THREE.ShaderMaterial;
  roofMesh: THREE.Mesh | null;
  xrayLines: THREE.LineSegments | null;
  cutawayTex: THREE.DataTexture;
  cutawayCurrent: Float32Array;
  cutawayGoal: Float32Array;
  partMeshes: THREE.InstancedMesh[];
  partInstances: {
    colorAttr: THREE.InstancedBufferAttribute;
    propsAttr: THREE.InstancedBufferAttribute;
    instanceIdx: number;
    objId: string;
    partIdx: number;
    role: number;
    baseMatrix: THREE.Matrix4;
  }[];
  pickBoxes: { objId: string; box: THREE.Box3 }[];
  leafGroups: {
    pivot: WebFloorGeometry['openings'][number];
    meshes: THREE.Mesh[];
    mat: THREE.MeshStandardMaterial;
    currentOpen: number;
    goalOpen: number;
  }[];
  lampHalos: Map<string, THREE.Sprite>;
}

function kelvinToRgb(kelvin: number): [number, number, number] {
  const t = Math.max(1800, Math.min(7500, kelvin)) / 100;
  let r: number;
  let g: number;
  let b: number;
  if (t <= 66) {
    r = 255;
    g = 99.4708025861 * Math.log(t) - 161.1195681661;
    b = t <= 19 ? 0 : 138.5177312231 * Math.log(t - 10) - 305.0447927307;
  } else {
    r = 329.698727446 * Math.pow(t - 60, -0.1332047592);
    g = 288.1221695283 * Math.pow(t - 60, -0.0755148492);
    b = 255;
  }
  return [
    Math.max(0, Math.min(255, r)) / 255,
    Math.max(0, Math.min(255, g)) / 255,
    Math.max(0, Math.min(255, b)) / 255,
  ];
}

export function resolveQualityTier(pref: QualityTier): ResolvedQuality {
  if (pref !== 'auto') return pref;
  if (typeof window === 'undefined') return 'high';
  const coarse = window.matchMedia?.('(pointer: coarse)').matches ?? false;
  const small = Math.min(window.screen?.width ?? 1200, window.screen?.height ?? 800) <= 520;
  // Desktop (including Mac in HA Companion app) always starts at High; phones start at Mobile.
  return coarse && small ? 'mobile' : 'high';
}

export class SceneEngine {
  private canvas: HTMLCanvasElement;
  private renderer: THREE.WebGLRenderer;
  private scene: THREE.Scene;
  readonly cam: CameraController;
  private cb: SceneCallbacks;

  private qualityPref: QualityTier = 'auto';
  private resolvedQuality: ResolvedQuality = 'high';
  private gpuRenderer = '';
  private paused = false;
  private dirty = true;
  private rafId: number | null = null;
  private lastTs = 0;
  private framesRendered = 0;
  private lastDrawMs = 0;

  private house: House | null = null;
  private geo: WebGeometry | null = null;
  private floorRuntimes: FloorRuntime[] = [];
  private shapeGeometries: THREE.BufferGeometry[] = [];
  private groundGrid: THREE.Mesh;
  private groundMat: THREE.ShaderMaterial;
  private lampHaloTex: THREE.CanvasTexture;
  private contactShadowTex: THREE.CanvasTexture;
  private shadowPlaneGeo: THREE.PlaneGeometry;
  private ambientLight: THREE.AmbientLight;
  private dirLight: THREE.DirectionalLight;
  private rimLight: THREE.DirectionalLight;

  private activeFloorIdx = 0;
  private cutawayMode: CutawayMode = 'auto';
  private heatmapMode: HeatmapMode = 'off';
  private showRoof = false;
  private showXray = false;
  private exploded = false;
  private selectedObjectId: string | null = null;
  private selectedRoomId: string | null = null;
  private palette: ThemePalette | null = null;
  private entities: Record<string, EntityState> = {};
  private offline = false;

  // Pointer gesture tracking
  private pointers = new Map<number, { x: number; y: number }>();
  private downPos = { x: 0, y: 0, time: 0, button: 0 };
  private movedDist = 0;
  private prevPinchDist = 0;
  private prevPinchAngle = 0;
  private prevMid = { x: 0, y: 0 };
  private hadMultiTouch = false;
  private userMovedCamera = false;
  private resizeObserver: ResizeObserver | null = null;
  private raycaster = new THREE.Raycaster();
  private ndc = new THREE.Vector2();

  constructor(canvas: HTMLCanvasElement, cb: SceneCallbacks) {
    this.canvas = canvas;
    this.cb = cb;
    this.cam = new CameraController(38);
    this.scene = new THREE.Scene();

    this.resolvedQuality = resolveQualityTier(this.qualityPref);
    this.renderer = new THREE.WebGLRenderer({
      canvas,
      antialias: this.resolvedQuality !== 'low',
      alpha: false,
      powerPreference: 'high-performance',
      preserveDrawingBuffer: false,
    });
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;
    this.renderer.toneMapping = THREE.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.05;

    try {
      const gl = this.renderer.getContext();
      const dbg = gl.getExtension('WEBGL_debug_renderer_info');
      this.gpuRenderer = dbg
        ? String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) || '')
        : String(gl.getParameter(gl.RENDERER) || '');
    } catch {
      this.gpuRenderer = 'WebGL2';
    }

    this.ambientLight = new THREE.AmbientLight(0xf6f0e8, 0.72);
    this.scene.add(this.ambientLight);
    this.dirLight = new THREE.DirectionalLight(0xfff1dc, 1.05);
    this.dirLight.position.set(12, -16, 22);
    this.scene.add(this.dirLight);
    this.rimLight = new THREE.DirectionalLight(0x7cc8ff, 0.45);
    this.rimLight.position.set(-14, 14, 10);
    this.scene.add(this.rimLight);

    this.lampHaloTex = createLampHaloTexture();
    this.contactShadowTex = createContactShadowTexture();
    this.shadowPlaneGeo = new THREE.PlaneGeometry(1, 1);
    this.groundMat = createGroundGridMaterial();
    this.groundGrid = new THREE.Mesh(new THREE.PlaneGeometry(140, 140), this.groundMat);
    this.groundGrid.position.z = -0.02;
    this.scene.add(this.groundGrid);

    this.applyQuality();
    this.handleResize();
    this.bindInput();

    this.resizeObserver = new ResizeObserver(() => this.handleResize());
    if (canvas.parentElement) this.resizeObserver.observe(canvas.parentElement);
    this.requestRender();
  }

  setPaused(paused: boolean): void {
    this.paused = paused;
    if (paused && this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    } else if (!paused) {
      this.requestRender();
    }
    this.emitStats();
  }

  setQuality(pref: QualityTier): void {
    this.qualityPref = pref;
    this.resolvedQuality = resolveQualityTier(pref);
    this.applyQuality();
    this.requestRender();
  }

  setReducedMotion(reduced: boolean): void {
    this.cam.reducedMotion = reduced;
  }

  setStageShift(pxX: number, pxY = 0): void {
    const changedX = Math.abs(this.cam.goalStageShiftPx - pxX) > 0.5;
    const changedY = Math.abs(this.cam.goalStageShiftYPx - pxY) > 0.5;
    if (changedX || changedY) {
      this.cam.goalStageShiftPx = pxX;
      this.cam.goalStageShiftYPx = pxY;
      this.requestRender();
    }
  }

  resetHomeCamera(): void {
    this.userMovedCamera = false;
    this.cam.resetHome();
    this.requestRender();
  }

  setPalette(p: ThemePalette): void {
    this.palette = p;
    // Slight midnight-slate lift on pure black so the scene has architectural depth
    const bg = p.dark
      ? new THREE.Color(
          Math.max(p.background[0], 0.004),
          Math.max(p.background[1], 0.0055),
          Math.max(p.background[2], 0.009),
        )
      : new THREE.Color(p.background[0], p.background[1], p.background[2]);
    this.renderer.setClearColor(bg, 1);
    this.scene.background = bg;

    const wallCol = new THREE.Color(p.wall[0], p.wall[1], p.wall[2]);
    const floorCol = new THREE.Color(p.floor[0], p.floor[1], p.floor[2]);
    const outCol = new THREE.Color(p.outdoor_floor[0], p.outdoor_floor[1], p.outdoor_floor[2]);
    const rawEdge = new THREE.Color(p.edge[0], p.edge[1], p.edge[2]);
    // For monochrome dark themes (Mono Dark / Obsidian), give edges a crisp architectural
    // ice-blue tint so the neon blueprint look shines with warmth & contrast.
    const isNeutralEdge =
      p.dark &&
      Math.abs(rawEdge.r - rawEdge.g) < 0.05 &&
      Math.abs(rawEdge.g - rawEdge.b) < 0.05;
    const edgeCol = isNeutralEdge ? rawEdge.clone().lerp(new THREE.Color(0x6ec8ff), 0.36) : rawEdge;
    const edgeGlow = p.dark ? Math.max(p.edge_glow, 0.38) : p.edge_glow;

    this.groundMat.uniforms.uColor.value.copy(edgeCol);
    this.groundMat.uniforms.uBgColor.value.copy(bg);
    this.groundMat.uniforms.uDarkMode.value = p.dark ? 1.0 : 0.0;
    this.groundMat.uniforms.uOpacity.value = p.dark ? 0.095 : 0.06;

    for (const fr of this.floorRuntimes) {
      fr.wallMat.uniforms.uBaseColor.value.copy(wallCol);
      fr.wallMat.uniforms.uEdgeColor.value.copy(edgeCol);
      fr.wallMat.uniforms.uEdgeGlow.value = edgeGlow;
      fr.wallMat.uniforms.uDarkMode.value = p.dark ? 1.0 : 0.0;

      fr.floorMat.uniforms.uBaseColor.value.copy(floorCol);
      fr.floorMat.uniforms.uOutdoorColor.value.copy(outCol);
      fr.floorMat.uniforms.uEdgeColor.value.copy(edgeCol);
      fr.floorMat.uniforms.uEdgeGlow.value = edgeGlow;
      fr.floorMat.uniforms.uDarkMode.value = p.dark ? 1.0 : 0.0;

      fr.edgeMat.uniforms.uEdgeColor.value.copy(edgeCol);
      fr.edgeMat.uniforms.uOpacity.value = p.dark ? 0.88 : 0.72;
      fr.haloMat.uniforms.uEdgeColor.value.copy(edgeCol);
      fr.haloMat.uniforms.uOpacity.value = p.dark ? Math.max(0.24, edgeGlow * 0.55) : 0.0;
      fr.xrayMat.uniforms.uEdgeColor.value.copy(edgeCol);

      fr.furnitureMat.uniforms.uEdgeColor.value.copy(edgeCol);
      fr.furnitureMat.uniforms.uDarkMode.value = p.dark ? 1.0 : 0.0;
      if (fr.contactShadowMat) {
        fr.contactShadowMat.opacity = p.dark ? 0.72 : 0.36;
      }
    }
    this.updatePartColors();
    this.requestRender();
  }

  setViewState(opts: {
    activeFloorIdx: number;
    cutawayMode: CutawayMode;
    heatmapMode: HeatmapMode;
    showRoof: boolean;
    showXray: boolean;
    exploded: boolean;
    selectedObjectId: string | null;
    selectedRoomId: string | null;
    offline: boolean;
  }): void {
    this.activeFloorIdx = opts.activeFloorIdx;
    this.cutawayMode = opts.cutawayMode;
    this.heatmapMode = opts.heatmapMode;
    this.showRoof = opts.showRoof;
    this.showXray = opts.showXray;
    this.exploded = opts.exploded;
    this.selectedObjectId = opts.selectedObjectId;
    this.selectedRoomId = opts.selectedRoomId;
    this.offline = opts.offline;

    for (let i = 0; i < this.floorRuntimes.length; i++) {
      const fr = this.floorRuntimes[i];
      const visible = this.exploded || i <= this.activeFloorIdx;
      fr.group.visible = visible;
      fr.group.position.z = this.exploded ? i * 2.2 : 0;
      if (fr.roofMesh) {
        fr.roofMesh.visible = this.showRoof && i === this.floorRuntimes.length - 1;
      }
      if (fr.xrayLines) {
        fr.xrayLines.visible = this.showXray;
      }
      fr.wallMat.uniforms.uOffline.value = this.offline ? 1.0 : 0.0;
      fr.floorMat.uniforms.uOffline.value = this.offline ? 1.0 : 0.0;
      fr.furnitureMat.uniforms.uOffline.value = this.offline ? 1.0 : 0.0;

      const selIdx = this.selectedRoomId
        ? fr.data.rooms.findIndex((r) => r.id === this.selectedRoomId)
        : -1;
      fr.wallMat.uniforms.uSelectedRoom.value = selIdx;
      fr.floorMat.uniforms.uSelectedRoom.value = selIdx;
    }

    this.updateLightsAndHeatmap();
    this.updatePartColors();
    this.requestRender();
  }

  setEntities(entities: Record<string, EntityState>): void {
    this.entities = entities;
    this.updateLightsAndHeatmap();
    this.updatePartColors();
    this.updateOpenings();
    this.requestRender();
  }

  setGeometry(house: House, geo: WebGeometry): void {
    this.house = house;
    this.geo = geo;
    this.clearSceneGeometry();

    // Build shared unit shape geometries
    this.shapeGeometries = geo.shapes.map((s) => {
      const bg = new THREE.BufferGeometry();
      bg.setAttribute('position', new THREE.Float32BufferAttribute(s.positions, 3));
      bg.setAttribute('normal', new THREE.Float32BufferAttribute(s.normals, 3));
      bg.setIndex(s.indices);
      return bg;
    });

    const cx = (geo.bounds.min[0] + geo.bounds.max[0]) * 0.5;
    const cy = (geo.bounds.min[1] + geo.bounds.max[1]) * 0.5;
    const radius = Math.max(16, Math.hypot(geo.bounds.max[0] - geo.bounds.min[0], geo.bounds.max[1] - geo.bounds.min[1]) * 1.4);
    this.groundGrid.position.set(cx, cy, geo.bounds.min[2] - 0.02);
    this.groundMat.uniforms.uCenter.value.set(cx, cy);
    this.groundMat.uniforms.uRadius.value = radius;

    for (const fg of geo.floors) {
      this.floorRuntimes.push(this.buildFloorRuntime(fg));
    }

    this.userMovedCamera = false;
    this.cam.fitBounds(geo.bounds.min, geo.bounds.max, house.north_deg);
    if (this.palette) this.setPalette(this.palette);
    this.updateLightsAndHeatmap();
    this.updatePartColors();
    this.updateOpenings();
    this.requestRender();
  }

  requestRender(): void {
    this.dirty = true;
    if (this.paused || this.rafId !== null) return;
    this.lastTs = performance.now();
    this.rafId = requestAnimationFrame(this.tick);
  }

  destroy(): void {
    this.paused = true;
    if (this.rafId !== null) cancelAnimationFrame(this.rafId);
    this.resizeObserver?.disconnect();
    this.unbindInput();
    this.clearSceneGeometry();
    this.groundGrid.geometry.dispose();
    this.groundMat.dispose();
    this.lampHaloTex.dispose();
    this.contactShadowTex.dispose();
    this.shadowPlaneGeo.dispose();
    this.renderer.dispose();
  }

  // -------------------------------------------------------------------------
  // Scene Construction
  // -------------------------------------------------------------------------

  private buildFloorRuntime(fg: WebFloorGeometry): FloorRuntime {
    const group = new THREE.Group();
    const cutawayTex = createCutawayTexture();
    const cutawayCurrent = new Float32Array(MAX_WALLS).fill(1);
    const cutawayGoal = new Float32Array(MAX_WALLS).fill(1);

    const wallMat = createArchitectureMaterial(true, cutawayTex);
    wallMat.uniforms.uFloorElev.value = fg.elevation;
    wallMat.uniforms.uFloorHeight.value = fg.height;

    const floorMat = createArchitectureMaterial(false, cutawayTex);
    floorMat.uniforms.uFloorElev.value = fg.elevation;
    floorMat.uniforms.uFloorHeight.value = fg.height;

    // Walls mesh
    if (fg.walls.positions.length > 0) {
      const wg = new THREE.BufferGeometry();
      const vCount = fg.walls.positions.length / 3;
      wg.setAttribute('position', new THREE.Float32BufferAttribute(fg.walls.positions, 3));
      wg.setAttribute('normal', new THREE.Float32BufferAttribute(fg.walls.normals, 3));
      wg.setAttribute('aWallIndex', new THREE.Float32BufferAttribute(fg.walls.wall_index.map((v) => (v > MAX_WALLS ? -1 : v)), 1));
      wg.setAttribute('aRoomIndex', new THREE.Float32BufferAttribute(fg.walls.wall_rooms.map((v) => (v > MAX_ROOMS ? -1 : v)), 1));
      wg.setAttribute('aOutdoor', new THREE.Float32BufferAttribute(new Float32Array(vCount), 1));
      wg.setIndex(fg.walls.indices);
      group.add(new THREE.Mesh(wg, wallMat));
    }

    // Floor slab mesh
    if (fg.floor.positions.length > 0) {
      const flg = new THREE.BufferGeometry();
      const vCount = fg.floor.positions.length / 3;
      flg.setAttribute('position', new THREE.Float32BufferAttribute(fg.floor.positions, 3));
      flg.setAttribute('normal', new THREE.Float32BufferAttribute(fg.floor.normals, 3));
      flg.setAttribute('aWallIndex', new THREE.Float32BufferAttribute(new Float32Array(vCount).fill(-1), 1));
      flg.setAttribute('aRoomIndex', new THREE.Float32BufferAttribute(fg.floor.floor_rooms.map((v) => (v > MAX_ROOMS ? -1 : v)), 1));
      flg.setAttribute('aOutdoor', new THREE.Float32BufferAttribute(fg.floor.outdoor, 1));
      flg.setIndex(fg.floor.indices);
      group.add(new THREE.Mesh(flg, floorMat));
    }

    // Optional roof mesh
    let roofMesh: THREE.Mesh | null = null;
    if (fg.roof.positions.length > 0) {
      const rg = new THREE.BufferGeometry();
      const vCount = fg.roof.positions.length / 3;
      rg.setAttribute('position', new THREE.Float32BufferAttribute(fg.roof.positions, 3));
      rg.setAttribute('normal', new THREE.Float32BufferAttribute(fg.roof.normals, 3));
      rg.setAttribute('aWallIndex', new THREE.Float32BufferAttribute(new Float32Array(vCount).fill(-1), 1));
      rg.setAttribute('aRoomIndex', new THREE.Float32BufferAttribute(new Float32Array(vCount).fill(-1), 1));
      rg.setAttribute('aOutdoor', new THREE.Float32BufferAttribute(new Float32Array(vCount), 1));
      rg.setIndex(fg.roof.indices);
      roofMesh = new THREE.Mesh(rg, wallMat);
      roofMesh.visible = false;
      group.add(roofMesh);
    }

    // Merged Neon Feature Edges + Halo + X-Ray
    const edgeMat = createEdgeMaterial(cutawayTex);
    edgeMat.uniforms.uFloorElev.value = fg.elevation;
    edgeMat.uniforms.uFloorHeight.value = fg.height;

    const haloMat = createEdgeMaterial(cutawayTex, { halo: true });
    haloMat.uniforms.uFloorElev.value = fg.elevation;
    haloMat.uniforms.uFloorHeight.value = fg.height;

    const xrayMat = createEdgeMaterial(cutawayTex, { xray: true });
    xrayMat.uniforms.uFloorElev.value = fg.elevation;
    xrayMat.uniforms.uFloorHeight.value = fg.height;

    let xrayLines: THREE.LineSegments | null = null;
    if (fg.edges.positions.length > 0) {
      const segCount = fg.edges.tag.length;
      const tags = new Float32Array(segCount * 2);
      const tags2 = new Float32Array(segCount * 2);
      const kinds = new Float32Array(segCount * 2);
      for (let i = 0; i < segCount; i++) {
        const t1 = fg.edges.tag[i] > MAX_WALLS ? -1 : fg.edges.tag[i];
        const t2 = fg.edges.tag2[i] > MAX_WALLS ? -1 : fg.edges.tag2[i];
        tags[i * 2] = t1;
        tags[i * 2 + 1] = t1;
        tags2[i * 2] = t2;
        tags2[i * 2 + 1] = t2;
        kinds[i * 2] = fg.edges.kind[i];
        kinds[i * 2 + 1] = fg.edges.kind[i];
      }
      const eg = new THREE.BufferGeometry();
      eg.setAttribute('position', new THREE.Float32BufferAttribute(fg.edges.positions, 3));
      eg.setAttribute('aTag', new THREE.Float32BufferAttribute(tags, 1));
      eg.setAttribute('aTag2', new THREE.Float32BufferAttribute(tags2, 1));
      eg.setAttribute('aKind', new THREE.Float32BufferAttribute(kinds, 1));

      group.add(new THREE.LineSegments(eg, edgeMat));
      group.add(new THREE.LineSegments(eg, haloMat));
      xrayLines = new THREE.LineSegments(eg, xrayMat);
      xrayLines.visible = false;
      group.add(xrayLines);
    }

    // Group object parts by shape_id into InstancedMesh batches with per-part architectural materials
    const byShape = new Map<
      number,
      { objId: string; partIdx: number; role: number; roomIdx: number; mat: THREE.Matrix4 }[]
    >();
    const pickBoxes: { objId: string; box: THREE.Box3 }[] = [];

    for (const op of fg.objects) {
      const objBox = new THREE.Box3();
      const unitMin = new THREE.Vector3(-0.5, -0.5, -0.5);
      const unitMax = new THREE.Vector3(0.5, 0.5, 0.5);
      const rIdx = op.room_index ?? -1;
      for (let partIdx = 0; partIdx < op.parts.length; partIdx++) {
        const part = op.parts[partIdx];
        const m = new THREE.Matrix4().fromArray(part.world);
        let bucket = byShape.get(part.shape_id);
        if (!bucket) {
          bucket = [];
          byShape.set(part.shape_id, bucket);
        }
        bucket.push({ objId: op.id, partIdx, role: part.role, roomIdx: rIdx, mat: m });

        const pb = new THREE.Box3(unitMin.clone(), unitMax.clone()).applyMatrix4(m);
        objBox.union(pb);
      }
      if (!objBox.isEmpty()) {
        objBox.expandByScalar(0.12);
        pickBoxes.push({ objId: op.id, box: objBox });
      }
    }

    const furnitureMat = createFurnitureMaterial();
    furnitureMat.uniforms.uFloorElev.value = fg.elevation;

    const partMeshes: THREE.InstancedMesh[] = [];
    const partInstances: FloorRuntime['partInstances'] = [];

    for (const [shapeId, list] of byShape) {
      const baseGeom = this.shapeGeometries[shapeId] ?? this.shapeGeometries[0];
      if (!baseGeom) continue;
      const instGeom = new THREE.BufferGeometry();
      instGeom.setAttribute('position', baseGeom.getAttribute('position'));
      instGeom.setAttribute('normal', baseGeom.getAttribute('normal'));
      instGeom.setIndex(baseGeom.getIndex());

      const colorArr = new Float32Array(list.length * 3);
      const propsArr = new Float32Array(list.length * 4);
      const roomArr = new Float32Array(list.length);
      const colorAttr = new THREE.InstancedBufferAttribute(colorArr, 3);
      const propsAttr = new THREE.InstancedBufferAttribute(propsArr, 4);
      const roomAttr = new THREE.InstancedBufferAttribute(roomArr, 1);
      instGeom.setAttribute('aMatColor', colorAttr);
      instGeom.setAttribute('aMatProps', propsAttr);
      instGeom.setAttribute('aRoomIdx', roomAttr);

      const inst = new THREE.InstancedMesh(instGeom, furnitureMat, list.length);
      inst.instanceMatrix.setUsage(THREE.StaticDrawUsage);
      for (let i = 0; i < list.length; i++) {
        inst.setMatrixAt(i, list[i].mat);
        roomArr[i] = list[i].roomIdx;
        partInstances.push({
          colorAttr,
          propsAttr,
          instanceIdx: i,
          objId: list[i].objId,
          partIdx: list[i].partIdx,
          role: list[i].role,
          baseMatrix: list[i].mat,
        });
      }
      inst.instanceMatrix.needsUpdate = true;
      roomAttr.needsUpdate = true;
      group.add(inst);
      partMeshes.push(inst);
    }

    // Soft ground contact shadows beneath all floor-standing furniture (1 draw call per floor)
    let contactShadowMat: THREE.MeshBasicMaterial | null = null;
    const floorModel = this.house?.floors.find((f) => f.id === fg.id);
    if (floorModel) {
      const shadowObjs = floorModel.objects.filter(shouldCastContactShadow);
      if (shadowObjs.length > 0) {
        contactShadowMat = new THREE.MeshBasicMaterial({
          map: this.contactShadowTex,
          transparent: true,
          opacity: 0.72,
          depthWrite: false,
        });
        const shadowMesh = new THREE.InstancedMesh(
          this.shadowPlaneGeo,
          contactShadowMat,
          shadowObjs.length,
        );
        shadowMesh.renderOrder = 2;
        const sm = new THREE.Matrix4();
        const sq = new THREE.Quaternion();
        const sp = new THREE.Vector3();
        const ss = new THREE.Vector3();
        const zAxis = new THREE.Vector3(0, 0, 1);
        for (let i = 0; i < shadowObjs.length; i++) {
          const obj = shadowObjs[i];
          const pad = 1.24;
          sp.set(obj.pos[0], obj.pos[1], fg.elevation + 0.009);
          sq.setFromAxisAngle(zAxis, (obj.yaw * Math.PI) / 180);
          ss.set(Math.max(0.28, obj.size[0] * pad), Math.max(0.28, obj.size[1] * pad), 1);
          sm.compose(sp, sq, ss);
          shadowMesh.setMatrixAt(i, sm);
        }
        shadowMesh.instanceMatrix.needsUpdate = true;
        group.add(shadowMesh);
      }
    }

    // Opening leaves (crystalline architectural glass; warm amber when open!)
    const leafGroups: FloorRuntime['leafGroups'] = [];
    const cubeGeom = this.shapeGeometries[0];
    if (cubeGeom) {
      for (const piv of fg.openings) {
        const isWin = piv.kind !== 0;
        const leafMat = new THREE.MeshStandardMaterial({
          color: isWin ? 0x6cb8e8 : 0x3b485a,
          emissive: isWin ? 0x163854 : 0x090d14,
          emissiveIntensity: isWin ? 0.45 : 0.15,
          roughness: isWin ? 0.2 : 0.55,
          metalness: isWin ? 0.2 : 0.1,
          transparent: true,
          opacity: isWin ? 0.42 : 0.72,
        });
        const meshes: THREE.Mesh[] = [];
        for (const _lp of piv.leaf_parts) {
          const m = new THREE.Mesh(cubeGeom, leafMat);
          m.matrixAutoUpdate = false;
          group.add(m);
          meshes.push(m);
        }
        const entry = { pivot: piv, meshes, mat: leafMat, currentOpen: 0, goalOpen: 0 };
        this.applyOpeningPose(entry);
        leafGroups.push(entry);
      }
    }

    // Soft additive lamp glow sprites (shown only for active lamps)
    const lampHalos = new Map<string, THREE.Sprite>();
    if (floorModel) {
      for (const obj of floorModel.objects) {
        const isLamp =
          (typeof obj.kind === 'object' && 'Lamp' in obj.kind) ||
          Boolean(obj.entity?.startsWith('light.'));
        if (!isLamp) continue;
        const mat = new THREE.SpriteMaterial({
          map: this.lampHaloTex,
          color: 0xffd59a,
          transparent: true,
          opacity: 0.78,
          blending: THREE.AdditiveBlending,
          depthWrite: false,
        });
        const sp = new THREE.Sprite(mat);
        sp.position.set(obj.pos[0], obj.pos[1], fg.elevation + obj.pos[2] + obj.size[2] * 0.55);
        sp.scale.set(1.25, 1.25, 1);
        sp.visible = false;
        group.add(sp);
        lampHalos.set(obj.id, sp);
      }
    }

    this.scene.add(group);
    return {
      group,
      data: fg,
      wallMat,
      floorMat,
      furnitureMat,
      contactShadowMat,
      edgeMat,
      haloMat,
      xrayMat,
      roofMesh,
      xrayLines,
      cutawayTex,
      cutawayCurrent,
      cutawayGoal,
      partMeshes,
      partInstances,
      pickBoxes,
      leafGroups,
      lampHalos,
    };
  }

  private clearSceneGeometry(): void {
    for (const fr of this.floorRuntimes) {
      this.scene.remove(fr.group);
      fr.group.traverse((obj) => {
        const geom = (obj as THREE.Mesh).geometry;
        if (geom && geom !== this.shadowPlaneGeo && !this.shapeGeometries.includes(geom)) {
          geom.dispose();
        }
      });
      fr.wallMat.dispose();
      fr.floorMat.dispose();
      fr.furnitureMat.dispose();
      fr.contactShadowMat?.dispose();
      fr.edgeMat.dispose();
      fr.haloMat.dispose();
      fr.xrayMat.dispose();
      fr.cutawayTex.dispose();
    }
    this.floorRuntimes = [];
    for (const g of this.shapeGeometries) g.dispose();
    this.shapeGeometries = [];
  }

  // -------------------------------------------------------------------------
  // Live Entity Visuals: Lamps, Heatmaps, Opening Swings, Cutaway
  // -------------------------------------------------------------------------

  private objectById(id: string): HouseObject | null {
    if (!this.house) return null;
    for (const f of this.house.floors) {
      const hit = f.objects.find((o) => o.id === id);
      if (hit) return hit;
    }
    return null;
  }

  private lightColorForObject(obj: HouseObject): { on: boolean; color: THREE.Color; intensity: number } {
    const fallback = new THREE.Color(1.0, 0.84, 0.58);
    if (!obj.entity) return { on: false, color: fallback, intensity: 0 };
    const st = this.entities[obj.entity];
    if (!st) return { on: false, color: fallback, intensity: 0 };
    const on = st.state === 'on' || st.state === 'playing';
    if (!on) return { on: false, color: fallback, intensity: 0 };

    const attrs = st.attributes ?? {};
    let bri = 1.0;
    if (typeof attrs.brightness === 'number') {
      bri = Math.max(0.15, Math.min(1, attrs.brightness / 255));
    }
    const rgb = attrs.rgb_color;
    if (Array.isArray(rgb) && rgb.length >= 3) {
      return {
        on: true,
        color: new THREE.Color(Number(rgb[0]) / 255, Number(rgb[1]) / 255, Number(rgb[2]) / 255),
        intensity: bri,
      };
    }
    const kelvin = attrs.color_temp_kelvin;
    if (typeof kelvin === 'number' && kelvin > 1000) {
      const [r, g, b] = kelvinToRgb(kelvin);
      return { on: true, color: new THREE.Color(r, g, b), intensity: bri };
    }
    return { on: true, color: fallback, intensity: bri };
  }

  private updateLightsAndHeatmap(): void {
    if (!this.house) return;
    for (let fi = 0; fi < this.floorRuntimes.length; fi++) {
      const fr = this.floorRuntimes[fi];
      const floor = this.house.floors[fi];
      if (!floor) continue;

      // Active room-bound lights (shared across walls, floors, AND all furniture!)
      const posArr = fr.wallMat.uniforms.uLightPosRoom.value as THREE.Vector4[];
      const colArr = fr.wallMat.uniforms.uLightColorInt.value as THREE.Vector4[];
      const fPosArr = fr.floorMat.uniforms.uLightPosRoom.value as THREE.Vector4[];
      const fColArr = fr.floorMat.uniforms.uLightColorInt.value as THREE.Vector4[];
      const mPosArr = fr.furnitureMat.uniforms.uLightPosRoom.value as THREE.Vector4[];
      const mColArr = fr.furnitureMat.uniforms.uLightColorInt.value as THREE.Vector4[];
      let count = 0;

      for (const op of fr.data.objects) {
        if (count >= MAX_LIGHTS) break;
        const obj = floor.objects.find((o) => o.id === op.id);
        if (!obj || !obj.entity) continue;
        const isLamp = typeof obj.kind === 'object' && 'Lamp' in obj.kind;
        if (!isLamp && !obj.entity.startsWith('light.')) continue;
        const lc = this.lightColorForObject(obj);
        if (!lc.on) continue;

        const x = obj.pos[0];
        const y = obj.pos[1];
        const z = floor.elevation + obj.pos[2] + obj.size[2] * 0.5;
        const roomIdx = op.room_index ?? -1;
        posArr[count].set(x, y, z, roomIdx);
        colArr[count].set(lc.color.r, lc.color.g, lc.color.b, lc.intensity);
        fPosArr[count].set(x, y, z, roomIdx);
        fColArr[count].set(lc.color.r, lc.color.g, lc.color.b, lc.intensity);
        mPosArr[count].set(x, y, z, roomIdx);
        mColArr[count].set(lc.color.r, lc.color.g, lc.color.b, lc.intensity);
        count++;
      }
      fr.wallMat.uniforms.uLightCount.value = count;
      fr.floorMat.uniforms.uLightCount.value = count;
      fr.furnitureMat.uniforms.uLightCount.value = count;

      // Room heatmap
      const active = this.heatmapMode !== 'off';
      fr.wallMat.uniforms.uHeatActive.value = active ? 1.0 : 0.0;
      fr.floorMat.uniforms.uHeatActive.value = active ? 1.0 : 0.0;
      if (active) {
        const vals = fr.floorMat.uniforms.uRoomHeat.value as Float32Array;
        const wVals = fr.wallMat.uniforms.uRoomHeat.value as Float32Array;
        vals.fill(-1);
        wVals.fill(-1);
        for (let ri = 0; ri < Math.min(floor.rooms.length, MAX_ROOMS); ri++) {
          const rm = floor.rooms[ri];
          let raw: number | null = null;
          let lo = 16;
          let hi = 28;
          if (this.heatmapMode === 'temperature' && rm.climate?.temperature) {
            raw = Number(this.entities[rm.climate.temperature]?.state);
            lo = 16;
            hi = 28;
          } else if (this.heatmapMode === 'humidity' && rm.climate?.humidity) {
            raw = Number(this.entities[rm.climate.humidity]?.state);
            lo = 25;
            hi = 75;
          } else if (this.heatmapMode === 'co2' && rm.climate?.co2) {
            raw = Number(this.entities[rm.climate.co2]?.state);
            lo = 400;
            hi = 1500;
          } else if (this.heatmapMode === 'power' && rm.power) {
            raw = Number(this.entities[rm.power]?.state);
            lo = 0;
            hi = 1000;
          }
          if (raw !== null && Number.isFinite(raw)) {
            const norm = Math.max(0, Math.min(1, (raw - lo) / (hi - lo)));
            vals[ri] = norm;
            wVals[ri] = norm;
          }
        }
      }
    }
  }

  private updatePartColors(): void {
    const p = this.palette;
    const isLightTheme = p?.dark === false;
    const accent = p ? new THREE.Color(p.edge[0], p.edge[1], p.edge[2]) : new THREE.Color(0x78c8ff);
    const tmpCol = new THREE.Color();

    for (const fr of this.floorRuntimes) {
      const touchedAttrs = new Set<THREE.InstancedBufferAttribute>();
      for (const inst of fr.partInstances) {
        const obj = this.objectById(inst.objId);
        const lc = obj ? this.lightColorForObject(obj) : { on: false, color: tmpCol, intensity: 0 };
        const st = obj?.entity ? this.entities[obj.entity]?.state : undefined;
        const entityActive =
          lc.on ||
          st === 'playing' ||
          st === 'cleaning' ||
          st === 'heating' ||
          st === 'cooling' ||
          st === 'open';

        const spec = resolvePartMaterial(obj, inst.partIdx, inst.role, {
          lightOn: lc.on,
          lightColor: lc.color,
          lightIntensity: lc.intensity,
          entityActive,
          isLightTheme,
        });

        tmpCol.setHex(spec.color);
        let emissive = spec.emissive ?? 0;

        if (inst.objId === this.selectedObjectId && inst.role !== 1) {
          tmpCol.lerp(accent, 0.36);
          emissive = Math.max(emissive, 0.16);
        }

        const ci = inst.instanceIdx * 3;
        inst.colorAttr.array[ci] = tmpCol.r;
        inst.colorAttr.array[ci + 1] = tmpCol.g;
        inst.colorAttr.array[ci + 2] = tmpCol.b;

        const pi = inst.instanceIdx * 4;
        inst.propsAttr.array[pi] = spec.roughness;
        inst.propsAttr.array[pi + 1] = spec.metalness;
        inst.propsAttr.array[pi + 2] = spec.grain;
        inst.propsAttr.array[pi + 3] = emissive;

        touchedAttrs.add(inst.colorAttr);
        touchedAttrs.add(inst.propsAttr);
      }
      for (const attr of touchedAttrs) {
        attr.needsUpdate = true;
      }

      // Sync additive 3D lamp halos
      for (const [objId, sprite] of fr.lampHalos) {
        const obj = this.objectById(objId);
        if (!obj) {
          sprite.visible = false;
          continue;
        }
        const lc = this.lightColorForObject(obj);
        sprite.visible = lc.on;
        if (lc.on) {
          sprite.material.color.copy(lc.color);
          sprite.material.opacity = 0.45 + lc.intensity * 0.45;
          const sc = 0.9 + lc.intensity * 0.75;
          sprite.scale.set(sc, sc, 1);
        }
      }
    }
  }

  private updateOpenings(): void {
    for (const fr of this.floorRuntimes) {
      for (const lg of fr.leafGroups) {
        const c1 = lg.pivot.contact ? this.entities[lg.pivot.contact]?.state : undefined;
        const c2 = lg.pivot.contact_right ? this.entities[lg.pivot.contact_right]?.state : undefined;
        const isOpen = (s?: string) => s === 'on' || s === 'open' || s === 'opening';
        const open = isOpen(c1) || isOpen(c2);
        lg.goalOpen = open ? 1.0 : 0.0;
        const isWin = lg.pivot.kind !== 0;
        if (open) {
          lg.mat.color.setHex(0xf5a623);
          lg.mat.emissive.setHex(0x8a4b00);
          lg.mat.emissiveIntensity = 0.65;
          lg.mat.opacity = 0.78;
        } else {
          lg.mat.color.setHex(isWin ? 0x6cb8e8 : 0x3b485a);
          lg.mat.emissive.setHex(isWin ? 0x163854 : 0x090d14);
          lg.mat.emissiveIntensity = isWin ? 0.45 : 0.15;
          lg.mat.opacity = isWin ? 0.42 : 0.72;
        }
      }
    }
  }

  private applyOpeningPose(lg: FloorRuntime['leafGroups'][number]): void {
    const p = lg.pivot;
    const open = lg.currentOpen;
    const hinge = new THREE.Vector3(...p.hinge_pos);
    const axis = new THREE.Vector3(...p.axis);
    const closed = new THREE.Vector3(...p.closed_dir);
    const side = new THREE.Vector3(...p.inward).multiplyScalar(p.swing === 0 ? 1 : -1);

    const makeSashMat = (sash: number): THREE.Matrix4 => {
      const m = new THREE.Matrix4();
      const x = new THREE.Vector3();
      const y = new THREE.Vector3();
      const z = new THREE.Vector3();
      const c = new THREE.Vector3();

      if (p.kind === 0) {
        // Door
        const a = (open * 90 * Math.PI) / 180;
        const d = closed.clone().multiplyScalar(Math.cos(a)).addScaledVector(side, Math.sin(a));
        const n = axis.clone().cross(d);
        x.copy(d).multiplyScalar(p.width);
        y.copy(n).multiplyScalar(0.04);
        z.copy(axis).multiplyScalar(p.height);
        c.copy(hinge).addScaledVector(d, p.width * 0.5).addScaledVector(axis, p.height * 0.5);
      } else if (p.kind === 1) {
        // Single window tilt
        const a = (open * 30 * Math.PI) / 180;
        const up = axis.clone().multiplyScalar(Math.cos(a)).addScaledVector(side, Math.sin(a));
        const n = up.clone().cross(closed);
        x.copy(closed).multiplyScalar(p.width);
        y.copy(n).multiplyScalar(0.06);
        z.copy(up).multiplyScalar(p.height);
        c.copy(hinge).addScaledVector(closed, p.width * 0.5).addScaledVector(up, p.height * 0.5);
      } else if (sash === 0 || sash === 1) {
        // Double window left/right casement
        const a = (open * 90 * Math.PI) / 180;
        const hPos = sash === 0 ? hinge : hinge.clone().addScaledVector(closed, p.width);
        const dirClosed = sash === 0 ? closed : closed.clone().negate();
        const d = dirClosed.clone().multiplyScalar(Math.cos(a)).addScaledVector(side, Math.sin(a));
        const n = axis.clone().cross(d);
        x.copy(d).multiplyScalar(p.width * 0.5);
        y.copy(n).multiplyScalar(0.06);
        z.copy(axis).multiplyScalar(p.height);
        c.copy(hPos).addScaledVector(d, p.width * 0.25).addScaledVector(axis, p.height * 0.5);
      } else {
        // Centre mullion
        const n = axis.clone().cross(closed);
        x.copy(closed).multiplyScalar(p.width);
        y.copy(n).multiplyScalar(0.06);
        z.copy(axis).multiplyScalar(p.height);
        c.copy(hinge).addScaledVector(closed, p.width * 0.5).addScaledVector(axis, p.height * 0.5);
      }
      m.makeBasis(x, y, z);
      m.setPosition(c);
      return m;
    };

    for (let i = 0; i < p.leaf_parts.length; i++) {
      const [sash, localArr] = p.leaf_parts[i];
      const local = new THREE.Matrix4().fromArray(localArr);
      const sashMat = makeSashMat(sash);
      lg.meshes[i].matrix.copy(sashMat).multiply(local);
    }
  }

  private updateCutawayTargets(): void {
    const camPos = this.cam.camera.position;
    const target = this.cam.target;
    const viewDirX = target.x - camPos.x;
    const viewDirY = target.y - camPos.y;
    const viewLen = Math.hypot(viewDirX, viewDirY) || 1;
    const vx = viewDirX / viewLen;
    const vy = viewDirY / viewLen;

    for (const fr of this.floorRuntimes) {
      const nWalls = Math.min(fr.data.wall_centers.length, MAX_WALLS);
      if (this.cutawayMode === 'high') {
        fr.cutawayGoal.fill(1.0);
        continue;
      }
      if (this.cutawayMode === 'low') {
        fr.cutawayGoal.fill(0.0);
        continue;
      }
      // Auto cutaway: drop front-facing chains that sit between camera and house center
      const chainVotes = new Map<number, number>();
      for (let w = 0; w < nWalls; w++) {
        const [wx, wy] = fr.data.wall_centers[w];
        const relX = wx - target.x;
        const relY = wy - target.y;
        // Negative dot means wall is on the camera side of the target
        const towardCam = -(relX * vx + relY * vy);
        const ch = fr.data.wall_chains[w] ?? w;
        const prev = chainVotes.get(ch) ?? -Infinity;
        if (towardCam > prev) chainVotes.set(ch, towardCam);
      }
      for (let w = 0; w < nWalls; w++) {
        const ch = fr.data.wall_chains[w] ?? w;
        const score = chainVotes.get(ch) ?? 0;
        const cur = fr.cutawayGoal[w];
        // Hysteresis prevents flicker near 45 deg orbit angles (ADR 0075)
        if (cur > 0.5 && score > 1.35) fr.cutawayGoal[w] = 0.0;
        else if (cur < 0.5 && score < 0.65) fr.cutawayGoal[w] = 1.0;
      }
    }
  }

  private stepAnimations(dt: number): boolean {
    let anyMoving = this.cam.step(dt);
    this.updateCutawayTargets();
    const k = this.cam.reducedMotion ? 1.0 : 1 - Math.exp(-Math.min(dt, 0.05) * 11);

    for (const fr of this.floorRuntimes) {
      let texDirty = false;
      const data = fr.cutawayTex.image.data as Float32Array;
      const n = Math.min(fr.data.wall_centers.length, MAX_WALLS);
      for (let i = 0; i < n; i++) {
        const diff = fr.cutawayGoal[i] - fr.cutawayCurrent[i];
        if (Math.abs(diff) > 0.004) {
          fr.cutawayCurrent[i] += diff * k;
          data[i * 4] = fr.cutawayCurrent[i];
          texDirty = true;
          anyMoving = true;
        } else if (fr.cutawayCurrent[i] !== fr.cutawayGoal[i]) {
          fr.cutawayCurrent[i] = fr.cutawayGoal[i];
          data[i * 4] = fr.cutawayCurrent[i];
          texDirty = true;
        }
      }
      if (texDirty) fr.cutawayTex.needsUpdate = true;

      for (const lg of fr.leafGroups) {
        const diff = lg.goalOpen - lg.currentOpen;
        if (Math.abs(diff) > 0.004) {
          lg.currentOpen += diff * k;
          this.applyOpeningPose(lg);
          anyMoving = true;
        } else if (lg.currentOpen !== lg.goalOpen) {
          lg.currentOpen = lg.goalOpen;
          this.applyOpeningPose(lg);
        }
      }
    }
    return anyMoving;
  }

  // -------------------------------------------------------------------------
  // Render-on-Demand Loop
  // -------------------------------------------------------------------------

  private tick = (now: number): void => {
    this.rafId = null;
    if (this.paused) return;

    const dt = Math.max(0.001, Math.min(0.05, (now - this.lastTs) / 1000));
    this.lastTs = now;

    const animating = this.stepAnimations(dt);
    if (this.dirty || animating) {
      const t0 = performance.now();
      this.renderer.render(this.scene, this.cam.camera);
      this.lastDrawMs = performance.now() - t0;
      this.framesRendered++;
      this.dirty = false;
      this.projectOverlays();
      this.emitStats();
    }

    if (animating || this.dirty) {
      this.rafId = requestAnimationFrame(this.tick);
    }
  };

  private projectOverlays(): void {
    const fr = this.floorRuntimes[this.activeFloorIdx];
    if (!fr) {
      this.cb.onProjectOverlays([], this.cam.dist);
      return;
    }
    const labels: ProjectedLabel[] = [];
    const w = this.cam.viewportW;
    const h = this.cam.viewportH;
    const v = new THREE.Vector3();
    const zOffset = this.exploded ? this.activeFloorIdx * 2.2 : 0;

    for (const r of fr.data.rooms) {
      v.set(r.label[0], r.label[1], fr.data.elevation + 0.15 + zOffset);
      const dist = v.distanceTo(this.cam.camera.position);
      v.project(this.cam.camera);
      const visible = v.z >= -1 && v.z <= 1;
      labels.push({
        id: r.id,
        kind: 'room',
        x: (v.x * 0.5 + 0.5) * w,
        y: (-v.y * 0.5 + 0.5) * h,
        visible,
        dist,
      });
    }

    const floor = this.house?.floors[this.activeFloorIdx];
    if (floor) {
      for (const obj of floor.objects) {
        if (!obj.entity && !obj.server && !obj.station) continue;
        v.set(obj.pos[0], obj.pos[1], fr.data.elevation + obj.pos[2] + obj.size[2] + 0.25 + zOffset);
        const dist = v.distanceTo(this.cam.camera.position);
        v.project(this.cam.camera);
        const visible = v.z >= -1 && v.z <= 1;
        labels.push({
          id: obj.id,
          kind: 'object',
          x: (v.x * 0.5 + 0.5) * w,
          y: (-v.y * 0.5 + 0.5) * h,
          visible,
          dist,
        });
      }
    }
    this.cb.onProjectOverlays(labels, this.cam.dist);
  }

  private applyQuality(): void {
    const nativeDpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
    const maxDpr =
      this.resolvedQuality === 'high'
        ? 2.0
        : this.resolvedQuality === 'medium'
          ? 1.5
          : this.resolvedQuality === 'mobile'
            ? 1.5
            : 1.0;
    this.renderer.setPixelRatio(Math.min(nativeDpr, maxDpr));
    this.emitStats();
  }

  private emitStats(): void {
    this.cb.onStats({
      quality: this.resolvedQuality,
      dpr: this.renderer.getPixelRatio(),
      drawMs: Math.round(this.lastDrawMs * 100) / 100,
      framesRendered: this.framesRendered,
      gpuRenderer: this.gpuRenderer,
      active: !this.paused,
    });
  }

  private handleResize(): void {
    const parent = this.canvas.parentElement;
    if (!parent) return;
    const w = Math.max(1, parent.clientWidth);
    const h = Math.max(1, parent.clientHeight);
    const sizeChanged = Math.abs(w - this.cam.viewportW) + Math.abs(h - this.cam.viewportH) > 4;
    this.renderer.setSize(w, h, false);
    this.cam.setViewport(w, h);
    // Refit initial view if the mobile/WKWebView viewport settles after geometry arrived
    if (sizeChanged && !this.userMovedCamera && this.geo && this.house) {
      this.cam.fitBounds(this.geo.bounds.min, this.geo.bounds.max, this.house.north_deg);
    }
    this.requestRender();
  }

  // -------------------------------------------------------------------------
  // Pointer / Touch / Wheel Input
  // -------------------------------------------------------------------------

  private bindInput(): void {
    this.canvas.addEventListener('pointerdown', this.onPointerDown);
    this.canvas.addEventListener('pointermove', this.onPointerMove);
    this.canvas.addEventListener('pointerup', this.onPointerUp);
    this.canvas.addEventListener('pointercancel', this.onPointerUp);
    this.canvas.addEventListener('wheel', this.onWheel, { passive: false });
    this.canvas.addEventListener('contextmenu', this.onContextMenu);
  }

  private unbindInput(): void {
    this.canvas.removeEventListener('pointerdown', this.onPointerDown);
    this.canvas.removeEventListener('pointermove', this.onPointerMove);
    this.canvas.removeEventListener('pointerup', this.onPointerUp);
    this.canvas.removeEventListener('pointercancel', this.onPointerUp);
    this.canvas.removeEventListener('wheel', this.onWheel);
    this.canvas.removeEventListener('contextmenu', this.onContextMenu);
  }

  private onContextMenu = (e: MouseEvent): void => {
    e.preventDefault();
  };

  private onPointerDown = (e: PointerEvent): void => {
    try {
      this.canvas.setPointerCapture(e.pointerId);
    } catch {
      // Synthetic or cancelled pointer
    }
    this.pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (this.pointers.size === 1) {
      this.downPos = { x: e.clientX, y: e.clientY, time: performance.now(), button: e.button };
      this.movedDist = 0;
      this.hadMultiTouch = false;
    } else if (this.pointers.size === 2) {
      this.hadMultiTouch = true;
      const [a, b] = Array.from(this.pointers.values());
      this.prevPinchDist = Math.hypot(a.x - b.x, a.y - b.y);
      this.prevPinchAngle = Math.atan2(b.y - a.y, b.x - a.x);
      this.prevMid = { x: (a.x + b.x) * 0.5, y: (a.y + b.y) * 0.5 };
    }
  };

  private onPointerMove = (e: PointerEvent): void => {
    const prev = this.pointers.get(e.pointerId);
    if (!prev) return;
    const dx = e.clientX - prev.x;
    const dy = e.clientY - prev.y;
    this.pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    this.movedDist += Math.hypot(dx, dy);

    if (this.pointers.size === 1) {
      if (this.movedDist > 4) this.userMovedCamera = true;
      if (this.downPos.button === 2 || e.shiftKey) {
        this.cam.pan(dx, dy);
      } else {
        this.cam.orbit(dx, dy);
      }
      this.requestRender();
    } else if (this.pointers.size === 2) {
      this.userMovedCamera = true;
      const [a, b] = Array.from(this.pointers.values());
      const dist = Math.hypot(a.x - b.x, a.y - b.y);
      const angle = Math.atan2(b.y - a.y, b.x - a.x);
      const mid = { x: (a.x + b.x) * 0.5, y: (a.y + b.y) * 0.5 };
      if (this.prevPinchDist > 8 && dist > 8) {
        this.cam.zoom(this.prevPinchDist / dist);
      }
      // Two-finger twist rotation (e.g. one finger up, one finger down -> natural 1:1 yaw twist)
      if (this.prevPinchDist > 24 && dist > 24) {
        let dAngle = angle - this.prevPinchAngle;
        while (dAngle > Math.PI) dAngle -= Math.PI * 2;
        while (dAngle < -Math.PI) dAngle += Math.PI * 2;
        if (Math.abs(dAngle) < 0.8) {
          this.cam.rotateYaw(dAngle);
        }
      }
      this.cam.pan(mid.x - this.prevMid.x, mid.y - this.prevMid.y);
      this.prevPinchDist = dist;
      this.prevPinchAngle = angle;
      this.prevMid = mid;
      this.requestRender();
    }
  };

  private onPointerUp = (e: PointerEvent): void => {
    this.pointers.delete(e.pointerId);
    if (this.pointers.size === 1) {
      // Prevent stray tap or sudden jump when lifting one finger out of a two-finger gesture
      this.movedDist = 999;
    } else if (this.pointers.size === 0 && !this.hadMultiTouch && this.movedDist < 6 && this.downPos.button === 0) {
      this.pickAt(e.clientX, e.clientY);
    }
  };

  private onWheel = (e: WheelEvent): void => {
    e.preventDefault();
    this.userMovedCamera = true;
    if (e.ctrlKey) {
      // macOS trackpad pinch-to-zoom
      this.cam.zoom(1 + e.deltaY * 0.008);
    } else {
      const factor = Math.exp(Math.max(-120, Math.min(120, e.deltaY)) * 0.0014);
      this.cam.zoom(factor);
    }
    this.requestRender();
  };

  private pickAt(clientX: number, clientY: number): void {
    const rect = this.canvas.getBoundingClientRect();
    this.ndc.set(
      ((clientX - rect.left) / rect.width) * 2 - 1,
      -((clientY - rect.top) / rect.height) * 2 + 1,
    );
    this.raycaster.setFromCamera(this.ndc, this.cam.camera);

    const fr = this.floorRuntimes[this.activeFloorIdx];
    if (!fr) return;

    // 1. Check object pick boxes first (closest hit wins)
    let bestObj: string | null = null;
    let bestDist = Infinity;
    const hitPt = new THREE.Vector3();
    for (const pb of fr.pickBoxes) {
      if (this.raycaster.ray.intersectBox(pb.box, hitPt)) {
        const d = hitPt.distanceTo(this.cam.camera.position);
        if (d < bestDist) {
          bestDist = d;
          bestObj = pb.objId;
        }
      }
    }
    if (bestObj) {
      this.cb.onPickObject(bestObj);
      return;
    }

    // 2. Intersect floor plane to pick a room
    const zOffset = this.exploded ? this.activeFloorIdx * 2.2 : 0;
    const plane = new THREE.Plane(new THREE.Vector3(0, 0, 1), -(fr.data.elevation + zOffset));
    if (this.raycaster.ray.intersectPlane(plane, hitPt)) {
      for (const rm of fr.data.rooms) {
        if (pointInPoly(hitPt.x, hitPt.y, rm.polygon)) {
          this.cb.onPickRoom(rm.id);
          return;
        }
      }
    }
    this.cb.onClearSelection();
  }
}

function pointInPoly(px: number, py: number, poly: [number, number][]): boolean {
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    const intersect = yi > py !== yj > py && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi;
    if (intersect) inside = !inside;
  }
  return inside;
}
