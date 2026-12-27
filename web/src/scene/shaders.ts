import * as THREE from 'three';

export const MAX_LIGHTS = 24;
export const MAX_ROOMS = 48;
export const MAX_WALLS = 256;

export interface ArchUniforms {
  [uniform: string]: THREE.IUniform<unknown>;
  uBaseColor: THREE.IUniform<THREE.Color>;
  uOutdoorColor: THREE.IUniform<THREE.Color>;
  uEdgeColor: THREE.IUniform<THREE.Color>;
  uEdgeGlow: THREE.IUniform<number>;
  uSunDir: THREE.IUniform<THREE.Vector3>;
  uDarkMode: THREE.IUniform<number>;
  uFloorElev: THREE.IUniform<number>;
  uFloorHeight: THREE.IUniform<number>;
  uOffline: THREE.IUniform<number>;
  uCutawayTex: THREE.IUniform<THREE.DataTexture>;
  uLightPosRoom: THREE.IUniform<THREE.Vector4[]>; // xyz = pos, w = roomIndex (-1 = all)
  uLightColorInt: THREE.IUniform<THREE.Vector4[]>; // rgb = color, w = intensity
  uLightCount: THREE.IUniform<number>;
  uHeatActive: THREE.IUniform<number>;
  uRoomHeat: THREE.IUniform<Float32Array>;
  uSelectedRoom: THREE.IUniform<number>;
}

export function createCutawayTexture(): THREE.DataTexture {
  const data = new Float32Array(MAX_WALLS * 4);
  for (let i = 0; i < MAX_WALLS; i++) {
    data[i * 4] = 1.0;
    data[i * 4 + 3] = 1.0;
  }
  const tex = new THREE.DataTexture(data, MAX_WALLS, 1, THREE.RGBAFormat, THREE.FloatType);
  tex.minFilter = THREE.NearestFilter;
  tex.magFilter = THREE.NearestFilter;
  tex.needsUpdate = true;
  return tex;
}

