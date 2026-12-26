<script lang="ts">
  import { SHORTCUT_SEARCH } from '../lib/i18n';
  import { linearToHex } from '../lib/theme';
  import { store } from '../lib/store.svelte';
  import type { PageId } from '../lib/types';
  import Icon from './Icon.svelte';

  let openMenu = $state<'alerts' | 'theme' | 'status' | 'house' | null>(null);

  const navItems = $derived<{ id: PageId; label: string }[]>([
    { id: 'home', label: store.t('nav.home') },
    { id: 'dashboard', label: store.t('nav.dashboard') },
    { id: 'devices', label: store.t('nav.devices') },
    ...(store.isAdmin ? [{ id: 'editor' as PageId, label: store.t('nav.editor') }] : []),
  ]);

  const statusTone = $derived.by(() => {
    if (!store.wsConnected) return 'alert';
    if (store.haStatus.state === 'connected') return 'ok';
    if (store.haStatus.state === 'connecting' || store.haStatus.state === 'reconnecting') return 'warn';
    return 'alert';
  });

  const critAlerts = $derived(store.alerts.filter((a) => a.severity === 'critical').length);

  function toggleMenu(name: 'alerts' | 'theme' | 'status' | 'house') {
    openMenu = openMenu === name ? null : name;
    if (name === 'house' && store.isAdmin && !store.hubSettings) {
      store.send({ type: 'get_hub_settings' });
    }
  }

  function closeMenus() {
    openMenu = null;
  }

  function setPage(p: PageId) {
    store.page = p;
    closeMenus();
  }

  function selectAlert(a: (typeof store.alerts)[number]) {
    closeMenus();
    if (a.object) {
      store.page = 'home';
      store.selectObject(a.object);
    } else if (a.server) {
      store.page = 'dashboard';
    } else {
      store.page = 'devices';
    }
  }

  function setThemeMode(mode: 'auto' | 'dark' | 'light') {
    store.setLocalDevicePref({ themeMode: mode });
  }

  function pickPalette(name: string, dark: boolean) {
    if (dark) {
      store.setLocalDevicePref({ themeMode: 'dark', themeDark: name });
    } else {
      store.setLocalDevicePref({ themeMode: 'light', themeLight: name });
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape') closeMenus();
  }}
/>

