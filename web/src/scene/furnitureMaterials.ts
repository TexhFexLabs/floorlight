import * as THREE from 'three';
import type { HouseObject, ObjectKind } from '../lib/types';

/**
 * Procedural material finish codes understood by `createFurnitureMaterial` in `shaders.ts`:
 *  0 = smooth matte / painted
 *  1 = warm natural wood grain (walnut / honey oak)
 *  2 = soft woven upholstery / textile / linen / rug
 *  3 = glossy obsidian glass / OLED TV screen
 *  4 = brushed metal / warm brass / stainless / chrome
 *  5 = botanical foliage (organic subtle leaf variation)
 *  6 = satin porcelain ceramic (bath & washbasin)
 */
export type GrainKind = 0 | 1 | 2 | 3 | 4 | 5 | 6;

export interface PartMaterialSpec {
  color: number;
  roughness: number;
  metalness: number;
  grain: GrainKind;
  emissive?: number;
}

// Curated "A + C" (Warm Architectural + Cozy Studio) palette — balanced for dark glass & light themes
const PAL = {
  // Woods (Authentic Smoked Architectural Walnut & Scandinavian Natural Oak — calibrated for warm key light)
  walnutRich: 0x675241,
  walnutDark: 0x4a3b30,
  oakWarm: 0x998066,
  oakHoney: 0xb09679,
  oakDrawer: 0xa3896e,

  // Textiles & Upholstery (Cozy Studio Oatmeal / Sand-Taupe)
  sofaBody: 0x6c6864,
  sofaCushion: 0x948d84,
  bedFrame: 0x695443,
  bedMattress: 0xd0cac0,
  bedPillow: 0xe3dfd6,
  bedDuvet: 0x91897f,
  chairSeat: 0x857e76,
  rugSand: 0x7e766b,

  // Kitchen & Stone
  stoneTop: 0xc2bdb4,
  slateTop: 0x4b5059,
  steelBrushed: 0xa2aab5,
  steelDark: 0x464c56,
  chrome: 0xc6ccd5,

  // Bath Ceramic
  porcelain: 0xd8dbe0,
  porcelainSoft: 0xc8ccd3,

  // Botanical
  terracotta: 0x9e634c,
  foliageDeep: 0x2f6b47,
  foliageFresh: 0x458b5c,

  // Tech, Glass & Metals
  obsidianGlass: 0x1a202b,
  graphiteMetal: 0x3b414c,
  satinTitanium: 0x5c6370,
  brassWarm: 0xb49664,
  bronzeDark: 0x45413e,
  acousticMesh: 0x444a55,
  sensorWhite: 0xc8ccd4,
  emitterOff: 0xb8bec8,
};

const M = {
  walnut: (c = PAL.walnutRich): PartMaterialSpec => ({ color: c, roughness: 0.56, metalness: 0.04, grain: 1 }),
  oak: (c = PAL.oakWarm): PartMaterialSpec => ({ color: c, roughness: 0.54, metalness: 0.04, grain: 1 }),
  fabric: (c = PAL.sofaBody): PartMaterialSpec => ({ color: c, roughness: 0.88, metalness: 0.0, grain: 2 }),
  glass: (c = PAL.obsidianGlass, emissive = 0): PartMaterialSpec => ({
    color: c,
    roughness: 0.14,
    metalness: 0.18,
    grain: 3,
    emissive,
  }),
  metal: (c = PAL.graphiteMetal): PartMaterialSpec => ({ color: c, roughness: 0.34, metalness: 0.72, grain: 4 }),
  brass: (c = PAL.brassWarm): PartMaterialSpec => ({ color: c, roughness: 0.30, metalness: 0.78, grain: 4 }),
  foliage: (c = PAL.foliageDeep): PartMaterialSpec => ({ color: c, roughness: 0.72, metalness: 0.0, grain: 5 }),
  ceramic: (c = PAL.porcelain): PartMaterialSpec => ({ color: c, roughness: 0.24, metalness: 0.06, grain: 6 }),
  matte: (c = PAL.terracotta): PartMaterialSpec => ({ color: c, roughness: 0.76, metalness: 0.02, grain: 0 }),
};

