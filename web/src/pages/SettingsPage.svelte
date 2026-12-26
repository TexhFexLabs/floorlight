<script lang="ts">
  import { onMount } from 'svelte';
  import { linearToHex } from '../lib/theme';
  import { store } from '../lib/store.svelte';
  import type { DeviceKey, HubSettings, MarkerDensity, QualityTier, Role } from '../lib/types';
  import Icon from '../components/Icon.svelte';

  type SettingsTab = 'device' | 'ha' | 'hub' | 'devices' | 'backups' | 'bundle';
  let tab = $state<SettingsTab>('device');

  // Local draft for Hub Settings (admin)
  let hubDraft = $state<HubSettings | null>(null);
  let hubDirty = $state(false);

  // HA credentials / login
  let haUrl = $state('');
  let haToken = $state('');
  let haUser = $state('');
  let haPass = $state('');
  let haMfa = $state('');

  // Pairing code role
  let pairRole = $state<Role>('controller');

  // Bundle upload state
  let pendingBundleBytes = $state<Uint8Array | null>(null);
  let bundleWithSecrets = $state(false);

  // Own device name
  let deviceName = $state('');

  onMount(() => {
    deviceName = store.profileField('name') || store.ownDevice?.name || '';
    if (store.isAdmin) {
      store.send({ type: 'get_hub_settings' });
      store.send({ type: 'list_profiles' });
      store.send({ type: 'list_devices' });
      store.send({ type: 'list_backups' });
    }
  });

  $effect(() => {
    if (store.hubSettings && !hubDirty) {
      hubDraft = structuredClone($state.snapshot(store.hubSettings));
      haUrl = store.hubSettings.ha_url ?? '';
    }
  });

  function saveHubSettings() {
    if (!hubDraft) return;
    store.send({ type: 'set_hub_settings', settings: hubDraft });
    hubDirty = false;
    store.toast(store.t('common.done'), 'ok');
  }

  function discardHubSettings() {
    if (store.hubSettings) {
      hubDraft = structuredClone($state.snapshot(store.hubSettings));
    }
    hubDirty = false;
  }

  function saveDeviceName() {
    const pv = store.profileView;
    const own = pv ? structuredClone($state.snapshot(pv.own)) : { values: {}, houses: {}, locks: [] };
    if (deviceName.trim()) own.values.name = deviceName.trim();
    else delete own.values.name;
    store.saveProfile(own);
    store.toast(store.t('common.done'), 'ok');
  }

  async function onThemeImport(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    const text = await file.text();
    store.send({ type: 'import_theme', file_name: file.name, text });
  }

  async function onBundleFile(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    const bytes = new Uint8Array(await file.arrayBuffer());
    pendingBundleBytes = bytes;
    store.uploadBundle(bytes, bundleWithSecrets, false);
  }

  function applyBundle() {
    if (!pendingBundleBytes) return;
    store.uploadBundle(pendingBundleBytes, bundleWithSecrets, true);
    pendingBundleBytes = null;
  }

  function deviceAction(target: DeviceKey, kind: 'identify' | 'reload' | 'reset' | 'remove') {
    if (kind === 'remove') {
      store.confirm({
        title: store.t('settings.devices.revoke'),
        message: 'Remove this device?',
        danger: true,
        onConfirm: () => store.send({ type: 'device_action', target, action: { kind: 'remove' } }),
      });
    } else {
      store.send({ type: 'device_action', target, action: { kind } });
      store.toast(store.t('common.done'), 'ok');
    }
  }

  const tabs = $derived<{ id: SettingsTab; label: string; adminOnly?: boolean }[]>([
    { id: 'device', label: store.t('settings.tab.device') },
    { id: 'ha', label: store.t('settings.tab.ha'), adminOnly: true },
    { id: 'hub', label: store.t('settings.tab.hub'), adminOnly: true },
    { id: 'devices', label: store.t('settings.tab.devices'), adminOnly: true },
    { id: 'backups', label: store.t('settings.tab.backups'), adminOnly: true },
    { id: 'bundle', label: store.t('settings.tab.bundle'), adminOnly: true },
  ]);