export function createArchitectureMaterial(
  isWall: boolean,
  cutawayTex: THREE.DataTexture,
): THREE.ShaderMaterial {
  const lightPosRoom: THREE.Vector4[] = [];
  const lightColorInt: THREE.Vector4[] = [];
  for (let i = 0; i < MAX_LIGHTS; i++) {
    lightPosRoom.push(new THREE.Vector4(0, 0, 0, -1));
    lightColorInt.push(new THREE.Vector4(1, 0.82, 0.52, 0));
  }

  const uniforms: ArchUniforms = {
    uBaseColor: { value: new THREE.Color(0x1a1c22) },
    uOutdoorColor: { value: new THREE.Color(0x1b241d) },
    uEdgeColor: { value: new THREE.Color(0x78c8ff) },
    uEdgeGlow: { value: 0.45 },
    uSunDir: { value: new THREE.Vector3(0.45, -0.55, 0.72).normalize() },
    uDarkMode: { value: 1.0 },
    uFloorElev: { value: 0.0 },
    uFloorHeight: { value: 2.6 },
    uOffline: { value: 0.0 },
    uCutawayTex: { value: cutawayTex },
    uLightPosRoom: { value: lightPosRoom },
    uLightColorInt: { value: lightColorInt },
    uLightCount: { value: 0 },
    uHeatActive: { value: 0.0 },
    uRoomHeat: { value: new Float32Array(MAX_ROOMS).fill(-1) },
    uSelectedRoom: { value: -1 },
  };

  return new THREE.ShaderMaterial({
    uniforms,
    defines: {
      IS_WALL: isWall ? 1 : 0,
      MAX_LIGHTS,
      MAX_ROOMS,
      MAX_WALLS,
    },
    vertexShader: /* glsl */ `
      attribute float aWallIndex;
      attribute float aRoomIndex;
      attribute float aOutdoor;

      uniform float uFloorElev;
      uniform float uFloorHeight;
      uniform sampler2D uCutawayTex;

      varying vec3 vWorldPos;
      varying vec3 vNormal;
      varying float vRoom;
      varying float vOutdoor;
      varying float vLocalZ;

      float getCutaway(float wallIdx) {
        if (wallIdx < 0.0 || wallIdx >= float(MAX_WALLS)) return 1.0;
        return texture2D(uCutawayTex, vec2((wallIdx + 0.5) / float(MAX_WALLS), 0.5)).r;
      }

      void main() {
        vec3 pos = position;
        float cut = 1.0;
        #if IS_WALL
          cut = getCutaway(aWallIndex);
          float lowH = 0.24;
          float maxZ = uFloorElev + mix(lowH, uFloorHeight, cut);
          if (pos.z > maxZ) {
            pos.z = maxZ;
          }
        #endif
        vLocalZ = max(0.0, pos.z - uFloorElev);
        vRoom = aRoomIndex;
        vOutdoor = aOutdoor;
        vec4 wp = modelMatrix * vec4(pos, 1.0);
        vWorldPos = wp.xyz;
        vNormal = normalize(mat3(modelMatrix) * normal);
        gl_Position = projectionMatrix * viewMatrix * wp;
      }
    `,
    fragmentShader: /* glsl */ `
      precision highp float;

      uniform vec3 uBaseColor;
      uniform vec3 uOutdoorColor;
      uniform vec3 uEdgeColor;
      uniform float uEdgeGlow;
      uniform vec3 uSunDir;
      uniform float uDarkMode;
      uniform float uFloorHeight;
      uniform float uOffline;
      uniform vec4 uLightPosRoom[MAX_LIGHTS];
      uniform vec4 uLightColorInt[MAX_LIGHTS];
      uniform int uLightCount;
      uniform float uHeatActive;
      uniform float uRoomHeat[MAX_ROOMS];
      uniform float uSelectedRoom;

      varying vec3 vWorldPos;
      varying vec3 vNormal;
      varying float vRoom;
      varying float vOutdoor;
      varying float vLocalZ;

      vec3 heatRamp(float t) {
        vec3 cold = vec3(0.18, 0.52, 0.92);
        vec3 mid = vec3(0.24, 0.78, 0.52);
        vec3 warm = vec3(0.95, 0.65, 0.22);
        vec3 hot = vec3(0.94, 0.30, 0.26);
        if (t < 0.35) return mix(cold, mid, t / 0.35);
        if (t < 0.7) return mix(mid, warm, (t - 0.35) / 0.35);
        return mix(warm, hot, clamp((t - 0.7) / 0.3, 0.0, 1.0));
      }

      void main() {
        vec3 n = normalize(vNormal);
        vec3 viewDir = normalize(cameraPosition - vWorldPos);
        float isOutdoor = step(0.5, vOutdoor);

        // ADR 0077 Dark Architectural Glass toning: turn chalk-white walls into rich dark
        // slate glass in dark neon themes so luminous edges and warm light pools shine.
        vec3 base = mix(uBaseColor, uOutdoorColor, isOutdoor);
        #if IS_WALL
          if (uDarkMode > 0.5) {
            float glassFactor = mix(0.66, 0.84, clamp(uEdgeGlow * 1.4, 0.0, 1.0));
            vec3 darkGlass = vec3(0.052, 0.062, 0.084);
            base = mix(base, darkGlass, glassFactor);
          }
        #else
          if (uDarkMode > 0.5) {
            // Subtle warm architectural dark slate/parquet interior floor vs timber terrace deck
            float board = smoothstep(0.93, 0.99, fract(vWorldPos.x * 3.2));
            float subtleTile = smoothstep(0.95, 0.99, fract(vWorldPos.y * 1.4));
            vec3 warmFloor = max(base, vec3(0.048, 0.050, 0.058)) + vec3(0.008, 0.006, 0.003);
            warmFloor *= (1.0 - 0.06 * board - 0.03 * subtleTile);
            float plank = smoothstep(0.92, 0.98, fract(vWorldPos.x * 4.5));
            vec3 deck = max(uOutdoorColor, vec3(0.050, 0.058, 0.050)) * (1.0 - 0.14 * plank);
            base = mix(warmFloor, deck, isOutdoor);
          }
        #endif

        // Sculpted 3-point architectural lighting (warm key + cool sky fill + floor AO)
        float sunDot = max(dot(n, normalize(uSunDir)), 0.0);
        float backDot = max(dot(n, normalize(vec3(-0.6, 0.7, 0.4))), 0.0);
        float hemi = 0.5 + 0.5 * n.z;

        vec3 ambient = mix(vec3(0.68), vec3(0.46, 0.48, 0.55), uDarkMode);
        vec3 warmKey = mix(vec3(0.32), vec3(0.48, 0.42, 0.36), uDarkMode) * sunDot;
        vec3 coolFill = mix(vec3(0.06), vec3(0.14, 0.20, 0.28), uDarkMode) * backDot;
        vec3 col = base * (ambient + warmKey + coolFill + 0.14 * hemi);

        #if IS_WALL
          // Subtle floor-crease Ambient Occlusion & gentle top sheen on walls
          float hFrac = clamp(vLocalZ / max(uFloorHeight, 0.5), 0.0, 1.0);
          float floorAO = mix(0.64, 1.0, smoothstep(0.0, 0.22, hFrac));
          float topCap = step(0.85, n.z);
          col *= floorAO;
          col += uEdgeColor * (topCap * 0.065 * uDarkMode);

          // Subtle warm interior bounce so unlit rooms still feel inviting, not cold
          if (vRoom >= 0.0 && uDarkMode > 0.5) {
            col += vec3(0.016, 0.012, 0.009) * (1.0 - hFrac * 0.5);
          }
        #endif

        // Glass architectural Fresnel rim in dark mode
        float rim = pow(1.0 - max(dot(n, viewDir), 0.0), 2.8);
        vec3 rimHue = mix(uEdgeColor, vec3(0.45, 0.80, 1.0), 0.38);
        col += rimHue * (rim * (0.09 + 0.14 * uEdgeGlow) * uDarkMode);

        // Room-bound live lamp light pools (ADR 0052) — warm, rich, inviting glow
        for (int i = 0; i < MAX_LIGHTS; i++) {
          if (i >= uLightCount) break;
          vec4 lp = uLightPosRoom[i];
          vec4 lc = uLightColorInt[i];
          if (lc.w <= 0.001) continue;
          if (lp.w >= 0.0 && vRoom >= 0.0 && abs(lp.w - vRoom) > 0.5) continue;
          vec3 toL = lp.xyz - vWorldPos;
          float dist = length(toL);
          float atten = 1.0 / (1.0 + 0.14 * dist * dist);
          float ndl = max(dot(n, normalize(toL)), 0.24);
          col += lc.rgb * (lc.w * atten * ndl * mix(0.48, 1.22, uDarkMode));
        }

        // Keep room selection & heatmap strictly on floor slabs so tall walls & wall top caps
        // stay crisp dark architectural glass without cross-wall room-index interpolation artifacts.
        #if !IS_WALL
          // Room selection soft accent highlight
          if (uSelectedRoom >= 0.0 && abs(vRoom - uSelectedRoom) < 0.5) {
            col = mix(col, rimHue, 0.16);
          }

          // Heatmap overlay with crisp subtle diagonal hatching on floor slabs
          if (uHeatActive > 0.5 && vRoom >= 0.0 && vRoom < float(MAX_ROOMS)) {
            int rIdx = int(vRoom + 0.5);
            float hv = uRoomHeat[rIdx];
            if (hv >= 0.0) {
              vec3 hc = heatRamp(clamp(hv, 0.0, 1.0));
              float hatch = step(0.88, fract((vWorldPos.x + vWorldPos.y) * 3.0));
              col = mix(col, hc, 0.42 + 0.08 * hatch);
            }
          }
        #endif

        // Gentle desaturation when offline
        if (uOffline > 0.01) {
          float lum = dot(col, vec3(0.2126, 0.7152, 0.0722));
          col = mix(col, vec3(lum), uOffline * 0.55);
        }

        gl_FragColor = vec4(col, 1.0);
      }
    `,
    side: THREE.DoubleSide,
  });
}

