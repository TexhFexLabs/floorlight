import { describe, expect, it } from 'vitest';
import { FALLBACK_DARK, FALLBACK_LIGHT, linearToHex, resolveDarkMode, resolvePalette } from './theme';
import { tr } from './i18n';

describe('theme & i18n', () => {
  it('converts linear palette colors to valid sRGB hex', () => {
    expect(linearToHex(FALLBACK_DARK.background)).toBe('#000000');
    expect(linearToHex(FALLBACK_LIGHT.panel)).toBe('#ffffff');
  });

  it('resolves dark mode from mode override and sun state', () => {
    expect(resolveDarkMode('dark', null, { azimuth_deg: 180, elevation_deg: 45, day: true })).toBe(true);
    expect(resolveDarkMode('light', null, { azimuth_deg: 0, elevation_deg: -20, day: false })).toBe(false);
    expect(resolveDarkMode('auto', null, { azimuth_deg: 180, elevation_deg: 30, day: true })).toBe(false);
    expect(resolveDarkMode('auto', null, { azimuth_deg: 0, elevation_deg: -10, day: false })).toBe(true);
  });

  it('falls back cleanly when theme spec is empty', () => {
    expect(resolvePalette(null, true).name).toBe('Mono Dark');
    expect(resolvePalette(null, false).name).toBe('Mono Light');
  });

  it('interpolates i18n placeholders in DE and EN', () => {
    expect(tr('de', 'status.entities', { count: 42 })).toBe('42 Entitäten');
    expect(tr('en', 'status.entities', { count: 42 })).toBe('42 entities');
  });
});
