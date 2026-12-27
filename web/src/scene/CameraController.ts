import * as THREE from 'three';

const MIN_PITCH = (20 * Math.PI) / 180;
const MAX_PITCH = (88 * Math.PI) / 180;
const MIN_DIST = 2.2;
const MAX_DIST = 90.0;

export class CameraController {
  readonly camera: THREE.PerspectiveCamera;
  target = new THREE.Vector3(0, 0, 0);
  goalTarget = new THREE.Vector3(0, 0, 0);

  yaw = -Math.PI * 0.25;
  goalYaw = -Math.PI * 0.25;
  pitch = (46 * Math.PI) / 180;
  goalPitch = (46 * Math.PI) / 180;
  dist = 16;
  goalDist = 16;

  private homeTarget = new THREE.Vector3(0, 0, 0);
  private homeYaw = -Math.PI * 0.25;
  private homePitch = (46 * Math.PI) / 180;
  private homeDist = 16;

  /** Screen offsets in px so opening desktop right drawer or mobile bottom sheet keeps the target centered. */
  stageShiftPx = 0;
  goalStageShiftPx = 0;
  stageShiftYPx = 0;
  goalStageShiftYPx = 0;
  viewportW = 1;
  viewportH = 1;
  reducedMotion = false;

  constructor(fov = 38) {
    this.camera = new THREE.PerspectiveCamera(fov, 1, 0.15, 320);
    this.camera.up.set(0, 0, 1);
    this.applyCamera();
  }

  get homeDistance(): number {
    return this.homeDist;
  }

  setViewport(w: number, h: number): void {
    this.viewportW = Math.max(1, w);
    this.viewportH = Math.max(1, h);
    this.camera.aspect = this.viewportW / this.viewportH;
    this.applyCamera();
  }

  fitBounds(min: [number, number, number], max: [number, number, number], northDeg = 0): void {
    const dx = Math.max(1.0, max[0] - min[0]);
    const dy = Math.max(1.0, max[1] - min[1]);
    const dz = Math.max(2.4, max[2] - min[2]);
    const cx = (min[0] + max[0]) * 0.5;
    const cy = (min[1] + max[1]) * 0.5;
    const cz = min[2] + dz * 0.28;

    const aspect = this.viewportW / Math.max(1, this.viewportH);
    const isPortrait = aspect < 0.85;
    const yaw = -Math.PI * 0.25 - (northDeg * Math.PI) / 180;
    const pitch = ((isPortrait ? 50 : 46) * Math.PI) / 180;

    // Exact projected bounding extents for this camera orientation & aspect ratio
    const cosY = Math.abs(Math.cos(yaw));
    const sinY = Math.abs(Math.sin(yaw));
    const halfW = 0.5 * (dx * cosY + dy * sinY);
    const halfD = 0.5 * (dx * sinY + dy * cosY);
    const halfH = halfD * Math.sin(pitch) + 0.5 * dz * Math.cos(pitch);
    const frontOffset = halfD * Math.cos(pitch) * 0.65;

    const vTan = Math.tan((this.camera.fov * Math.PI) / 360);
    const hTan = vTan * Math.max(0.35, aspect);
    const padX = isPortrait ? 1.28 : 1.18;
    const padY = isPortrait ? 1.28 : 1.18;

    const distW = (halfW * padX) / hTan + frontOffset;
    const distH = (halfH * padY) / vTan + frontOffset;
    const dist = Math.max(7.0, Math.min(MAX_DIST, Math.max(distW, distH)));

    this.homeTarget.set(cx, cy, cz);
    this.homeYaw = yaw;
    this.homePitch = pitch;
    this.homeDist = dist;

    this.target.copy(this.homeTarget);
    this.goalTarget.copy(this.homeTarget);
    this.yaw = this.goalYaw = this.homeYaw;
    this.pitch = this.goalPitch = this.homePitch;
    this.dist = this.goalDist = this.homeDist;
    this.applyCamera();
  }

  resetHome(): void {
    this.goalTarget.copy(this.homeTarget);
    this.goalYaw = this.homeYaw;
    this.goalPitch = this.homePitch;
    this.goalDist = this.homeDist;
  }

  alignNorth(northDeg = 0): void {
    this.goalYaw = -(northDeg * Math.PI) / 180;
  }

