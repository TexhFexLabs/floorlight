import * as THREE from 'three';

export const MAX_LIGHTS = 24;
export const MAX_ROOMS = 48;
export const MAX_WALLS = 256;

export interface ArchUniforms {
  [uniform: string]: THREE.IUniform<unknown>;
  uBaseColor: THREE.IUniform<THREE.Color>;
  uOutdoorColor: THREE.IUniform<THREE.Color>;
  uEdgeColor: THREE.IUniform<THREE.Color>;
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
    lightColorInt.push(new THREE.Vector4(1, 0.85, 0.6, 0));
  }

  const uniforms: ArchUniforms = {
    uBaseColor: { value: new THREE.Color(0x1a1c22) },
    uOutdoorColor: { value: new THREE.Color(0x182018) },
    uEdgeColor: { value: new THREE.Color(0x78c8ff) },
    uSunDir: { value: new THREE.Vector3(0.45, -0.55, 0.7).normalize() },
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
      varying float vCutFactor;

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
        vCutFactor = cut;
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
      uniform vec3 uSunDir;
      uniform float uDarkMode;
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
      varying float vCutFactor;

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
        vec3 base = mix(uBaseColor, uOutdoorColor, step(0.5, vOutdoor));

        // Architectural hemisphere + directional sun shading
        float sunDot = max(dot(n, normalize(uSunDir)), 0.0);
        float hemi = 0.5 + 0.5 * n.z;
        float ambient = mix(0.68, 0.52, uDarkMode);
        float diffuse = mix(0.32, 0.38, uDarkMode) * sunDot;
        vec3 col = base * (ambient + diffuse + 0.12 * hemi);

        // Subtle fresnel architectural rim on walls in dark mode
        vec3 viewDir = normalize(cameraPosition - vWorldPos);
        float rim = pow(1.0 - max(dot(n, viewDir), 0.0), 3.0);
        col += uEdgeColor * (rim * 0.07 * uDarkMode);

        // Room-bound live lamp light pools (ADR 0052)
        for (int i = 0; i < MAX_LIGHTS; i++) {
          if (i >= uLightCount) break;
          vec4 lp = uLightPosRoom[i];
          vec4 lc = uLightColorInt[i];
          if (lc.w <= 0.001) continue;
          // Room boundary check: -1 means global/outdoor
          if (lp.w >= 0.0 && vRoom >= 0.0 && abs(lp.w - vRoom) > 0.5) continue;
          vec3 toL = lp.xyz - vWorldPos;
          float dist = length(toL);
          float atten = 1.0 / (1.0 + 0.22 * dist * dist);
          float ndl = max(dot(n, normalize(toL)), 0.18);
          col += lc.rgb * (lc.w * atten * ndl * mix(0.42, 0.85, uDarkMode));
        }

        // Room selection subtle highlight
        if (uSelectedRoom >= 0.0 && abs(vRoom - uSelectedRoom) < 0.5) {
          col = mix(col, uEdgeColor, 0.10);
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
      uEdgeColor: { value: new THREE.Color(0x78c8ff) },
      uOpacity: { value: options.xray ? 0.22 : options.halo ? 0.35 : 0.92 },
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
        // Wall edges stay high while EITHER adjacent wall is high (ADR 0063)
        if (aKind < 0.5) {
          float c1 = getCutaway(aTag);
          float c2 = getCutaway(aTag2);
          float cut = max(c1, c2);
          float maxZ = uFloorElev + mix(0.24, uFloorHeight, cut);
          if (pos.z > maxZ) {
            pos.z = maxZ;
          }
        }
        // Tiny z-bias toward camera to prevent z-fighting with wall faces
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
        // Door swings (kind == 2) are softer than structural edges
        float alpha = uOpacity * (vKind > 1.5 && vKind < 2.5 ? 0.42 : 1.0);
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
      uniform float uOpacity;
      uniform vec2 uCenter;
      uniform float uRadius;
      varying vec2 vWorldXY;

      void main() {
        vec2 coord = vWorldXY;
        vec2 grid = abs(fract(coord - 0.5) - 0.5) / fwidth(coord);
        float line = min(grid.x, grid.y);
        float alpha = 1.0 - min(line, 1.0);

        float dist = length(vWorldXY - uCenter);
        float fade = smoothstep(uRadius, uRadius * 0.22, dist);
        float outA = alpha * fade * uOpacity;
        if (outA < 0.003) discard;
        gl_FragColor = vec4(uColor, outA);
      }
    `,
    transparent: true,
    depthWrite: false,
  });
}
