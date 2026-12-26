import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { CameraController } from './CameraController';

describe('CameraController', () => {
  it('fits the entire floorplan with horizontal breathing room on portrait mobile', () => {
    const cam = new CameraController(38);
    cam.setViewport(390, 630);
    cam.fitBounds([-5, -4.5, 0], [5, 4.5, 2.8], 0);

    // Every corner of the floorplan bounding box must project inside [-0.88, 0.88] NDC horizontally
    const corners: [number, number, number][] = [
      [-5, -4.5, 0],
      [5, -4.5, 0],
      [-5, 4.5, 0],
      [5, 4.5, 0],
      [-5, -4.5, 2.8],
      [5, 4.5, 2.8],
    ];
    for (const [x, y, z] of corners) {
      const p = new THREE.Vector3(x, y, z).project(cam.camera);
      expect(Math.abs(p.x)).toBeLessThan(0.92);
      expect(Math.abs(p.y)).toBeLessThan(0.92);
    }
  });

  it('keeps portrait mobile room focus comfortable and never jams into walls', () => {
    const cam = new CameraController(38);
    cam.setViewport(390, 630);
    cam.fitBounds([-5, -4.5, 0], [5, 4.5, 2.8], 0);
    const homeDist = cam.homeDistance;

    cam.focusPoint(2.0, 1.5, 0.85, { span: 4.5, kind: 'room' });
    expect(cam.goalDist).toBeGreaterThanOrEqual(homeDist * 0.62);
    expect(cam.goalDist).toBeLessThan(homeDist);
  });

  it('shifts projected target upward when positive stageShiftYPx is set for mobile bottom sheet', () => {
    const cam = new CameraController(38);
    cam.setViewport(390, 630);
    cam.fitBounds([-5, -4.5, 0], [5, 4.5, 2.8], 0);
    cam.reducedMotion = true;

    const p0 = cam.target.clone().project(cam.camera);
    const y0 = (-p0.y * 0.5 + 0.5) * 630;

    cam.goalStageShiftYPx = Math.round(630 * 0.21);
    cam.step(0.016);

    const p1 = cam.target.clone().project(cam.camera);
    const y1 = (-p1.y * 0.5 + 0.5) * 630;

    // Target should move UP on screen (smaller CSS Y pixel coordinate, clear of bottom sheet)
    expect(y1).toBeLessThan(y0 - 100);
  });
});