{#if openMenu}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop-click" onclick={closeMenus}></div>
{/if}

<header class="fl-header">
  <div class="left">
    <button
      class="brand-btn"
      onclick={() => (store.hubSettings?.houses?.length ?? 0) > 1 ? toggleMenu('house') : setPage('home')}
      title={store.house?.name || 'floorlight'}
    >
      <svg class="brand-mark" viewBox="0 0 32 32" fill="none" aria-hidden="true">
        <rect x="4" y="4" width="24" height="24" rx="6" stroke="currentColor" stroke-width="1.8" opacity="0.32" />
        <path d="M10 19.5L16 10.5L22 19.5" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
        <circle cx="16" cy="20.5" r="2.2" fill="currentColor" />
      </svg>
      <span class="brand-name">{store.house?.name || 'floorlight'}</span>
      {#if (store.hubSettings?.houses?.length ?? 0) > 1}
        <Icon name="chevronDown" size={13} />
      {/if}
    </button>

    <nav class="nav-tabs" aria-label="Primary">
      {#each navItems as item (item.id)}
        <button
          class="nav-tab"
          class:active={store.page === item.id}
          aria-current={store.page === item.id ? 'page' : undefined}
          onclick={() => setPage(item.id)}
        >
          {item.label}
        </button>
      {/each}
    </nav>
  </div>

  <div class="right">
    <button
      class="search-trigger"
      onclick={() => {
        closeMenus();
        store.searchOpen = true;
      }}
      title={store.t('nav.search')}
    >
      <Icon name="search" size={14} />
      <span class="search-label">{store.t('nav.search')}</span>
      <kbd class="kbd mono">{SHORTCUT_SEARCH}</kbd>
    </button>

    <button
      class="icon-btn"
      onclick={() => toggleMenu('status')}
      title={store.wsConnected ? store.t('status.connected') : store.t('status.disconnected')}
      aria-label="Connection status"
    >
      <span class="dot dot-{statusTone}"></span>
    </button>

    <button
      class="icon-btn"
      onclick={() => toggleMenu('alerts')}
      title={store.t('alerts.title')}
      aria-label={store.t('alerts.title')}
    >
      <Icon name="bell" size={16} />
      {#if store.alerts.length > 0}
        <span class="badge" class:crit={critAlerts > 0}>{store.alerts.length}</span>
      {/if}
    </button>

    <button
      class="icon-btn"
      onclick={() => toggleMenu('theme')}
      title={store.t('settings.hub.theme_mode')}
      aria-label="Theme"
    >
      <Icon name={store.palette.dark ? 'moon' : 'sun'} size={16} />
    </button>

    <button
      class="icon-btn"
      class:active={store.page === 'settings'}
      onclick={() => setPage('settings')}
      title={store.t('nav.settings')}
      aria-label={store.t('nav.settings')}
    >
      <Icon name="settings" size={16} />
    </button>
  </div>
</header>

{#if openMenu === 'house' && store.hubSettings}
  <div class="fl-popover pop-left">
    <div class="pop-title">{store.t('settings.hub.house')}</div>
    {#each store.hubSettings.houses as stem (stem)}
      <button
        class="pop-item"
        class:selected={store.hubSettings.house === stem}
        onclick={() => {
          store.send({ type: 'select_house', stem });
          closeMenus();
        }}
      >
        <span>{stem}</span>
        {#if store.hubSettings.house === stem}
          <Icon name="check" size={14} />
        {/if}
      </button>
    {/each}
  </div>
{/if}

{#if openMenu === 'status'}
  <div class="fl-popover pop-right">
    <div class="pop-title">{store.t('status.connected')}</div>
    <div class="status-row">
      <span class="dot dot-{statusTone}"></span>
      <div>
        <div class="status-main">
          {store.haStatus.state === 'connected' ? store.t('status.ha_ok') : store.t('status.ha_down')}
        </div>
        <div class="status-sub mono">
          {#if store.haInfo}
            HA {store.haInfo.version} · {store.t('status.entities', { count: store.haInfo.entity_count })}
          {:else if store.totalEntityCount > 0}
            {store.t('status.entities', { count: store.totalEntityCount })}
          {/if}
        </div>
      </div>
    </div>
    <div class="status-meta mono">
      <span>{store.hubVersion ? store.t('status.hub_version', { version: store.hubVersion }) : 'Hub'}</span>
      <span>{store.rendererStats.quality.toUpperCase()} · {store.rendererStats.dpr.toFixed(1)}×</span>
    </div>
  </div>
{/if}

{#if openMenu === 'alerts'}
  <div class="fl-popover pop-right alerts-pop">
    <div class="pop-title">{store.t('alerts.title')}</div>
    {#if store.alerts.length === 0}
      <div class="pop-empty">{store.t('alerts.empty')}</div>
    {:else}
      {#each store.alerts as a (a.key)}
        <button class="alert-row" onclick={() => selectAlert(a)}>
          <span class="dot dot-{a.severity === 'critical' ? 'alert' : a.severity === 'warning' ? 'warn' : 'ok'}"></span>
          <div class="alert-body">
            <div class="alert-name">{store.friendlyName(a.entity)}</div>
            <div class="alert-sub">
              {#if a.rule === 'battery' && a.value !== null}
                {store.t('alerts.battery', { val: Math.round(a.value) })}
              {:else if a.rule === 'threshold' && a.value !== null}
                {store.t('alerts.threshold', { val: Math.round(a.value) })}
              {:else}
                {a.rule}
              {/if}
            </div>
          </div>
          <Icon name="chevronRight" size={14} />
        </button>
      {/each}
    {/if}
  </div>
{/if}

{#if openMenu === 'theme'}
  <div class="fl-popover pop-right theme-pop">
    <div class="pop-title">{store.t('settings.hub.theme_mode')}</div>
    <div class="segmented mode-seg">
      {#each ['auto', 'dark', 'light'] as m}
        <button
          class:active={(store.localThemeMode || 'auto') === m}
          onclick={() => setThemeMode(m as 'auto' | 'dark' | 'light')}
        >
          {store.t(`settings.hub.theme_mode.${m}`)}
        </button>
      {/each}
    </div>
    {#if store.themeSpec?.palettes?.length}
      <div class="swatch-grid">
        {#each store.themeSpec.palettes as p (p.name + p.dark)}
          <button
            class="swatch"
            class:selected={store.palette.name === p.name && store.palette.dark === p.dark}
            onclick={() => pickPalette(p.name, p.dark)}
          >
            <span
              class="swatch-dot"
              style="background: {linearToHex(p.background)}; border-color: {linearToHex(p.edge)};"
            ></span>
            <span class="swatch-name">{p.name}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .backdrop-click {
    position: fixed;
    inset: 0;
    z-index: 80;
  }
  .fl-header {
    height: calc(var(--header-h) + var(--safe-top));
    padding: var(--safe-top) clamp(10px, 2vw, 18px) 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
    z-index: 60;
  }
  .left,
  .right {
    display: flex;
    align-items: center;
    gap: 6px;
    height: var(--header-h);
    min-width: 0;
  }
  .brand-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 8px 0 4px;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text);
    font-weight: 600;
    font-size: 14px;
    cursor: pointer;
    min-width: 0;
    transition: background var(--t-fast) var(--ease);
  }
  .brand-btn:hover {
    background: var(--hover);
  }
  .brand-mark {
    width: 22px;
    height: 22px;
    flex-shrink: 0;
  }
  .brand-name {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 150px;
  }
  .nav-tabs {
    display: flex;
    align-items: stretch;
    height: 100%;
    margin-left: 8px;
    gap: 2px;
  }
  .nav-tab {
    position: relative;
    display: inline-flex;
    align-items: center;
    padding: 0 11px;
    border: 0;
    background: transparent;
    color: var(--dim);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: color var(--t-fast) var(--ease);
  }
  .nav-tab:hover {
    color: var(--text);
  }
  .nav-tab.active {
    color: var(--text);
  }
  .nav-tab.active::after {
    content: '';
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 0;
    height: 2px;
    border-radius: 2px 2px 0 0;
    background: var(--text);
  }
  .search-trigger {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 8px 0 10px;
    border-radius: var(--r-sm);
    border: 1px solid var(--border);
    background: var(--panel);
    color: var(--dim);
    font-size: 12.5px;
    cursor: pointer;
    transition: border-color var(--t-fast) var(--ease), color var(--t-fast) var(--ease);
  }
  .search-trigger:hover {
    border-color: var(--border-strong);
    color: var(--text);
  }
  .kbd {
    font-size: 10.5px;
    padding: 1px 5px;
    border-radius: 4px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--dim);
  }
  .icon-btn {
    position: relative;
    width: 32px;
    height: 32px;
    border-radius: var(--r-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease), color var(--t-fast) var(--ease);
  }
  .icon-btn:hover,
  .icon-btn.active {
    background: var(--hover);
    color: var(--text);
  }
  .badge {
    position: absolute;
    top: 2px;
    right: 2px;
    min-width: 15px;
    height: 15px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--warn);
    color: #000;
    font-size: 10px;
    font-weight: 700;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .badge.crit {
    background: var(--alert);
    color: #fff;
  }
  .pop-left {
    top: calc(var(--header-h) + var(--safe-top) + 6px);
    left: 12px;
  }
  .pop-right {
    top: calc(var(--header-h) + var(--safe-top) + 6px);
    right: 12px;
  }
  .pop-title {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
    padding: 6px 8px;
  }
  .pop-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 7px 9px;
    border: 0;
    border-radius: var(--r-xs);
    background: transparent;
    color: var(--text);
    font-size: 13px;
    cursor: pointer;
  }
  .pop-item:hover,
  .pop-item.selected {
    background: var(--hover);
  }
  .pop-empty {
    padding: 12px 10px;
    font-size: 12.5px;
    color: var(--dim);
  }
  .status-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 6px 8px 10px;
  }
  .status-row .dot {
    margin-top: 5px;
  }
  .status-main {
    font-size: 13px;
    font-weight: 500;
  }
  .status-sub {
    font-size: 11.5px;
    color: var(--dim);
    margin-top: 2px;
  }
  .status-meta {
    display: flex;
    justify-content: space-between;
    padding: 8px 8px 4px;
    border-top: 1px solid var(--border);
    font-size: 11px;
    color: var(--faint);
  }
  .alerts-pop {
    width: 300px;
    max-height: 360px;
    overflow-y: auto;
  }
  .alert-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    border: 0;
    border-radius: var(--r-xs);
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .alert-row:hover {
    background: var(--hover);
  }
  .alert-body {
    flex: 1;
    min-width: 0;
  }
  .alert-name {
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .alert-sub {
    font-size: 11.5px;
    color: var(--dim);
  }
  .theme-pop {
    width: 268px;
  }
  .mode-seg {
    width: 100%;
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    margin-bottom: 8px;
  }
  .swatch-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
    max-height: 220px;
    overflow-y: auto;
  }
  .swatch {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 8px;
    border-radius: var(--r-xs);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text);
    font-size: 12px;
    cursor: pointer;
    text-align: left;
  }
  .swatch:hover {
    background: var(--hover);
  }
  .swatch.selected {
    background: var(--active);
    border-color: var(--border-strong);
  }
  .swatch-dot {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 2px solid;
    flex-shrink: 0;
  }
  .swatch-name {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  @media (max-width: 900px) {
    .search-label {
      display: none;
    }
  }
  @media (max-width: 760px) {
    .nav-tabs {
      display: none;
    }
    .kbd {
      display: none;
    }
  }
</style>
