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
            // Subtle warm architectural interior floor vs refined slate/timber terrace deck
            vec3 warmFloor = max(base, vec3(0.022, 0.024, 0.032)) + vec3(0.008, 0.006, 0.003);
            float plank = smoothstep(0.92, 0.98, fract(vWorldPos.x * 4.5));
            vec3 deck = max(uOutdoorColor, vec3(0.036, 0.046, 0.040)) * (1.0 - 0.14 * plank);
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

        // Room selection soft accent highlight
        if (uSelectedRoom >= 0.0 && abs(vRoom - uSelectedRoom) < 0.5) {
          col = mix(col, rimHue, 0.14);
        }

        // Heatmap overlay with crisp diagonal hatching
        if (uHeatActive > 0.5 && vRoom >= 0.0 && vRoom < float(MAX_ROOMS)) {
          int rIdx = int(vRoom + 0.5);
          float hv = uRoomHeat[rIdx];
          if (hv >= 0.0) {
            vec3 hc = heatRamp(clamp(hv, 0.0, 1.0));
            float hatch = step(0.86, fract((vWorldPos.x + vWorldPos.y) * 3.0));
            col = mix(col, hc, 0.36 + 0.12 * hatch);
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
