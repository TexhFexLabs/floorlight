import * as THREE from 'three';

const MIN_PITCH = (20 * Math.PI) / 180;
const MAX_PITCH = (88 * Math.PI) / 180;
const MIN_DIST = 2.2;
const MAX_DIST = 65.0;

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

  /** Horizontal screen offset in NDC (-0.3..0.3) so opening the right drawer smoothly centers the house. */
  stageShiftPx = 0;
  goalStageShiftPx = 0;
  viewportW = 1;
  viewportH = 1;
  reducedMotion = false;

  constructor(fov = 38) {
    this.camera = new THREE.PerspectiveCamera(fov, 1, 0.15, 250);
    this.camera.up.set(0, 0, 1);
    this.applyCamera();
  }

  setViewport(w: number, h: number): void {
    this.viewportW = Math.max(1, w);
    this.viewportH = Math.max(1, h);
    this.camera.aspect = this.viewportW / this.viewportH;
    this.applyCamera();
  }

  fitBounds(min: [number, number, number], max: [number, number, number], northDeg = 0): void {
    const cx = (min[0] + max[0]) * 0.5;
    const cy = (min[1] + max[1]) * 0.5;
    const cz = min[2] + (max[2] - min[2]) * 0.28;
    const span = Math.hypot(max[0] - min[0], max[1] - min[1]);
    const aspect = this.viewportW / Math.max(1, this.viewportH);
    // On portrait phones, account for narrower horizontal FOV so the entire home
    // (incl. terrace and side rooms) fits cleanly inside the mobile viewport.
    const portraitBoost = aspect < 0.85 ? Math.min(1.88, 1.08 / Math.max(0.45, aspect)) : 1.0;
    const dist = Math.max(6.2, Math.min(48, span * 1.08 * portraitBoost));

    this.homeTarget.set(cx, cy, cz);
    this.homeYaw = -Math.PI * 0.25 - (northDeg * Math.PI) / 180;
    this.homePitch = ((aspect < 0.85 ? 50 : 46) * Math.PI) / 180;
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

  focusPoint(x: number, y: number, z: number, dist?: number): void {
    this.goalTarget.set(x, y, z);
    if (dist !== undefined) {
      this.goalDist = Math.max(MIN_DIST, Math.min(MAX_DIST, dist));
    } else if (this.goalDist > 12) {
      this.goalDist = 10.5;
    }
  }

  orbit(dxPx: number, dyPx: number): void {
    const speed = 0.0065;
    this.goalYaw -= dxPx * speed;
    this.goalPitch = Math.max(MIN_PITCH, Math.min(MAX_PITCH, this.goalPitch + dyPx * speed));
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

    const moving =
      this.target.distanceToSquared(this.goalTarget) > 1e-5 ||
      Math.abs(this.goalYaw - this.yaw) > 1e-4 ||
      Math.abs(this.goalPitch - this.pitch) > 1e-4 ||
      Math.abs(this.goalDist - this.dist) > 1e-3 ||
      Math.abs(this.goalStageShiftPx - this.stageShiftPx) > 0.3;

    if (!moving) {
      this.target.copy(this.goalTarget);
      this.yaw = this.goalYaw;
      this.pitch = this.goalPitch;
      this.dist = this.goalDist;
      this.stageShiftPx = this.goalStageShiftPx;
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

    if (Math.abs(this.stageShiftPx) > 0.5) {
      this.camera.setViewOffset(
        this.viewportW,
        this.viewportH,
        this.stageShiftPx,
        0,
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