  /**
   * Focuses a room or object while keeping comfortable surrounding context on both
   * desktop landscape and narrow portrait mobile screens (accounting for the bottom sheet).
   */
  focusPoint(
    x: number,
    y: number,
    z: number,
    opts?: { span?: number; kind?: 'room' | 'object'; dist?: number },
  ): void {
    this.goalTarget.set(x, y, z);
    if (opts?.dist !== undefined) {
      this.goalDist = Math.max(MIN_DIST, Math.min(MAX_DIST, opts.dist));
      return;
    }

    const aspect = this.viewportW / Math.max(1, this.viewportH);
    const isPortrait = aspect < 0.85;
    const isMobileSheet = this.viewportW < 900;
    const vTan = Math.tan((this.camera.fov * Math.PI) / 360);
    const hTan = vTan * Math.max(0.35, aspect);

    const span = Math.max(2.6, opts?.span ?? (opts?.kind === 'object' ? 3.2 : 5.0));
    const halfSpan = span * 0.55;
    const pad = isPortrait ? 1.5 : 1.38;
    const visibleHeightFactor = isMobileSheet ? 0.56 : 1.0;

    const distW = (halfSpan * pad) / hTan;
    const distH = (halfSpan * 0.84 * pad) / (vTan * visibleHeightFactor);
    const desired = Math.max(distW, distH);

    // Keep zoom gentle relative to the fitted home overview so mobile never jams into a wall
    const minRatio = isPortrait
      ? opts?.kind === 'object'
        ? 0.56
        : 0.64
      : opts?.kind === 'object'
        ? 0.42
        : 0.50;
    const maxRatio = isPortrait ? 0.88 : 0.82;
    const clamped = Math.max(
      Math.max(MIN_DIST, this.homeDist * minRatio),
      Math.min(MAX_DIST, Math.min(this.homeDist * maxRatio, desired)),
    );

    // Only pull in if currently further out; never yank backwards if user manually zoomed closer
    if (this.goalDist > clamped) {
      this.goalDist = clamped;
    }
  }

  orbit(dxPx: number, dyPx: number): void {
    const speed = 0.0065;
    this.goalYaw -= dxPx * speed;
    this.goalPitch = Math.max(MIN_PITCH, Math.min(MAX_PITCH, this.goalPitch + dyPx * speed));
  }

  /** Rotate azimuth directly (used by two-finger touch twist gestures). */
  rotateYaw(deltaRad: number): void {
    this.goalYaw += deltaRad;
  }

  pan(dxPx: number, dyPx: number): void {
    const scale = (this.dist * 2 * Math.tan((this.camera.fov * Math.PI) / 360)) / this.viewportH;
    const right = new THREE.Vector3(Math.cos(this.yaw), Math.sin(this.yaw), 0);
    const forward = new THREE.Vector3(-Math.sin(this.yaw), Math.cos(this.yaw), 0);
    this.goalTarget.addScaledVector(right, -dxPx * scale);
    this.goalTarget.addScaledVector(forward, dyPx * scale);
  }

  zoom(factor: number): void {
    this.goalDist = Math.max(MIN_DIST, Math.min(MAX_DIST, this.goalDist * factor));
  }

  /** Advances smooth inertia. Returns true while still animating. */
  step(dt: number): boolean {
    const k = this.reducedMotion ? 1.0 : 1 - Math.exp(-Math.min(dt, 0.05) * 14);
    this.target.lerp(this.goalTarget, k);
    this.yaw += (this.goalYaw - this.yaw) * k;
    this.pitch += (this.goalPitch - this.pitch) * k;
    this.dist += (this.goalDist - this.dist) * k;
    this.stageShiftPx += (this.goalStageShiftPx - this.stageShiftPx) * k;
    this.stageShiftYPx += (this.goalStageShiftYPx - this.stageShiftYPx) * k;

    const moving =
      this.target.distanceToSquared(this.goalTarget) > 1e-5 ||
      Math.abs(this.goalYaw - this.yaw) > 1e-4 ||
      Math.abs(this.goalPitch - this.pitch) > 1e-4 ||
      Math.abs(this.goalDist - this.dist) > 1e-3 ||
      Math.abs(this.goalStageShiftPx - this.stageShiftPx) > 0.3 ||
      Math.abs(this.goalStageShiftYPx - this.stageShiftYPx) > 0.3;

    if (!moving) {
      this.target.copy(this.goalTarget);
      this.yaw = this.goalYaw;
      this.pitch = this.goalPitch;
      this.dist = this.goalDist;
      this.stageShiftPx = this.goalStageShiftPx;
      this.stageShiftYPx = this.goalStageShiftYPx;
    }

    this.applyCamera();
    return moving;
  }

  private applyCamera(): void {
    const cosP = Math.cos(this.pitch);
    const sinP = Math.sin(this.pitch);
    const sinY = Math.sin(this.yaw);
    const cosY = Math.cos(this.yaw);

    this.camera.position.set(
      this.target.x + this.dist * cosP * sinY,
      this.target.y - this.dist * cosP * cosY,
      this.target.z + this.dist * sinP,
    );
    this.camera.lookAt(this.target);

    if (Math.abs(this.stageShiftPx) > 0.5 || Math.abs(this.stageShiftYPx) > 0.5) {
      this.camera.setViewOffset(
        this.viewportW,
        this.viewportH,
        this.stageShiftPx,
        this.stageShiftYPx,
        this.viewportW,
        this.viewportH,
      );
    } else {
      this.camera.clearViewOffset();
    }
    this.camera.updateProjectionMatrix();
    this.camera.updateMatrixWorld();
  }
}