/** Resolve the effective preset ID for an object (from Preset kind, look override, or default look). */
export function resolvePresetId(obj: HouseObject | null): string | null {
  if (!obj) return null;
  if (obj.look) return obj.look;
  const k: ObjectKind = obj.kind;
  if (typeof k === 'object') {
    if ('Preset' in k) return k.Preset;
    if ('Lamp' in k) {
      const l = k.Lamp;
      if (l === 'Pendant') return 'pendant';
      if (l === 'Ceiling') return 'ceiling_dome';
      if (l === 'Spot') return 'spot';
      if (l === 'FloorLamp') return 'floor_lamp_slim';
      if (l === 'TableLamp') return 'table_globe';
      if (l === 'LedStrip') return 'light_strip';
      return 'table_globe';
    }
    if ('Sensor' in k) {
      if (k.Sensor === 'Climate') return 'sensor_temp';
      if (k.Sensor === 'Presence') return 'sensor_motion';
      if (k.Sensor === 'Contact') return 'contact';
      return 'sensor_temp';
    }
    if ('Appliance' in k) return 'appliance';
  }
  if (k === 'Server') return 'server';
  if (k === 'Stairs') return 'stairs';
  if (k === 'Vacuum') return 'vacuum';
  if (k === 'Camera') return 'camera';
  return null;
}

/** Smart fallback heuristic for generic Box / Cylinder furniture based on object id or entity name. */
function inferCategoryFromName(obj: HouseObject): PartMaterialSpec {
  const hint = `${obj.id} ${obj.entity ?? ''}`.toLowerCase();
  if (/sofa|couch|sessel|chair|stuhl|bett|bed|matratz|kissen|teppich|rug/.test(hint)) {
    return M.fabric(PAL.sofaBody);
  }
  if (/pflanz|plant|blume|palme|baum|monstera/.test(hint)) {
    return M.foliage(PAL.foliageDeep);
  }
  if (/tv|fernseh|monitor|display|screen|apple_tv/.test(hint)) {
    return M.glass(PAL.obsidianGlass);
  }
  if (/bad|wanne|tub|wc|toilet|wasch|sink|dusche|shower/.test(hint)) {
    return M.ceramic(PAL.porcelain);
  }
  if (/tisch|table|schrank|wardrobe|kommode|regal|shelf|desk|schreibtisch|kueche|küche|kitchen|sideboard|lowboard/.test(hint)) {
    return M.oak(PAL.oakWarm);
  }
  if (/speaker|homepod|sonos|soundbar|subwoofer|audio/.test(hint)) {
    return M.matte(PAL.acousticMesh);
  }
  if (/kühlschrank|fridge|ofen|oven|waschmasch|washer|dryer|spülmasch|dishwasher/.test(hint)) {
    return M.metal(PAL.steelBrushed);
  }
  if (obj.entity?.startsWith('light.')) {
    return M.metal(PAL.satinTitanium);
  }
  // Wall- or ceiling-mounted generic boxes/cylinders (speakers, hubs, routers, wall fixtures)
  if (obj.pos[2] > 1.1) {
    return M.metal(PAL.satinTitanium);
  }
  // Refined warm architectural walnut-oak fallback for floor-standing custom furniture
  return M.oak(0x887562);
}

/**
 * Computes the curated A + C ("Warm Architectural + Cozy Studio") material for a specific
 * part of a HouseObject. Part indices match `crates/house/src/presets.rs` verbatim.
 */
