<script lang="ts">
  import { store } from '../../lib/store.svelte';
  import type { HouseObject } from '../../lib/types';
  import Icon from '../Icon.svelte';
  import Sparkline from '../Sparkline.svelte';

  let { obj }: { obj: HouseObject } = $props();

  const entityId = $derived(obj.entity ?? null);
  const st = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    return store.getEntity(entityId);
  });
  const attrs = $derived(st?.attributes ?? {});
  const domain = $derived(entityId?.split('.')[0] ?? '');
  const disabled = $derived(!store.canControl || !entityId || st?.state === 'unavailable');

  // Light controls
  const brightnessPct = $derived(
    typeof attrs.brightness === 'number' ? Math.round((attrs.brightness / 255) * 100) : st?.state === 'on' ? 100 : 0,
  );
  const supportsColorTemp = $derived(
    Array.isArray(attrs.supported_color_modes) &&
      (attrs.supported_color_modes.includes('color_temp') || typeof attrs.color_temp_kelvin === 'number'),
  );
  const supportsColor = $derived(
    Array.isArray(attrs.supported_color_modes) &&
      attrs.supported_color_modes.some((m) => ['rgb', 'rgbw', 'rgbww', 'hs', 'xy'].includes(String(m))),
  );
  const minK = $derived(typeof attrs.min_color_temp_kelvin === 'number' ? attrs.min_color_temp_kelvin : 2000);
  const maxK = $derived(typeof attrs.max_color_temp_kelvin === 'number' ? attrs.max_color_temp_kelvin : 6500);
  const curK = $derived(typeof attrs.color_temp_kelvin === 'number' ? attrs.color_temp_kelvin : 3200);

  const COLOR_SWATCHES: [string, [number, number, number]][] = [
    ['#ffd59a', [255, 213, 154]],
    ['#ffffff', [255, 255, 255]],
    ['#ff6b6b', [255, 107, 107]],
    ['#ff9f43', [255, 159, 67]],
    ['#48dbfb', [72, 219, 251]],
    ['#5f27cd', [95, 39, 205]],
    ['#1dd1a1', [29, 209, 161]],
  ];

  // Cover controls
  const coverPos = $derived(typeof attrs.current_position === 'number' ? attrs.current_position : 0);

  // Climate controls
  const curTemp = $derived(typeof attrs.current_temperature === 'number' ? attrs.current_temperature : null);
  const targetTemp = $derived(typeof attrs.temperature === 'number' ? attrs.temperature : 21);
  const hvacModes = $derived(Array.isArray(attrs.hvac_modes) ? (attrs.hvac_modes as string[]) : ['off', 'heat', 'auto']);

  // Fan controls
  const fanPct = $derived(typeof attrs.percentage === 'number' ? attrs.percentage : st?.state === 'on' ? 50 : 0);

  // Media player controls
  const volumePct = $derived(typeof attrs.volume_level === 'number' ? Math.round(attrs.volume_level * 100) : 0);
  const sourceList = $derived(Array.isArray(attrs.source_list) ? (attrs.source_list as string[]) : []);
  const artworkUrl = $derived(entityId ? store.artwork[entityId]?.url : '');
  const devControls = $derived(entityId ? store.deviceControls[entityId] ?? [] : []);

  // Remote sibling for Apple TV
  const remoteEntity = $derived.by(() => {
    if (obj.remote) return obj.remote;
    if (domain === 'media_player' && entityId) {
      const cand = `remote.${entityId.split('.')[1]}`;
      if (store.entities[cand]) return cand;
    }
    return null;
  });

  // Camera snapshot
  const camSnap = $derived(entityId ? store.cameraSnaps[entityId] : undefined);

  // Power sensor on object
  const powerState = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    return obj.power ? store.getEntity(obj.power) : null;
  });

  // Throttled slider dispatch
  let sliderTimer: number | null = null;
  function debounceCall(fn: () => void) {
    if (sliderTimer !== null) clearTimeout(sliderTimer);
    sliderTimer = window.setTimeout(fn, 90);
  }

  function setBrightness(pct: number) {
    if (!entityId) return;
    const val = Math.round((pct / 100) * 255);
    debounceCall(() => {
      if (val <= 0) {
        store.callService('light', 'turn_off', entityId, {}, { state: 'off', set_attrs: { brightness: 0 } });
      } else {
        store.callService('light', 'turn_on', entityId, { brightness: val }, { state: 'on', set_attrs: { brightness: val } });
      }
    });
  }

  function setKelvin(k: number) {
    if (!entityId) return;
    debounceCall(() => {
      store.callService(
        'light',
        'turn_on',
        entityId,
        { color_temp_kelvin: k },
        { state: 'on', set_attrs: { color_temp_kelvin: k } },
      );
    });
  }

  function setRgb(rgb: [number, number, number]) {
    if (!entityId) return;
    store.callService('light', 'turn_on', entityId, { rgb_color: rgb }, { state: 'on', set_attrs: { rgb_color: rgb } });
  }

  function onColorInput(e: Event) {
    const hex = (e.currentTarget as HTMLInputElement).value;
    const r = parseInt(hex.slice(1, 3), 16);
    const g = parseInt(hex.slice(3, 5), 16);
    const b = parseInt(hex.slice(5, 7), 16);
    debounceCall(() => setRgb([r, g, b]));
  }

  function stepClimate(delta: number) {
    if (!entityId) return;
    const next = Math.round((targetTemp + delta) * 2) / 2;
    store.callService('climate', 'set_temperature', entityId, { temperature: next }, { set_attrs: { temperature: next } });
  }

  function sendRemote(cmd: string) {
    if (!remoteEntity) return;
    store.callService('remote', 'send_command', remoteEntity, { command: cmd });
  }