export function createEdgeMaterial(
  cutawayTex: THREE.DataTexture,
  options: { xray?: boolean; halo?: boolean } = {},
): THREE.ShaderMaterial {
  return new THREE.ShaderMaterial({
    uniforms: {
      uEdgeColor: { value: new THREE.Color(0x88d4ff) },
      uOpacity: { value: options.xray ? 0.20 : options.halo ? 0.38 : 0.92 },
      uFloorElev: { value: 0.0 },
      uFloorHeight: { value: 2.6 },
      uCutawayTex: { value: cutawayTex },
    },
    vertexShader: /* glsl */ `
      attribute float aTag;
      attribute float aTag2;
      attribute float aKind;

      uniform float uFloorElev;
      uniform float uFloorHeight;
      uniform sampler2D uCutawayTex;

      varying float vKind;

      float getCutaway(float wallIdx) {
        if (wallIdx < 0.0 || wallIdx >= float(${MAX_WALLS})) return 1.0;
        return texture2D(uCutawayTex, vec2((wallIdx + 0.5) / float(${MAX_WALLS}), 0.5)).r;
      }

      void main() {
        vec3 pos = position;
        vKind = aKind;
        if (aKind < 0.5) {
          float c1 = getCutaway(aTag);
          float c2 = getCutaway(aTag2);
          float cut = max(c1, c2);
          float maxZ = uFloorElev + mix(0.24, uFloorHeight, cut);
          if (pos.z > maxZ) {
            pos.z = maxZ;
          }
        }
        vec4 mv = modelViewMatrix * vec4(pos, 1.0);
        mv.z += 0.004;
        gl_Position = projectionMatrix * mv;
      }
    `,
    fragmentShader: /* glsl */ `
      precision highp float;
      uniform vec3 uEdgeColor;
      uniform float uOpacity;
      varying float vKind;

      void main() {
        // Door swings (kind == 2) are delicate architectural ink
        float alpha = uOpacity * (vKind > 1.5 && vKind < 2.5 ? 0.32 : 1.0);
        gl_FragColor = vec4(uEdgeColor, alpha);
      }
    `,
    transparent: true,
    depthTest: !options.xray,
    depthWrite: false,
    blending: options.halo ? THREE.AdditiveBlending : THREE.NormalBlending,
  });
}