export function resolvePartMaterial(
  obj: HouseObject | null,
  partIdx: number,
  role: number,
  opts: {
    lightOn?: boolean;
    lightColor?: THREE.Color;
    lightIntensity?: number;
    entityActive?: boolean;
    isLightTheme?: boolean;
  } = {},
): PartMaterialSpec {
  // Emitters (lamp bulbs, strips, lock status, thermostat face)
  if (role === 1) {
    if (opts.lightOn && opts.lightColor) {
      return {
        color: opts.lightColor.getHex(),
        roughness: 0.15,
        metalness: 0.0,
        grain: 0,
        emissive: 0.95 + (opts.lightIntensity ?? 1.0) * 0.75,
      };
    }
    return {
      color: PAL.emitterOff,
      roughness: 0.35,
      metalness: 0.0,
      grain: 6,
      emissive: 0.04,
    };
  }

  if (!obj) return M.walnut();
  const preset = resolvePresetId(obj);

  switch (preset) {
    // --- Living ---
    case 'sofa_2':
    case 'sofa_3':
      if (partIdx >= 1 && partIdx <= 4) return M.walnut(PAL.walnutDark); // legs
      if (partIdx >= 8) return M.fabric(PAL.sofaCushion); // plush seat & back cushions
      return M.fabric(PAL.sofaBody); // upholstered frame & armrests

    case 'sofa_l_left':
    case 'sofa_l_right':
      if (partIdx >= 1 && partIdx <= 4) return M.walnut(PAL.walnutDark);
      if (partIdx >= 7) return M.fabric(PAL.sofaCushion);
      return M.fabric(PAL.sofaBody);

    case 'sofa_u':
      if (partIdx >= 1 && partIdx <= 4) return M.walnut(PAL.walnutDark);
      if (partIdx >= 6) return M.fabric(PAL.sofaCushion);
      return M.fabric(PAL.sofaBody);

    case 'armchair':
      if (partIdx >= 1 && partIdx <= 4) return M.walnut(PAL.walnutDark);
      if (partIdx === 8) return M.fabric(PAL.sofaCushion);
      return M.fabric(PAL.sofaBody);

    case 'coffee_table':
      if (partIdx === 0) return M.oak(PAL.oakHoney); // top slab
      if (partIdx === 1) return M.walnut(PAL.walnutRich); // lower shelf
      return M.metal(PAL.graphiteMetal); // slender legs

    case 'tv_lowboard':
      if (partIdx === 0) return M.walnut(PAL.walnutRich); // corpus
      if (partIdx >= 1 && partIdx <= 3) return M.oak(PAL.oakDrawer); // warm oak fronts
      return M.metal(PAL.graphiteMetal); // legs

    case 'tv':
      if (partIdx === 0) {
        // Glossy OLED panel — soft ambient glow when linked media_player is active!
        return opts.entityActive
          ? M.glass(0x2c5686, 0.72)
          : M.glass(PAL.obsidianGlass, 0.0);
      }
      return M.metal(PAL.graphiteMetal); // rear housing & stand

    case 'rug':
      return M.fabric(PAL.rugSand);

    case 'plant':
      if (partIdx === 0) return M.matte(PAL.terracotta); // warm clay pot
      if (partIdx === 1) return M.foliage(PAL.foliageDeep); // lower foliage
      return M.foliage(PAL.foliageFresh); // upper sunlit crown

    // --- Sleeping ---
    case 'bed_single':
      if (partIdx <= 4) return M.walnut(PAL.bedFrame); // wood frame + legs
      if (partIdx === 5) return M.fabric(PAL.bedMattress); // crisp mattress
      if (partIdx === 6) return M.walnut(PAL.walnutRich); // wooden headboard
      if (partIdx === 7) return M.fabric(PAL.bedPillow); // light pillow
      return M.fabric(PAL.bedDuvet); // cozy duvet

    case 'bed_double':
      if (partIdx <= 4) return M.walnut(PAL.bedFrame);
      if (partIdx === 5) return M.fabric(PAL.bedMattress);
      if (partIdx === 6) return M.walnut(PAL.walnutRich);
      if (partIdx === 7 || partIdx === 8) return M.fabric(PAL.bedPillow);
      return M.fabric(PAL.bedDuvet);

    case 'bed_box':
      if (partIdx >= 1 && partIdx <= 4) return M.walnut(PAL.walnutDark);
      if (partIdx === 0 || partIdx === 7) return M.fabric(PAL.sofaBody); // upholstered box & headboard
      if (partIdx === 5) return M.fabric(PAL.bedMattress);
      if (partIdx === 6) return M.fabric(PAL.bedDuvet);
      return M.fabric(PAL.bedPillow);

    case 'nightstand':
      if (partIdx === 0) return M.walnut(PAL.walnutRich);
      if (partIdx === 1 || partIdx === 2) return M.oak(PAL.oakDrawer);
      return M.metal(PAL.graphiteMetal);

    case 'wardrobe':
      if (partIdx === 0) return M.walnut(PAL.walnutRich);
      if (partIdx === 1) return M.walnut(PAL.walnutDark); // plinth
      if (partIdx === 2 || partIdx === 3) return M.oak(PAL.oakWarm); // doors
      return M.brass(PAL.brassWarm); // brass handles

    // --- Kitchen ---
    case 'kitchen_run':
      if (partIdx === 1) return M.metal(PAL.graphiteMetal); // recessed toe-kick
      if (partIdx === 2) return M.ceramic(PAL.stoneTop); // warm honed stone countertop
      if (partIdx >= 3) return M.oak(PAL.oakWarm); // wooden cabinet fronts
      return M.walnut(PAL.walnutRich);

    case 'kitchen_l':
      if (partIdx === 1) return M.ceramic(PAL.stoneTop); // L countertop
      if (partIdx >= 2) return M.oak(PAL.oakWarm); // cabinet fronts
      return M.walnut(PAL.walnutRich);

    case 'kitchen_island':
      if (partIdx === 1) return M.metal(PAL.graphiteMetal);
      if (partIdx === 2) return M.ceramic(PAL.stoneTop); // island stone slab
      if (partIdx >= 3) return M.oak(PAL.oakHoney);
      return M.walnut(PAL.walnutRich);

    case 'fridge':
      if (partIdx >= 3) return M.metal(PAL.graphiteMetal); // handles
      return M.metal(PAL.steelBrushed);

    case 'hob':
      if (partIdx === 0) return M.glass(PAL.obsidianGlass); // induction glass
      return M.metal(PAL.steelDark); // burner rings

    case 'sink':
      if (partIdx === 5) return M.metal(PAL.chrome); // faucet
      return M.metal(PAL.steelBrushed); // stainless basin

    case 'dining_table':
      if (partIdx === 0) return M.oak(PAL.oakHoney);
      return M.metal(PAL.graphiteMetal);

    case 'dining_table_round':
      if (partIdx === 0) return M.oak(PAL.oakHoney);
      return M.walnut(PAL.walnutDark);

    case 'chair':
      if (partIdx === 0 || partIdx === 5) return M.fabric(PAL.chairSeat);
      return M.walnut(PAL.walnutRich);

    // --- Bath ---
    case 'bathtub':
      return M.ceramic(partIdx === 4 ? PAL.porcelainSoft : PAL.porcelain);

    case 'shower':
      if (partIdx === 0) return M.ceramic(PAL.porcelain); // shower tray
      if (partIdx >= 6) return M.metal(PAL.chrome); // riser pipe & rain head
      return M.metal(PAL.graphiteMetal); // slim glass frame

    case 'toilet':
      return M.ceramic(partIdx === 2 ? 0xe0e3e8 : PAL.porcelain);

    case 'washbasin':
      if (partIdx === 0) return M.walnut(PAL.walnutRich); // vanity corpus
      if (partIdx === 1) return M.oak(PAL.oakWarm); // drawer front
      if (partIdx === 2) return M.ceramic(PAL.porcelain); // ceramic basin
      return M.metal(PAL.chrome); // faucet

    // --- Work ---
    case 'desk':
      if (partIdx === 0) return M.oak(PAL.oakHoney); // desktop
      if (partIdx === 5) return M.walnut(PAL.walnutRich); // drawer unit
      return M.metal(PAL.graphiteMetal); // legs

    case 'office_chair':
      if (partIdx === 2 || partIdx === 4) return M.fabric(PAL.sofaBody);
      return M.metal(PAL.graphiteMetal);

    case 'shelf':
      if (partIdx === 2) return M.walnut(PAL.walnutDark); // back panel
      return M.oak(PAL.oakWarm);

    case 'server':
      if (partIdx >= 2) return M.metal(0x5288b5); // rack blade front accents
      return M.metal(0x2e3440);

    // --- Lamps (Bodies) ---
    case 'pendant':
      if (partIdx === 2) return M.metal(PAL.bronzeDark); // architectural matte dark bronze shade
      return M.metal(PAL.graphiteMetal);

    case 'ceiling_dome':
    case 'ceiling_panel':
    case 'spot':
      return M.metal(PAL.satinTitanium);

    case 'floor_lamp_slim':
    case 'table_globe':
    case 'table_lamp_bloom':
    case 'light_bar':
      return M.brass(PAL.brassWarm);

    // --- Audio ---
    case 'speaker_compact':
    case 'speaker_wide':
      if (partIdx === 1) {
        return opts.entityActive
          ? { color: 0xffe2a8, roughness: 0.2, metalness: 0.1, grain: 0, emissive: 0.95 }
          : M.metal(PAL.steelBrushed);
      }
      return M.fabric(PAL.acousticMesh);

    case 'speaker_tall':
    case 'subwoofer':
      if (partIdx >= 2 || (preset === 'subwoofer' && partIdx === 1)) {
        return M.metal(PAL.graphiteMetal); // drivers
      }
      return M.walnut(PAL.walnutDark);

    case 'soundbar':
    case 'speaker_portable':
      return M.fabric(PAL.acousticMesh);

    // --- Sensors & Devices ---
    case 'sensor_temp':
    case 'sensor_motion':
    case 'contact':
    case 'smoke':
    case 'thermostat':
      return M.ceramic(PAL.sensorWhite);

    case 'blind':
      return partIdx === 0 ? M.metal(PAL.steelBrushed) : M.fabric(PAL.bedMattress);

    case 'garage_door':
      return M.metal(PAL.steelBrushed);

    case 'fan':
      return partIdx >= 2 ? M.oak(PAL.oakWarm) : M.metal(PAL.graphiteMetal);

    case 'lock':
      return M.metal(PAL.steelBrushed);

    case 'appliance':
      return M.ceramic(PAL.porcelainSoft);

    case 'stairs':
      return M.oak(PAL.oakWarm);

    case 'vacuum':
      return opts.entityActive
        ? { color: 0x45b88a, roughness: 0.25, metalness: 0.2, grain: 4, emissive: 0.35 }
        : M.metal(PAL.graphiteMetal);

    case 'camera':
      return M.metal(PAL.sensorWhite);

    default:
      return inferCategoryFromName(obj);
  }
}

/** Whether an object should cast a soft ground contact shadow on its floor slab. */
export function shouldCastContactShadow(obj: HouseObject): boolean {
  if (obj.pos[2] > 0.18) return false; // wall/ceiling mounted (pendants, TVs, sensors)
  const preset = resolvePresetId(obj);
  if (
    preset === 'rug' ||
    preset === 'light_strip' ||
    preset === 'sensor_temp' ||
    preset === 'sensor_motion' ||
    preset === 'contact' ||
    preset === 'smoke' ||
    preset === 'thermostat' ||
    preset === 'lock' ||
    preset === 'hob' ||
    preset === 'sink'
  ) {
    return false;
  }
  const footprint = obj.size[0] * obj.size[1];
  return footprint >= 0.06;
}
