import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import type { HouseObject } from '../lib/types';
import { resolvePartMaterial, shouldCastContactShadow } from './furnitureMaterials';

function mkObj(partial: Partial<HouseObject>): HouseObject {
  return {
    id: 'obj1',
    kind: 'Box',
    pos: [0, 0, 0],
    yaw: 0,
    size: [1, 1, 1],
    ...partial,
  };
}

describe('furnitureMaterials', () => {
  it('assigns terracotta pot and two-tone botanical greens to plants', () => {
    const plant = mkObj({ kind: { Preset: 'plant' }, size: [0.45, 0.45, 1.1] });
    const pot = resolvePartMaterial(plant, 0, 0);
    const lower = resolvePartMaterial(plant, 1, 0);
    const upper = resolvePartMaterial(plant, 2, 0);

    expect(pot.grain).toBe(0);
    expect(lower.grain).toBe(5);
    expect(upper.grain).toBe(5);
    expect(lower.color).not.toBe(upper.color);
    expect(shouldCastContactShadow(plant)).toBe(true);
  });

  it('gives sofas contrasting wood legs, body upholstery, and lighter cushions', () => {
    const sofa = mkObj({ kind: { Preset: 'sofa_3' }, size: [2.3, 0.95, 0.82] });
    const legs = resolvePartMaterial(sofa, 1, 0);
    const frame = resolvePartMaterial(sofa, 0, 0);
    const cushion = resolvePartMaterial(sofa, 9, 0);

    expect(legs.grain).toBe(1);
    expect(frame.grain).toBe(2);
    expect(cushion.grain).toBe(2);
    expect(cushion.color).not.toBe(frame.color);
  });

  it('activates OLED screen glow on active TVs and skips contact shadows on ceiling lamps', () => {
    const tv = mkObj({ kind: { Preset: 'tv' }, pos: [0, 0, 0.5], size: [1.2, 0.08, 0.75] });
    const offScreen = resolvePartMaterial(tv, 0, 0, { entityActive: false });
    const onScreen = resolvePartMaterial(tv, 0, 0, { entityActive: true });

    expect(offScreen.grain).toBe(3);
    expect(offScreen.emissive ?? 0).toBe(0);
    expect(onScreen.emissive ?? 0).toBeGreaterThan(0.5);
    expect(shouldCastContactShadow(tv)).toBe(false);

    const lamp = mkObj({ kind: { Lamp: 'Pendant' }, pos: [0, 0, 1.8], size: [0.4, 0.4, 0.9] });
    const litBulb = resolvePartMaterial(lamp, 3, 1, {
      lightOn: true,
      lightColor: new THREE.Color(1, 0.8, 0.5),
      lightIntensity: 0.9,
    });
    expect(litBulb.emissive).toBeGreaterThan(1.0);
    expect(shouldCastContactShadow(lamp)).toBe(false);
  });
});