export function createGroundGridMaterial(): THREE.ShaderMaterial {
  return new THREE.ShaderMaterial({
    uniforms: {
      uColor: { value: new THREE.Color(0x78c8ff) },
      uBgColor: { value: new THREE.Color(0x05070c) },
      uDarkMode: { value: 1.0 },
      uOpacity: { value: 0.085 },
      uCenter: { value: new THREE.Vector2(0, 0) },
      uRadius: { value: 22.0 },
    },
    vertexShader: /* glsl */ `
      varying vec2 vWorldXY;
      void main() {
        vec4 wp = modelMatrix * vec4(position, 1.0);
        vWorldXY = wp.xy;
        gl_Position = projectionMatrix * viewMatrix * wp;
      }
    `,
    fragmentShader: /* glsl */ `
      precision highp float;
      uniform vec3 uColor;
      uniform vec3 uBgColor;
      uniform float uDarkMode;
      uniform float uOpacity;
      uniform vec2 uCenter;
      uniform float uRadius;
      varying vec2 vWorldXY;

      void main() {
        vec2 coord = vWorldXY;
        vec2 grid1 = abs(fract(coord - 0.5) - 0.5) / fwidth(coord);
        float line1 = 1.0 - min(min(grid1.x, grid1.y), 1.0);

        vec2 coord5 = vWorldXY * 0.2;
        vec2 grid5 = abs(fract(coord5 - 0.5) - 0.5) / fwidth(coord5);
        float line5 = 1.0 - min(min(grid5.x, grid5.y), 1.0);

        float dist = length(vWorldXY - uCenter);
        float fade = smoothstep(uRadius, uRadius * 0.16, dist);

        // Soft midnight architectural atmosphere glow under the house in dark mode
        float aura = smoothstep(uRadius * 0.85, 0.0, dist) * 0.24 * uDarkMode;
        vec3 auraCol = mix(uBgColor, vec3(0.06, 0.10, 0.17), 0.75);

        float gridA = (line1 * 0.75 + line5 * 0.55) * fade * uOpacity;
        vec3 col = mix(auraCol, uColor, clamp(gridA * 4.5, 0.0, 1.0));
        float outA = max(aura, gridA);
        if (outA < 0.003) discard;
        gl_FragColor = vec4(col, outA);
      }
    `,
    transparent: true,
    depthWrite: false,
  });
}