</script>

{#if obj.server}
  <div class="ctrl-card">
    <div class="row-between">
      <span class="label">{obj.server}</span>
      <button class="btn btn-sm btn-primary" onclick={() => (store.page = 'dashboard')}>
        {store.t('nav.dashboard')}
      </button>
    </div>
  </div>
{/if}

{#if st?.state === 'unavailable'}
  <div class="unavail-pill">
    <span class="dot dot-alert"></span>
    <span>{store.t('panel.unavailable')}</span>
  </div>
{/if}

<!-- LIGHT -->
{#if domain === 'light' && entityId}
  <div class="ctrl-group">
    <div class="row-between">
      <span class="label">{store.t('panel.brightness')}</span>
      <span class="val mono">{brightnessPct}%</span>
    </div>
    <input
      type="range"
      min="0"
      max="100"
      value={brightnessPct}
      {disabled}
      class="fl-slider"
      style="--slider-bg: linear-gradient(90deg, var(--surface), var(--glow));"
      oninput={(e) => setBrightness(Number((e.currentTarget as HTMLInputElement).value))}
    />
  </div>

  {#if supportsColorTemp}
    <div class="ctrl-group">
      <div class="row-between">
        <span class="label">{store.t('panel.color_temp')}</span>
        <span class="val mono">{Math.round(curK)} K</span>
      </div>
      <input
        type="range"
        min={minK}
        max={maxK}
        step="50"
        value={curK}
        {disabled}
        class="fl-slider"
        style="--slider-bg: linear-gradient(90deg, #ff9d47, #fff4e4, #9fd1ff);"
        oninput={(e) => setKelvin(Number((e.currentTarget as HTMLInputElement).value))}
      />
      <div class="preset-row">
        <button class="btn btn-sm" {disabled} onclick={() => setKelvin(2700)}>{store.t('panel.warm')}</button>
        <button class="btn btn-sm" {disabled} onclick={() => setKelvin(4000)}>{store.t('panel.neutral')}</button>
        <button class="btn btn-sm" {disabled} onclick={() => setKelvin(5500)}>{store.t('panel.cool')}</button>
      </div>
    </div>
  {/if}

  {#if supportsColor}
    <div class="ctrl-group">
      <span class="label">{store.t('panel.color')}</span>
      <div class="swatch-row">
        {#each COLOR_SWATCHES as [hex, rgb]}
          <button
            class="color-dot"
            style="background: {hex};"
            {disabled}
            aria-label={hex}
            onclick={() => setRgb(rgb)}
          ></button>
        {/each}
        <label class="color-picker-wrap" title={store.t('panel.color')}>
          <input type="color" {disabled} oninput={onColorInput} />
          <Icon name="palette" size={14} />
        </label>
      </div>
    </div>
  {/if}
{/if}

<!-- COVER -->
{#if domain === 'cover' && entityId}
  <div class="ctrl-group">
    <div class="preset-row">
      <button class="btn" {disabled} onclick={() => store.callService('cover', 'open_cover', entityId)}>
        {store.t('panel.open')}
      </button>
      <button class="btn" {disabled} onclick={() => store.callService('cover', 'stop_cover', entityId)}>
        {store.t('panel.stop')}
      </button>
      <button class="btn" {disabled} onclick={() => store.callService('cover', 'close_cover', entityId)}>
        {store.t('panel.close')}
      </button>
    </div>
    <div class="row-between">
      <span class="label">{store.t('panel.position')}</span>
      <span class="val mono">{coverPos}%</span>
    </div>
    <input
      type="range"
      min="0"
      max="100"
      value={coverPos}
      {disabled}
      class="fl-slider"
      oninput={(e) => {
        const position = Number((e.currentTarget as HTMLInputElement).value);
        debounceCall(() =>
          store.callService('cover', 'set_cover_position', entityId, { position }, { set_attrs: { current_position: position } }),
        );
      }}
    />
  </div>
{/if}

<!-- CLIMATE -->
{#if domain === 'climate' && entityId}
  <div class="ctrl-card">
    <div class="climate-top">
      <div>
        <div class="label">{store.t('panel.target_temp')}</div>
        <div class="big-num mono">{targetTemp.toFixed(1)}°C</div>
      </div>
      {#if curTemp !== null}
        <div class="right-stat">
          <div class="label">{store.t('panel.current_temp')}</div>
          <div class="mid-num mono">{curTemp.toFixed(1)}°C</div>
        </div>
      {/if}
    </div>
    <div class="preset-row">
      <button class="btn" {disabled} onclick={() => stepClimate(-0.5)}>
        <Icon name="minus" size={15} />
      </button>
      <button class="btn" {disabled} onclick={() => stepClimate(0.5)}>
        <Icon name="plus" size={15} />
      </button>
    </div>
    <div class="chip-wrap">
      {#each hvacModes as mode}
        <button
          class="btn btn-sm"
          class:btn-primary={st?.state === mode}
          {disabled}
          onclick={() => store.callService('climate', 'set_hvac_mode', entityId, { hvac_mode: mode }, { state: mode })}
        >
          {mode}
        </button>
      {/each}
    </div>
  </div>
{/if}

<!-- FAN -->
{#if domain === 'fan' && entityId}
  <div class="ctrl-group">
    <div class="row-between">
      <span class="label">{store.t('panel.speed')}</span>
      <span class="val mono">{fanPct}%</span>
    </div>
    <input
      type="range"
      min="0"
      max="100"
      value={fanPct}
      {disabled}
      class="fl-slider"
      oninput={(e) => {
        const percentage = Number((e.currentTarget as HTMLInputElement).value);
        debounceCall(() =>
          store.callService('fan', 'set_percentage', entityId, { percentage }, { set_attrs: { percentage } }),
        );
      }}
    />
  </div>
{/if}

<!-- LOCK -->
{#if domain === 'lock' && entityId}
  <div class="ctrl-card row-between">
    <div class="row-gap">
      <Icon name={st?.state === 'locked' ? 'lock' : 'unlock'} size={18} />
      <strong>{st?.state === 'locked' ? store.t('panel.locked') : store.t('panel.unlocked')}</strong>
    </div>
    <button class="btn btn-primary" {disabled} onclick={() => store.toggleEntity(entityId)}>
      {st?.state === 'locked' ? store.t('panel.unlock') : store.t('panel.lock')}
    </button>
  </div>
{/if}

<!-- VACUUM -->
{#if domain === 'vacuum' && entityId}
  <div class="ctrl-card">
    <div class="row-between">
      <span class="label">Status</span>
      <span class="val mono">{st?.state ?? '—'}</span>
    </div>
    <div class="preset-row">
      <button class="btn btn-primary" {disabled} onclick={() => store.toggleEntity(entityId)}>
        {store.isEntityOn(entityId) ? 'Dock' : 'Start'}
      </button>
      <button class="btn" {disabled} onclick={() => store.callService('vacuum', 'pause', entityId)}>
        Pause
      </button>
      <button class="btn" {disabled} onclick={() => store.callService('vacuum', 'locate', entityId)}>
        Locate
      </button>
    </div>
  </div>
{/if}

<!-- MEDIA PLAYER -->
{#if domain === 'media_player' && entityId}
  <div class="ctrl-card media-card">
    <div class="media-head">
      {#if artworkUrl}
        <img src={artworkUrl} alt="" class="media-art" />
      {:else}
        <div class="media-art placeholder"><Icon name="speaker" size={22} /></div>
      {/if}
      <div class="media-meta">
        <div class="media-title">{String(attrs.media_title || st?.state || '—')}</div>
        {#if attrs.media_artist}
          <div class="media-artist">{String(attrs.media_artist)}</div>
        {/if}
      </div>
    </div>

    <div class="transport">
      <button class="btn btn-icon" {disabled} onclick={() => store.callService('media_player', 'media_previous_track', entityId)}>
        <Icon name="skipBack" size={15} />
      </button>
      <button class="btn btn-primary transport-play" {disabled} onclick={() => store.callService('media_player', 'media_play_pause', entityId)}>
        <Icon name={st?.state === 'playing' ? 'pause' : 'play'} size={16} />
      </button>
      <button class="btn btn-icon" {disabled} onclick={() => store.callService('media_player', 'media_next_track', entityId)}>
        <Icon name="skipForward" size={15} />
      </button>
    </div>

    <div class="ctrl-group">
      <div class="row-between">
        <span class="label">{store.t('panel.volume')}</span>
        <span class="val mono">{volumePct}%</span>
      </div>
      <input
        type="range"
        min="0"
        max="100"
        value={volumePct}
        {disabled}
        class="fl-slider"
        oninput={(e) => {
          const volume_level = Number((e.currentTarget as HTMLInputElement).value) / 100;
          debounceCall(() =>
            store.callService('media_player', 'volume_set', entityId, { volume_level }, { set_attrs: { volume_level } }),
          );
        }}
      />
    </div>

    {#if sourceList.length > 0}
      <div class="ctrl-group">
        <span class="label">{store.t('panel.source')}</span>
        <select
          class="select"
          {disabled}
          value={String(attrs.source ?? '')}
          onchange={(e) =>
            store.callService('media_player', 'select_source', entityId, {
              source: (e.currentTarget as HTMLSelectElement).value,
            })}
        >
          {#each sourceList as src}
            <option value={src}>{src}</option>
          {/each}
        </select>
      </div>
    {/if}

    {#if remoteEntity}
      <div class="ctrl-group">
        <span class="label">{store.t('panel.remote')}</span>
        <div class="dpad">
          <div></div>
          <button class="btn btn-sm" {disabled} onclick={() => sendRemote('up')}>▲</button>
          <div></div>
          <button class="btn btn-sm" {disabled} onclick={() => sendRemote('left')}>◀</button>
          <button class="btn btn-sm btn-primary" {disabled} onclick={() => sendRemote('select')}>OK</button>
          <button class="btn btn-sm" {disabled} onclick={() => sendRemote('right')}>▶</button>
          <button class="btn btn-sm" {disabled} onclick={() => sendRemote('menu')}>Menu</button>
          <button class="btn btn-sm" {disabled} onclick={() => sendRemote('down')}>▼</button>
          <button class="btn btn-sm" {disabled} onclick={() => sendRemote('home')}>Home</button>
        </div>
      </div>
    {/if}

    {#if devControls.length > 0}
      <div class="ctrl-group">
        <span class="label">{store.t('panel.sound_controls')}</span>
        {#each devControls as cid (cid)}
          {@const cst = store.getEntity(cid)}
          <div class="row-between sub-ctrl">
            <span>{store.friendlyName(cid)}</span>
            {#if cid.startsWith('switch.')}
              <button
                class="fl-switch"
                role="switch"
                aria-checked={store.isEntityOn(cid)}
                onclick={() => store.toggleEntity(cid)}
              >
                <span class="fl-switch-thumb"></span>
              </button>
            {:else}
              <span class="mono">{cst?.state ?? '—'}</span>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<!-- CAMERA -->
{#if domain === 'camera' && entityId}
  <div class="ctrl-card">
    <div class="row-between">
      <span class="label">{store.t('panel.camera_live')}</span>
      <button class="btn btn-sm" onclick={() => store.requestCameraSnapshot(entityId)}>
        <Icon name="refresh" size={13} />
        {store.t('panel.camera_refresh')}
      </button>
    </div>
    {#if camSnap}
      <img src={camSnap.url} alt="" class="cam-img" />
      <div class="meta-small mono">{new Date(camSnap.takenMs).toLocaleTimeString()}</div>
    {:else}
      <div class="cam-placeholder">{store.t('common.loading')}</div>
    {/if}
  </div>
{/if}

<!-- STATION / MULTI-SENSOR -->
{#if obj.station?.shown?.length}
  <div class="station-grid">
    {#each obj.station.shown as sid (sid)}
      {@const sst = store.getEntity(sid)}
      <div class="ctrl-card">
        <div class="label">{store.friendlyName(sid)}</div>
        <div class="mid-num mono">
          {sst?.state ?? '—'} {String(sst?.attributes?.unit_of_measurement ?? '')}
        </div>
        <Sparkline series={store.history[sid]} height={48} unit={String(sst?.attributes?.unit_of_measurement ?? '')} />
      </div>
    {/each}
  </div>
{/if}

<!-- SENSOR -->
{#if (domain === 'sensor' || domain === 'binary_sensor') && entityId}
  <div class="ctrl-card">
    <div class="big-num mono">
      {st?.state ?? '—'}
      <span class="unit">{String(attrs.unit_of_measurement ?? '')}</span>
    </div>
    {#if store.history[entityId]}
      <div class="label" style="margin-top: 10px;">{store.t('panel.history_24h')}</div>
      <Sparkline
        series={store.history[entityId]}
        height={78}
        unit={String(attrs.unit_of_measurement ?? '')}
      />
    {/if}
  </div>
{/if}

<!-- Optional Power Badge -->
{#if powerState}
  <div class="ctrl-card row-between">
    <span class="label">{store.t('scene.heatmap.power')}</span>
    <span class="val mono">
      {powerState.state} {String(powerState.attributes?.unit_of_measurement ?? 'W')}
    </span>
  </div>
{/if}

<!-- Collapsible Technical Details -->
{#if entityId}
  <details class="tech-details">
    <summary>{store.t('panel.details')}</summary>
    <div class="tech-grid mono">
      <span>{store.t('panel.entity_id')}</span>
      <span>{entityId}</span>
      <span>Status</span>
      <span>{st?.state ?? '—'}</span>
      {#if st?.last_changed}
        <span>{store.t('panel.last_changed')}</span>
        <span>{new Date(st.last_changed * 1000).toLocaleTimeString()}</span>
      {/if}
    </div>
  </details>
{/if}

<style>
  .ctrl-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .ctrl-card {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .row-between {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .row-gap {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .label {
    font-size: 12px;
    font-weight: 500;
    color: var(--dim);
  }
  .val {
    font-size: 13px;
    font-weight: 500;
  }
  .big-num {
    font-size: 26px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .mid-num {
    font-size: 18px;
    font-weight: 600;
  }
  .unit {
    font-size: 14px;
    font-weight: 400;
    color: var(--dim);
  }
  .preset-row {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(70px, 1fr));
    gap: 6px;
  }
  .swatch-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .color-dot {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: 2px solid color-mix(in oklab, var(--text) 20%, transparent);
    cursor: pointer;
    padding: 0;
  }
  .color-picker-wrap {
    position: relative;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 1px solid var(--border-strong);
    background: var(--surface);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    overflow: hidden;
  }
  .color-picker-wrap input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }
  .climate-top {
    display: flex;
    justify-content: space-between;
    align-items: flex-end;
  }
  .right-stat {
    text-align: right;
  }
  .chip-wrap {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .unavail-pill {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: var(--r-sm);
    background: color-mix(in oklab, var(--alert) 14%, var(--card));
    border: 1px solid color-mix(in oklab, var(--alert) 32%, transparent);
    font-size: 12.5px;
    color: var(--alert);
  }
  .media-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .media-art {
    width: 56px;
    height: 56px;
    border-radius: var(--r-sm);
    object-fit: cover;
    flex-shrink: 0;
    background: var(--surface);
  }
  .media-art.placeholder {
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--dim);
  }
  .media-meta {
    min-width: 0;
    flex: 1;
  }
  .media-title {
    font-weight: 600;
    font-size: 14px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .media-artist {
    font-size: 12.5px;
    color: var(--dim);
    margin-top: 2px;
  }
  .transport {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
  }
  .transport-play {
    width: 44px;
    height: 36px;
    border-radius: var(--r-pill);
  }
  .dpad {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }
  .sub-ctrl {
    font-size: 12.5px;
    padding: 4px 0;
  }
  .cam-img {
    width: 100%;
    border-radius: var(--r-sm);
    background: var(--surface);
  }
  .cam-placeholder {
    height: 150px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--dim);
    background: var(--surface);
    border-radius: var(--r-sm);
  }
  .meta-small {
    font-size: 11px;
    color: var(--faint);
    text-align: right;
  }
  .station-grid {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .tech-details {
    border-top: 1px solid var(--border);
    padding-top: 12px;
    font-size: 12px;
    color: var(--dim);
  }
  .tech-details summary {
    cursor: pointer;
    font-weight: 500;
    color: var(--dim);
  }
  .tech-grid {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 6px 12px;
    margin-top: 10px;
    font-size: 11.5px;
  }
  .tech-grid span:nth-child(even) {
    text-align: right;
    color: var(--text);
    word-break: break-all;
  }
</style>
