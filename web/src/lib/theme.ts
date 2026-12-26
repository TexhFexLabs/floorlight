import type { SunState, ThemePalette, ThemeSpec } from './types';

function linToSrgbByte(c: number): number {
  const clamped = Math.max(0, Math.min(1, c));
  const s = clamped <= 0.0031308 ? clamped * 12.92 : 1.055 * Math.pow(clamped, 1 / 2.4) - 0.055;
  return Math.round(s * 255);
}

export function linearToHex(rgba: [number, number, number, number]): string {
  const r = linToSrgbByte(rgba[0]).toString(16).padStart(2, '0');
  const g = linToSrgbByte(rgba[1]).toString(16).padStart(2, '0');
  const b = linToSrgbByte(rgba[2]).toString(16).padStart(2, '0');
  return `#${r}${g}${b}`;
}

export function linearToRgbaCss(rgba: [number, number, number, number], alphaOverride?: number): string {
  const r = linToSrgbByte(rgba[0]);
  const g = linToSrgbByte(rgba[1]);
  const b = linToSrgbByte(rgba[2]);
  const a = alphaOverride ?? rgba[3];
  return `rgba(${r}, ${g}, ${b}, ${a.toFixed(3)})`;
}

function srgbToLin(c: number): number {
  const v = c / 255;
  return v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
}

function hexToLin(hex: number, a = 1): [number, number, number, number] {
  return [srgbToLin((hex >> 16) & 255), srgbToLin((hex >> 8) & 255), srgbToLin(hex & 255), a];
}

export const FALLBACK_DARK: ThemePalette = {
  name: 'Mono Dark',
  dark: true,
  background: hexToLin(0x000000),
  surface: hexToLin(0x0a0a0b),
  panel: hexToLin(0x111113),
  card: hexToLin(0x17171a),
  wall: hexToLin(0x1a1c22),
  floor: hexToLin(0x111216),
  block: hexToLin(0x23252c),
  edge: hexToLin(0x78c8ff),
  accent: hexToLin(0xf2f2f2),
  on_accent: hexToLin(0x000000),
  text: hexToLin(0xf2f2f2),
  dim: hexToLin(0xa1a1aa),
  faint: hexToLin(0x71717a),
  ok: hexToLin(0x46c878),
  warn: hexToLin(0xf0b248),
  alert: hexToLin(0xef5b53),
  info: hexToLin(0x60b2e0),
  glow: hexToLin(0xffd59a),
  outdoor_floor: hexToLin(0x182018),
  mono: false,
  edge_glow: 0.72,
};

export const FALLBACK_LIGHT: ThemePalette = {
  name: 'Mono Light',
  dark: false,
  background: hexToLin(0xfafafa),
  surface: hexToLin(0xf4f4f5),
  panel: hexToLin(0xffffff),
  card: hexToLin(0xf1f1f3),
  wall: hexToLin(0xd4d6dc),
  floor: hexToLin(0xebebee),
  block: hexToLin(0xc8cad0),
  edge: hexToLin(0x18181b),
  accent: hexToLin(0x141416),
  on_accent: hexToLin(0xffffff),
  text: hexToLin(0x141416),
  dim: hexToLin(0x52525b),
  faint: hexToLin(0x71717a),
  ok: hexToLin(0x1c803c),
  warn: hexToLin(0xb87414),
  alert: hexToLin(0xbe2820),
  info: hexToLin(0x1468aa),
  glow: hexToLin(0xffb54d),
  outdoor_floor: hexToLin(0xdbe3d4),
  mono: false,
  edge_glow: 0.0,
};

export function resolveDarkMode(
  mode: string | undefined,
  spec: ThemeSpec | null,
  sun: SunState | null,
): boolean {
  const m = (mode || spec?.default_mode || 'auto').toLowerCase();
  if (m === 'dark') return true;
  if (m === 'light') return false;
  if (sun) return !sun.day;
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: dark)').matches;
  }
  return true;
}

export function resolvePalette(
  spec: ThemeSpec | null,
  dark: boolean,
  ownDark?: string,
  ownLight?: string,
): ThemePalette {
  if (!spec || spec.palettes.length === 0) {
    return dark ? FALLBACK_DARK : FALLBACK_LIGHT;
  }
  const wanted = dark ? ownDark || spec.default_dark : ownLight || spec.default_light;
  return (
    spec.palettes.find((p) => p.dark === dark && p.name === wanted) ||
    spec.palettes.find((p) => p.dark === dark && p.name === (dark ? spec.default_dark : spec.default_light)) ||
    spec.palettes.find((p) => p.dark === dark) ||
    spec.palettes[0]
  );
}

export function applyPaletteToDom(p: ThemePalette, uiScale = 1): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.dataset.theme = p.dark ? 'dark' : 'light';
  root.style.colorScheme = p.dark ? 'dark' : 'light';

  const bgHex = linearToHex(p.background);
  const vars: Record<string, string> = {
    '--bg': bgHex,
    '--surface': linearToHex(p.surface),
    '--panel': linearToHex(p.panel),
    '--card': linearToHex(p.card),
    '--text': linearToHex(p.text),
    '--dim': linearToHex(p.dim),
    '--faint': linearToHex(p.faint),
    '--accent': linearToHex(p.accent),
    '--on-accent': linearToHex(p.on_accent),
    '--ok': linearToHex(p.ok),
    '--warn': linearToHex(p.warn),
    '--alert': linearToHex(p.alert),
    '--info': linearToHex(p.info),
    '--glow': linearToHex(p.glow),
    '--edge': linearToHex(p.edge),
    '--edge-glow': String(p.edge_glow),
    '--ui-scale': String(Math.max(0.85, Math.min(1.25, uiScale))),
    '--font-sans': p.mono
      ? "'Geist Mono', ui-monospace, SFMono-Regular, Menlo, monospace"
      : "'Geist', -apple-system, BlinkMacSystemFont, 'SF Pro Text', system-ui, sans-serif",
  };
  const glass = p.extra?.find(([k]) => k === 'glass')?.[1];
  vars['--glass'] = glass ? linearToRgbaCss(glass) : linearToRgbaCss(p.panel, p.dark ? 0.78 : 0.84);

  for (const [k, v] of Object.entries(vars)) {
    root.style.setProperty(k, v);
  }
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute('content', bgHex);
  try {
    localStorage.setItem('fl.theme.base', p.dark ? 'dark' : 'light');
  } catch {
    // ignore storage quota errors
  }
}