/** Soft radial additive glow texture for active lamps. */
export function createLampHaloTexture(): THREE.CanvasTexture {
  const size = 64;
  const c = document.createElement('canvas');
  c.width = size;
  c.height = size;
  const ctx = c.getContext('2d');
  if (ctx) {
    const g = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2);
    g.addColorStop(0.0, 'rgba(255, 240, 200, 0.95)');
    g.addColorStop(0.3, 'rgba(255, 210, 140, 0.42)');
    g.addColorStop(0.7, 'rgba(255, 185, 95, 0.08)');
    g.addColorStop(1.0, 'rgba(255, 185, 95, 0.0)');
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, size, size);
  }
  const tex = new THREE.CanvasTexture(c);
  tex.needsUpdate = true;
  return tex;
}

/**
 * Soft rounded-rectangle Ambient Occlusion contact shadow texture placed beneath
 * floor-standing furniture (1 draw call per floor, zero shadow-map passes).
 */
export function createContactShadowTexture(): THREE.CanvasTexture {
  const size = 64;
  const c = document.createElement('canvas');
  c.width = size;
  c.height = size;
  const ctx = c.getContext('2d');
  if (ctx) {
    const img = ctx.createImageData(size, size);
    const d = img.data;
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        // Normalized [-1, 1] coords with rounded-box distance field
        const nx = (x / (size - 1)) * 2 - 1;
        const ny = (y / (size - 1)) * 2 - 1;
        const qx = Math.max(0, Math.abs(nx) - 0.48);
        const qy = Math.max(0, Math.abs(ny) - 0.48);
        const dist = Math.hypot(qx, qy) / 0.52;
        const falloff = Math.max(0, 1 - dist);
        const alpha = Math.pow(falloff, 2.0) * 0.72;
        const idx = (y * size + x) * 4;
        d[idx] = 0;
        d[idx + 1] = 2;
        d[idx + 2] = 6;
        d[idx + 3] = Math.round(alpha * 255);
      }
    }
    ctx.putImageData(img, 0, 0);
  }
  const tex = new THREE.CanvasTexture(c);
  tex.needsUpdate = true;
  return tex;
}

/**
 * Custom procedural architectural furniture shader (Style A + C: Warm Architectural + Cozy Studio).
 * Supports per-instance albedo, roughness, metalness, procedural grain (wood, woven fabric,
 * obsidian glass, brushed metal, botanical foliage, satin ceramic), emissive live states,
 * vertical floor-crease AO, and full 24-light room-bound live lamp illumination.
 */