</script>

<div class="page-scroll">
  <div class="settings-layout">
    <aside class="sidenav">
      {#each tabs as item (item.id)}
        {#if !item.adminOnly || store.isAdmin}
          <button
            class="side-item"
            class:active={tab === item.id}
            onclick={() => (tab = item.id)}
          >
            {item.label}
          </button>
        {/if}
      {/each}
    </aside>

    <div class="settings-main">
      <!-- THIS DEVICE -->
      {#if tab === 'device'}
        <section class="card stack">
          <div class="section-label">{store.t('settings.device.gpu')}</div>
          <div class="gpu-strip">
            <div>
              <div class="gpu-val mono">
                {store.rendererStats.quality.toUpperCase()} · {store.rendererStats.dpr.toFixed(1)}× DPR
              </div>
              <div class="gpu-sub mono">
                {store.rendererStats.gpuRenderer || 'WebGL2'} · {store.rendererStats.drawMs.toFixed(2)} ms/frame · Render-on-Demand
              </div>
            </div>
            <span class="badge-ok mono">0 FPS IDLE</span>
          </div>
        </section>

        <section class="card stack">
          <div class="field-row">
            <label for="s-qual">{store.t('settings.device.quality')}</label>
            <select
              id="s-qual"
              class="select"
              value={store.localQuality}
              onchange={(e) =>
                store.setLocalDevicePref({ quality: (e.currentTarget as HTMLSelectElement).value as QualityTier })}
            >
              {#each ['auto', 'high', 'medium', 'mobile', 'low'] as q}
                <option value={q}>{store.t(`settings.device.quality.${q}`)}</option>
              {/each}
            </select>
          </div>

          <div class="field-row">
            <label for="s-lang">{store.t('settings.device.language')}</label>
            <select
              id="s-lang"
              class="select"
              value={store.localLang}
              onchange={(e) => store.setLocalDevicePref({ language: (e.currentTarget as HTMLSelectElement).value })}
            >
              <option value="">Auto ({store.locale.toUpperCase()})</option>
              <option value="de">Deutsch</option>
              <option value="en">English</option>
            </select>
          </div>

          <div class="field-row">
            <label for="s-scale">{store.t('settings.device.scale')} ({Math.round(store.localUiScale * 100)}%)</label>
            <input
              id="s-scale"
              type="range"
              min="0.85"
              max="1.2"
              step="0.05"
              value={store.localUiScale}
              class="fl-slider"
              oninput={(e) => store.setLocalDevicePref({ uiScale: Number((e.currentTarget as HTMLInputElement).value) })}
            />
          </div>

          <div class="field-row">
            <label for="s-mark">{store.t('settings.device.markers')}</label>
            <select
              id="s-mark"
              class="select"
              value={store.localMarkerDensity}
              onchange={(e) =>
                store.setLocalDevicePref({
                  markerDensity: (e.currentTarget as HTMLSelectElement).value as MarkerDensity,
                })}
            >
              <option value="all">All</option>
              <option value="active">Active & Zoom</option>
              <option value="minimal">Minimal</option>
              <option value="off">Off</option>
            </select>
          </div>

          <div class="toggle-row">
            <span>{store.t('settings.device.motion')}</span>
            <button
              class="fl-switch"
              role="switch"
              aria-checked={store.localReducedMotion}
              onclick={() => store.setLocalDevicePref({ reducedMotion: !store.localReducedMotion })}
            >
              <span class="fl-switch-thumb"></span>
            </button>
          </div>

          <div class="toggle-row">
            <span>{store.t('settings.device.quick_bar')}</span>
            <button
              class="fl-switch"
              role="switch"
              aria-checked={store.localShowQuick}
              onclick={() => store.setLocalDevicePref({ showQuick: !store.localShowQuick })}
            >
              <span class="fl-switch-thumb"></span>
            </button>
          </div>

          <div class="toggle-row">
            <span>{store.t('settings.device.media_bar')}</span>
            <button
              class="fl-switch"
              role="switch"
              aria-checked={store.localShowMedia}
              onclick={() => store.setLocalDevicePref({ showMedia: !store.localShowMedia })}
            >
              <span class="fl-switch-thumb"></span>
            </button>
          </div>

          <div class="field-row">
            <label for="s-dname">{store.t('settings.device.name')}</label>
            <div class="inline-action">
              <input id="s-dname" class="input" bind:value={deviceName} placeholder="MacBook / iPhone" />
              <button class="btn" onclick={saveDeviceName}>{store.t('dash.save')}</button>
            </div>
          </div>
        </section>
      {/if}

      <!-- HOME ASSISTANT -->
      {#if tab === 'ha' && store.isAdmin}
        <section class="card stack">
          <div class="section-label">Home Assistant</div>
          <div class="gpu-strip">
            <div>
              <div class="gpu-val">
                {store.haStatus.state === 'connected' ? store.t('status.ha_ok') : store.t('status.ha_down')}
              </div>
              <div class="gpu-sub mono">
                {#if store.haInfo}
                  v{store.haInfo.version} · {store.t('status.entities', { count: store.haInfo.entity_count })}
                {/if}
              </div>
            </div>
            <span class="dot dot-{store.haStatus.state === 'connected' ? 'ok' : 'alert'}"></span>
          </div>

          {#if store.hubSettings?.addon}
            <p class="hint">{store.t('settings.ha.addon')}</p>
          {:else}
            <div class="field-row">
              <label for="ha-url">{store.t('settings.ha.url')}</label>
              <input id="ha-url" class="input" bind:value={haUrl} placeholder="http://homeassistant.local:8123" />
            </div>
            <div class="field-row">
              <label for="ha-tok">{store.t('settings.ha.token')}</label>
              <div class="inline-action">
                <input id="ha-tok" class="input" type="password" bind:value={haToken} placeholder="eyJ..." />
                <button
                  class="btn btn-primary"
                  disabled={!haUrl || !haToken}
                  onclick={() => store.send({ type: 'set_ha_credentials', url: haUrl, token: haToken })}
                >
                  {store.t('settings.ha.save_token')}
                </button>
              </div>
            </div>
            <hr class="sep" />
            <div class="field-row">
              <label for="ha-u">{store.t('settings.ha.username')}</label>
              <input id="ha-u" class="input" bind:value={haUser} />
            </div>
            <div class="field-row">
              <label for="ha-p">{store.t('settings.ha.password')}</label>
              <input id="ha-p" class="input" type="password" bind:value={haPass} />
            </div>
            {#if store.haLoginState?.state === 'need_mfa'}
              <div class="field-row">
                <label for="ha-mfa">{store.t('settings.ha.mfa')}</label>
                <div class="inline-action">
                  <input id="ha-mfa" class="input" bind:value={haMfa} />
                  <button class="btn btn-primary" onclick={() => store.send({ type: 'ha_login_mfa', code: haMfa })}>
                    OK
                  </button>
                </div>
              </div>
            {:else}
              <button
                class="btn"
                disabled={!haUrl || !haUser || !haPass}
                onclick={() =>
                  store.send({ type: 'ha_login', url: haUrl, username: haUser, password: haPass })}
              >
                {store.t('settings.ha.login')}
              </button>
            {/if}
          {/if}
        </section>
      {/if}

      <!-- HUB & DESIGN -->
      {#if tab === 'hub' && store.isAdmin && hubDraft}
        <section class="card stack">
          <div class="section-label">{store.t('settings.hub.theme_mode')}</div>
          <div class="segmented">
            {#each ['auto', 'dark', 'light'] as m}
              <button
                class:active={(hubDraft.theme || 'auto') === m}
                onclick={() => {
                  hubDraft!.theme = m;
                  hubDirty = true;
                }}
              >
                {store.t(`settings.hub.theme_mode.${m}`)}
              </button>
            {/each}
          </div>

          {#if store.themeSpec?.palettes?.length}
            <div class="theme-grid">
              {#each store.themeSpec.palettes as p (p.name + p.dark)}
                {@const sel = p.dark ? hubDraft.theme_dark === p.name : hubDraft.theme_light === p.name}
                <button
                  class="theme-card"
                  class:selected={sel}
                  onclick={() => {
                    if (p.dark) hubDraft!.theme_dark = p.name;
                    else hubDraft!.theme_light = p.name;
                    hubDirty = true;
                  }}
                >
                  <span
                    class="theme-preview"
                    style="background: {linearToHex(p.background)}; border-color: {linearToHex(p.edge)};"
                  >
                    <span class="theme-bar" style="background: {linearToHex(p.panel)};"></span>
                    <span class="theme-line" style="background: {linearToHex(p.edge)};"></span>
                  </span>
                  <span class="theme-name">{p.name}</span>
                </button>
              {/each}
            </div>
          {/if}

          <label class="btn btn-sm file-btn">
            <Icon name="upload" size={14} />
            {store.t('settings.hub.theme_import')}
            <input type="file" accept=".toml" onchange={onThemeImport} hidden />
          </label>
        </section>

        {#if (hubDraft.houses?.length ?? 0) > 0}
          <section class="card stack">
            <div class="field-row">
              <label for="s-house">{store.t('settings.hub.house')}</label>
              <select
                id="s-house"
                class="select"
                value={hubDraft.house ?? ''}
                onchange={(e) => store.send({ type: 'select_house', stem: (e.currentTarget as HTMLSelectElement).value })}
              >
                {#each hubDraft.houses as h}
                  <option value={h}>{h}</option>
                {/each}
              </select>
            </div>
          </section>
        {/if}

        <section class="card stack">
          <div class="section-label">{store.t('settings.hub.alerts')}</div>
          <div class="triple-grid">
            <div class="field-row">
              <label for="a-open">{store.t('settings.hub.alert_open')}</label>
              <input
                id="a-open"
                class="input mono"
                type="number"
                min="1"
                max="1440"
                bind:value={hubDraft.alerts.open_min}
                oninput={() => (hubDirty = true)}
              />
            </div>
            <div class="field-row">
              <label for="a-unav">{store.t('settings.hub.alert_unavail')}</label>
              <input
                id="a-unav"
                class="input mono"
                type="number"
                min="1"
                max="1440"
                bind:value={hubDraft.alerts.unavailable_min}
                oninput={() => (hubDirty = true)}
              />
            </div>
            <div class="field-row">
              <label for="a-batt">{store.t('settings.hub.alert_battery')}</label>
              <input
                id="a-batt"
                class="input mono"
                type="number"
                min="1"
                max="100"
                bind:value={hubDraft.alerts.battery_pct}
                oninput={() => (hubDirty = true)}
              />
            </div>
          </div>
        </section>

        <section class="card stack">
          <div class="section-label">{store.t('settings.hub.tts')}</div>
          <div class="inline-action">
            <select
              class="select"
              value={hubDraft.tts_engine ?? ''}
              onchange={(e) => {
                hubDraft!.tts_engine = (e.currentTarget as HTMLSelectElement).value || null;
                hubDirty = true;
              }}
            >
              <option value="">Auto</option>
              {#each hubDraft.tts_voices as v}
                <option value={v.engine}>{v.engine}</option>
              {/each}
            </select>
            <button class="btn" onclick={() => store.send({ type: 'test_announce' })}>
              {store.t('settings.hub.tts_test')}
            </button>
          </div>
        </section>
      {/if}

      <!-- CONNECTED DEVICES -->
      {#if tab === 'devices' && store.isAdmin}
        <section class="card stack">
          <div class="section-label">{store.t('settings.devices.pair')}</div>
          <div class="inline-action">
            <select class="select" bind:value={pairRole} style="max-width: 180px;">
              <option value="viewer">Viewer</option>
              <option value="controller">Controller</option>
              <option value="admin">Admin</option>
            </select>
            <button class="btn btn-primary" onclick={() => store.send({ type: 'issue_code', role: pairRole })}>
              {store.t('settings.devices.pair')}
            </button>
          </div>
          {#if store.pairCode}
            <div class="pair-box">
              <div class="pair-code mono">{store.pairCode.code}</div>
              <div class="pair-meta mono">
                {store.pairCode.role.toUpperCase()} · {new Date(store.pairCode.expires_ms).toLocaleTimeString()}
              </div>
            </div>
          {/if}
        </section>

        <section class="card stack">
          <div class="section-label">{store.t('settings.tab.devices')}</div>
          {#each store.profiles as prof (JSON.stringify(prof.key))}
            <div class="list-row">
              <span class="dot" class:dot-ok={prof.online} class:dot-dim={!prof.online}></span>
              <div class="list-info">
                <div class="list-title">{prof.name || prof.kind}</div>
                <div class="list-sub mono">
                  {prof.role} · {prof.kind}{prof.first_user ? ` · ${prof.first_user}` : ''}
                </div>
              </div>
              <div class="row-btns">
                <button class="btn btn-sm" onclick={() => deviceAction(prof.key, 'identify')}>
                  {store.t('settings.devices.identify')}
                </button>
                <button class="btn btn-sm" onclick={() => deviceAction(prof.key, 'reload')}>
                  {store.t('settings.devices.reload')}
                </button>
                <button class="btn btn-sm btn-danger" onclick={() => deviceAction(prof.key, 'remove')}>
                  {store.t('settings.devices.revoke')}
                </button>
              </div>
            </div>
          {/each}
        </section>
      {/if}

      <!-- BACKUPS -->
      {#if tab === 'backups' && store.isAdmin}
        <section class="card stack">
          <div class="section-label">{store.t('settings.tab.backups')}</div>
          {#each store.backups as b (b.name)}
            <div class="list-row">
              <div class="list-info">
                <div class="list-title mono">{b.name}</div>
                <div class="list-sub mono">
                  {b.kind} · {(b.bytes / 1024).toFixed(1)} KiB · {new Date(b.unix_ms).toLocaleString()}
                </div>
              </div>
              <button
                class="btn btn-sm"
                onclick={() =>
                  store.confirm({
                    title: store.t('settings.backups.restore'),
                    message: store.t('settings.backups.confirm', { name: b.name }),
                    danger: true,
                    onConfirm: () => store.send({ type: 'restore_backup', name: b.name }),
                  })}
              >
                {store.t('settings.backups.restore')}
              </button>
            </div>
          {/each}
        </section>
      {/if}

      <!-- BUNDLE -->
      {#if tab === 'bundle' && store.isAdmin}
        <section class="card stack">
          <div class="section-label">{store.t('settings.tab.bundle')}</div>
          <div class="toggle-row">
            <span>{store.t('settings.bundle.export_secrets')}</span>
            <button
              class="fl-switch"
              role="switch"
              aria-checked={bundleWithSecrets}
              onclick={() => (bundleWithSecrets = !bundleWithSecrets)}
            >
              <span class="fl-switch-thumb"></span>
            </button>
          </div>
          <div class="inline-action">
            <button
              class="btn btn-primary"
              onclick={() => store.send({ type: 'export_bundle', with_secrets: bundleWithSecrets })}
            >
              <Icon name="download" size={14} />
              {store.t('settings.bundle.export')}
            </button>
            <label class="btn file-btn">
              <Icon name="upload" size={14} />
              {store.t('settings.bundle.import')}
              <input type="file" accept=".floorlight,.zip" onchange={onBundleFile} hidden />
            </label>
          </div>

          {#if store.bundlePreview}
            <div class="preview-box mono">
              <div>App: {store.bundlePreview.app_version}</div>
              <div>Houses: {store.bundlePreview.houses_new.join(', ') || '—'}</div>
              <div>Themes: {store.bundlePreview.themes_new.join(', ') || '—'}</div>
              <button class="btn btn-primary" style="margin-top: 10px;" onclick={applyBundle}>
                {store.t('settings.bundle.apply')}
              </button>
            </div>
          {/if}
        </section>
      {/if}
    </div>
  </div>
</div>

{#if hubDirty}
  <div class="dirty-bar glass">
    <span>{store.t('settings.unsaved')}</span>
    <div class="row-btns">
      <button class="btn btn-sm" onclick={discardHubSettings}>{store.t('settings.discard')}</button>
      <button class="btn btn-sm btn-primary" onclick={saveHubSettings}>{store.t('settings.save')}</button>
    </div>
  </div>
{/if}

<style>
  .settings-layout {
    display: grid;
    grid-template-columns: 210px 1fr;
    gap: 20px;
    max-width: 980px;
    margin: 0 auto;
  }
  .sidenav {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .side-item {
    border: 0;
    border-radius: var(--r-sm);
    padding: 9px 12px;
    background: transparent;
    color: var(--dim);
    font-size: 13.5px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
  }
  .side-item:hover {
    background: var(--hover);
    color: var(--text);
  }
  .side-item.active {
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--border);
  }
  .settings-main {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-width: 0;
  }
  .stack {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .gpu-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .gpu-val {
    font-size: 14px;
    font-weight: 600;
  }
  .gpu-sub {
    font-size: 11.5px;
    color: var(--dim);
    margin-top: 2px;
  }
  .badge-ok {
    padding: 4px 8px;
    border-radius: var(--r-pill);
    background: color-mix(in oklab, var(--ok) 15%, var(--surface));
    color: var(--ok);
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }
  .field-row {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .field-row label {
    font-size: 12.5px;
    color: var(--dim);
    font-weight: 500;
  }
  .toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 13.5px;
  }
  .inline-action {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .inline-action .input,
  .inline-action .select {
    flex: 1;
    min-width: 160px;
  }
  .triple-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    gap: 10px;
  }
  .theme-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(126px, 1fr));
    gap: 8px;
  }
  .theme-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-radius: var(--r-sm);
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    cursor: pointer;
    text-align: left;
  }
  .theme-card.selected {
    border-color: var(--edge);
    box-shadow: 0 0 0 1px var(--edge);
  }
  .theme-preview {
    height: 44px;
    border-radius: var(--r-xs);
    border: 1.5px solid;
    position: relative;
    overflow: hidden;
  }
  .theme-bar {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 10px;
  }
  .theme-line {
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 10px;
    height: 2px;
    border-radius: 2px;
  }
  .theme-name {
    font-size: 12px;
    font-weight: 500;
  }
  .file-btn {
    width: fit-content;
  }
  .pair-box {
    padding: 14px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--border-strong);
    text-align: center;
  }
  .pair-code {
    font-size: 30px;
    font-weight: 600;
    letter-spacing: 0.24em;
  }
  .pair-meta {
    font-size: 11.5px;
    color: var(--dim);
    margin-top: 4px;
  }
  .list-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 0;
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .list-row:last-child {
    border-bottom: 0;
  }
  .list-info {
    flex: 1;
    min-width: 160px;
  }
  .list-title {
    font-size: 13.5px;
    font-weight: 500;
  }
  .list-sub {
    font-size: 11.5px;
    color: var(--dim);
  }
  .row-btns {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .hint {
    margin: 0;
    font-size: 13px;
    color: var(--dim);
  }
  .sep {
    border: 0;
    border-top: 1px solid var(--border);
    margin: 4px 0;
  }
  .preview-box {
    padding: 12px;
    border-radius: var(--r-sm);
    background: var(--surface);
    border: 1px solid var(--border);
    font-size: 12px;
  }
  .dirty-bar {
    position: fixed;
    left: 50%;
    bottom: calc(20px + var(--safe-bottom));
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 14px;
    border-radius: var(--r-pill);
    box-shadow: var(--shadow-lg);
    font-size: 13px;
    z-index: 60;
  }

  @media (max-width: 760px) {
    .settings-layout {
      grid-template-columns: 1fr;
    }
    .sidenav {
      flex-direction: row;
      overflow-x: auto;
      padding-bottom: 4px;
    }
    .side-item {
      white-space: nowrap;
    }
    .dirty-bar {
      bottom: calc(var(--tabbar-h) + 12px + var(--safe-bottom));
    }
  }
</style>
