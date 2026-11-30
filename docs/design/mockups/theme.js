// floorlight theme tokens. Each theme maps 1:1 to a theme TOML (see Floorlight Themes.dc.html).
(function () {
  const dark = { line: 'rgba(255,255,255,0.07)', line2: 'rgba(255,255,255,0.13)', glass: 'rgba(12,12,14,0.84)', shade: 'rgba(0,0,0,0.55)' };
  const THEMES = {
    obsidian: { name: 'Obsidian', dark: true, ...dark,
      bg: '#050506', surface: '#09090b', panel: '#111113', card: '#18181b', text: '#ededef', dim: '#9b9ba3', faint: '#5f5f68',
      accent: '#f4f4f5', onAccent: '#0a0a0b', ok: '#4ade80', warn: '#f5a524', alert: '#f04438', info: '#7cb7ff',
      wall: '#d9dce3', floor: '#141518', block: '#8b8f99', edge: '#e9ecf2', glow: '#ffd59a',
      font: "'Geist', system-ui, sans-serif" },
    lime: { name: 'Graphit Lime', dark: true, ...dark, glass: 'rgba(14,16,12,0.84)',
      bg: '#0a0b09', surface: '#0e100c', panel: '#151712', card: '#1c1f18', text: '#eef0e8', dim: '#9fa494', faint: '#636856',
      accent: '#c8f169', onAccent: '#11160a', ok: '#a3e635', warn: '#f5b83d', alert: '#ef5a3c', info: '#8ec5ff',
      wall: '#cfd6c0', floor: '#151812', block: '#7d8670', edge: '#e6f5c4', glow: '#ffe2a3',
      font: "'Geist', system-ui, sans-serif" },
    terminal: { name: 'Terminal', dark: true, ...dark, glass: 'rgba(6,10,8,0.86)',
      bg: '#030504', surface: '#060907', panel: '#0a0f0c', card: '#0f1611', text: '#e3f2e7', dim: '#8fa898', faint: '#566b5d',
      accent: '#34d27b', onAccent: '#03140a', ok: '#34d27b', warn: '#e8b339', alert: '#ff5d5d', info: '#6fc3ff',
      wall: '#bfe8cf', floor: '#0b130e', block: '#5f7d6a', edge: '#9ff0c0', glow: '#d8ffb0',
      font: "'Geist Mono', ui-monospace, monospace" },
    ember: { name: 'Ember', dark: true, ...dark, glass: 'rgba(16,12,10,0.86)',
      bg: '#090706', surface: '#0e0b09', panel: '#15110e', card: '#1c1713', text: '#f3ece6', dim: '#a99b90', faint: '#6b5f56',
      accent: '#ff8a3d', onAccent: '#1a0c03', ok: '#6ad08f', warn: '#ffb547', alert: '#ff5a4a', info: '#8fb8ff',
      wall: '#e3d3c4', floor: '#18120e', block: '#8f7a68', edge: '#ffd7b5', glow: '#ffb46b',
      font: "'Geist', system-ui, sans-serif" },
    blueprint: { name: 'Blueprint Nacht', dark: true, ...dark, glass: 'rgba(8,16,30,0.86)',
      bg: '#060e1a', surface: '#091322', panel: '#0d192c', card: '#122138', text: '#e6eef8', dim: '#93a7c2', faint: '#5a6e8a',
      accent: '#5cc8ff', onAccent: '#04121f', ok: '#50c878', warn: '#ffb84d', alert: '#eb554b', info: '#60b2e0',
      wall: '#95adcb', floor: '#0f1d33', block: '#7c95b3', edge: '#daedff', glow: '#ffd27a',
      font: "'Geist', system-ui, sans-serif" },
    paper: { name: 'Papier', dark: false,
      line: 'rgba(0,0,0,0.08)', line2: 'rgba(0,0,0,0.15)', glass: 'rgba(255,255,255,0.86)', shade: 'rgba(0,0,0,0.12)',
      bg: '#efefeb', surface: '#f8f8f5', panel: '#ffffff', card: '#f4f4f0', text: '#141416', dim: '#5c5d65', faint: '#97989f',
      accent: '#141416', onAccent: '#ffffff', ok: '#18884a', warn: '#b86e00', alert: '#c8322a', info: '#1d63c7',
      wall: '#3a3d44', floor: '#e4e4de', block: '#b4b7be', edge: '#1b1d22', glow: '#ffb54d',
      font: "'Geist', system-ui, sans-serif" },
  };
  const KEY = 'floorlight.theme';
  const VARS = { bg: 'bg', surface: 'surface', panel: 'panel', card: 'card', text: 'text', dim: 'dim', faint: 'faint',
    accent: 'accent', onAccent: 'on-accent', ok: 'ok', warn: 'warn', alert: 'alert', info: 'info', wall: 'wall',
    floor: 'floor', block: 'block', edge: 'edge', glow: 'glow', line: 'line', line2: 'line2', glass: 'glass',
    shade: 'shade', font: 'font' };
  function apply(id) {
    const t = THEMES[id] || THEMES.obsidian;
    const s = document.documentElement.style;
    for (const k in VARS) s.setProperty('--' + VARS[k], t[k]);
    s.setProperty('color-scheme', t.dark ? 'dark' : 'light');
    document.documentElement.dataset.theme = id;
  }
  function get() { try { return localStorage.getItem(KEY) || 'obsidian'; } catch (e) { return 'obsidian'; } }
  function set(id) {
    try { localStorage.setItem(KEY, id); } catch (e) {}
    apply(id);
    window.dispatchEvent(new CustomEvent('fl-theme', { detail: id }));
  }
  window.FLTheme = { THEMES, get, set, apply };
  apply(get());
  setTimeout(() => window.dispatchEvent(new CustomEvent('fl-theme', { detail: get() })), 0);
  window.addEventListener('storage', (e) => { if (e.key === KEY) { apply(get()); window.dispatchEvent(new CustomEvent('fl-theme', { detail: get() })); } });
})();