export function createFurnitureMaterial(): THREE.ShaderMaterial {
  const lightPosRoom: THREE.Vector4[] = [];
  const lightColorInt: THREE.Vector4[] = [];
  for (let i = 0; i < MAX_LIGHTS; i++) {
    lightPosRoom.push(new THREE.Vector4(0, 0, 0, -1));
    lightColorInt.push(new THREE.Vector4(1, 0.82, 0.52, 0));
  }

  return new THREE.ShaderMaterial({
    uniforms: {
      uSunDir: { value: new THREE.Vector3(0.45, -0.55, 0.72).normalize() },
      uEdgeColor: { value: new THREE.Color(0x78c8ff) },
      uDarkMode: { value: 1.0 },
      uFloorElev: { value: 0.0 },
      uOffline: { value: 0.0 },
      uLightPosRoom: { value: lightPosRoom },
      uLightColorInt: { value: lightColorInt },
      uLightCount: { value: 0 },
    },
    defines: {
      MAX_LIGHTS,
    },
    vertexShader: /* glsl */ `
      attribute vec3 aMatColor;
      attribute vec4 aMatProps; // x=roughness, y=metalness, z=grainKind, w=emissive
      attribute float aRoomIdx;

      varying vec3 vWorldPos;
      varying vec3 vLocalPos;
      varying vec3 vNormal;
      varying vec3 vColor;
      varying vec4 vProps;
      varying float vRoom;

      void main() {
        vLocalPos = position;
        vColor = aMatColor;
        vProps = aMatProps;
        vRoom = aRoomIdx;

        vec4 pos = vec4(position, 1.0);
        vec3 n = normal;
        #ifdef USE_INSTANCING
          pos = instanceMatrix * pos;
          // Exact cofactor normal matrix handles non-uniform part scaling (tabletops, legs, shelves)
          mat3 m3 = mat3(instanceMatrix);
          mat3 cof = mat3(
            cross(m3[1], m3[2]),
            cross(m3[2], m3[0]),
            cross(m3[0], m3[1])
          );
          n = normalize(cof * n);
        #endif

        vec4 wp = modelMatrix * pos;
        vWorldPos = wp.xyz;
        vNormal = normalize(mat3(modelMatrix) * n);
        gl_Position = projectionMatrix * viewMatrix * wp;
      }
    `,
    fragmentShader: /* glsl */ `
      precision highp float;

      uniform vec3 uSunDir;
      uniform vec3 uEdgeColor;
      uniform float uDarkMode;
      uniform float uFloorElev;
      uniform float uOffline;
      uniform vec4 uLightPosRoom[MAX_LIGHTS];
      uniform vec4 uLightColorInt[MAX_LIGHTS];
      uniform int uLightCount;

      varying vec3 vWorldPos;
      varying vec3 vLocalPos;
      varying vec3 vNormal;
      varying vec3 vColor;
      varying vec4 vProps;
      varying float vRoom;

      void main() {
        vec3 n = normalize(vNormal);
        vec3 viewDir = normalize(cameraPosition - vWorldPos);
        vec3 sunDir = normalize(uSunDir);
        vec3 backDir = normalize(vec3(-0.62, 0.68, 0.44));

        float roughness = clamp(vProps.x, 0.08, 0.98);
        float metalness = clamp(vProps.y, 0.0, 1.0);
        float grainKind = vProps.z;
        float emissive = max(0.0, vProps.w);

        vec3 albedo = vColor;

        // Procedural surface micro-detail (0 textures, pure math)
        if (grainKind > 0.5 && grainKind < 1.5) {
          // 1: Fine architectural wood veneer grain (smoked walnut / Scandinavian oak)
          float g1 = sin(vWorldPos.x * 38.0 + sin(vWorldPos.y * 4.2 + vWorldPos.z * 2.5) * 1.1);
          float g2 = sin((vWorldPos.x + vWorldPos.y * 0.25) * 92.0) * 0.4;
          float wave = 0.5 + 0.5 * (g1 * 0.72 + g2 * 0.28);
          albedo *= mix(0.93, 1.06, wave);
          albedo += vec3(0.010, 0.006, 0.0) * (wave - 0.5);
        } else if (grainKind > 1.5 && grainKind < 2.5) {
          // 2: Soft woven upholstery / linen / rug micro-texture
          float weave = sin(vWorldPos.x * 85.0) * sin(vWorldPos.y * 85.0) * 0.5 + 0.5;
          albedo *= mix(0.95, 1.04, weave);
        } else if (grainKind > 4.5 && grainKind < 5.5) {
          // 5: Botanical foliage dappled leaf variation
          float dapple = sin(vWorldPos.x * 22.0 + vWorldPos.z * 14.0) *
                         cos(vWorldPos.y * 22.0 - vWorldPos.z * 11.0);
          albedo *= mix(0.84, 1.16, 0.5 + 0.5 * dapple);
          albedo += vec3(0.025, 0.045, 0.0) * max(0.0, n.z);
        }

        // Studio 3-point architectural lighting (soft wrap for fabric, crisp for wood/ceramic/metal)
        float wrap = (grainKind > 1.5 && grainKind < 2.5) ? 0.32 : 0.08;
        float ndl = clamp((dot(n, sunDir) + wrap) / (1.0 + wrap), 0.0, 1.0);
        float backDot = max(dot(n, backDir), 0.0);
        float hemi = 0.5 + 0.5 * n.z;

        vec3 skyTint = mix(vec3(0.88, 0.90, 0.94), vec3(0.54, 0.58, 0.68), uDarkMode);
        vec3 floorBounce = mix(vec3(0.55, 0.52, 0.48), vec3(0.28, 0.24, 0.20), uDarkMode);
        vec3 ambient = mix(floorBounce, skyTint, hemi);

        vec3 keyCol = mix(vec3(0.45, 0.43, 0.40), vec3(0.62, 0.55, 0.46), uDarkMode) * ndl;
        vec3 fillCol = mix(vec3(0.10, 0.12, 0.16), vec3(0.16, 0.22, 0.32), uDarkMode) * backDot;

        // Blinn-Phong specular highlight modulated by roughness & metalness
        vec3 halfV = normalize(sunDir + viewDir);
        float shininess = mix(96.0, 10.0, roughness);
        float specPow = pow(max(dot(n, halfV), 0.0), shininess);
        float specStrength = mix(0.55, 0.05, roughness) * (0.45 + 0.75 * metalness);
        vec3 specCol = mix(vec3(1.0, 0.97, 0.92), albedo * 1.25, metalness) * (specPow * specStrength);

        vec3 col = albedo * (ambient * (1.0 - 0.35 * metalness) + keyCol + fillCol) + specCol;

        // Soft velvet/linen grazing sheen on upholstery OR glossy glass/metal Fresnel rim
        float fresnel = pow(1.0 - max(dot(n, viewDir), 0.0), 3.0);
        if (grainKind > 1.5 && grainKind < 2.5) {
          col += albedo * (fresnel * 0.22);
        } else if (grainKind > 2.5 && grainKind < 3.5) {
          // Obsidian glass / OLED reflection
          col += mix(uEdgeColor, vec3(0.70, 0.86, 1.0), 0.5) * (fresnel * 0.34);
        } else if (grainKind > 3.5 && grainKind < 4.5) {
          // Brushed metal / warm brass rim
          col += mix(vec3(1.0, 0.92, 0.78), albedo * 1.35, 0.55) * (fresnel * 0.28);
        } else {
          // Crisp architectural silhouette separation against dark floors/walls
          col += mix(uEdgeColor, vec3(0.85, 0.88, 0.94), 0.55) * (fresnel * 0.11 * uDarkMode);
        }

        // Floor-crease vertical Ambient Occlusion (grounds furniture onto floor slab)
        float hAbove = max(0.0, vWorldPos.z - uFloorElev);
        float baseAO = mix(0.68, 1.0, smoothstep(0.0, 0.24, hAbove));
        col *= mix(baseAO, 1.0, clamp(emissive, 0.0, 1.0));

        // Room-bound live lamp illumination directly on furniture surfaces!
        for (int i = 0; i < MAX_LIGHTS; i++) {
          if (i >= uLightCount) break;
          vec4 lp = uLightPosRoom[i];
          vec4 lc = uLightColorInt[i];
          if (lc.w <= 0.001) continue;
          if (lp.w >= 0.0 && vRoom >= 0.0 && abs(lp.w - vRoom) > 0.5) continue;
          vec3 toL = lp.xyz - vWorldPos;
          float dist = length(toL);
          float atten = 1.0 / (1.0 + 0.18 * dist * dist);
          vec3 lDir = normalize(toL);
          float lNdl = max(dot(n, lDir), 0.28);
          col += albedo * lc.rgb * (lc.w * atten * lNdl * mix(0.45, 1.15, uDarkMode));
          // Subtle specular glint from active room lamps on wood/ceramic/glass/metal
          vec3 lHalf = normalize(lDir + viewDir);
          float lSpec = pow(max(dot(n, lHalf), 0.0), shininess) * specStrength * 0.8;
          col += lc.rgb * (lc.w * atten * lSpec);
        }

        // Live emissive states (active lamps, LED strips, glowing OLED TV, active speaker ring)
        if (emissive > 0.01) {
          if (grainKind > 2.5 && grainKind < 3.5) {
            // Active OLED TV cinematic blue-to-warm screen gradient
            float gx = clamp(vLocalPos.x + 0.5, 0.0, 1.0);
            float gz = clamp(vLocalPos.z + 0.5, 0.0, 1.0);
            vec3 screenGrad = mix(vec3(0.14, 0.36, 0.68), vec3(0.86, 0.52, 0.24), gx * 0.72 + (1.0 - gz) * 0.28);
            col += screenGrad * (emissive * 0.85);
          } else {
            col += albedo * emissive;
          }
        }

        // Gentle desaturation when offline
        if (uOffline > 0.01) {
          float lum = dot(col, vec3(0.2126, 0.7152, 0.0722));
          col = mix(col, vec3(lum), uOffline * 0.55);
        }

        gl_FragColor = vec4(col, 1.0);
      }
    `,
  });
}
