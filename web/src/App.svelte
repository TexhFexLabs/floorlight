<script lang="ts">
  import { onMount } from 'svelte';
  import { store } from './lib/store.svelte';
  import Header from './components/Header.svelte';
  import TabBar from './components/TabBar.svelte';
  import SceneStage from './components/SceneStage.svelte';
  import DetailDrawer from './components/panel/DetailDrawer.svelte';
  import CommandPalette from './components/CommandPalette.svelte';
  import ToastHost from './components/ToastHost.svelte';
  import ConfirmDialog from './components/ConfirmDialog.svelte';

  onMount(() => {
    store.start();
    const boot = document.getElementById('fl-boot');
    if (boot) {
      boot.style.opacity = '0';
      window.setTimeout(() => boot.remove(), 220);
    }
    return () => store.destroy();
  });

  // Route-based lazy chunks (0 bytes on first load!)
  const dashboardMod = $derived(store.page === 'dashboard' ? import('./pages/DashboardPage.svelte') : null);
  const devicesMod = $derived(store.page === 'devices' ? import('./pages/DevicesPage.svelte') : null);
  const settingsMod = $derived(store.page === 'settings' ? import('./pages/SettingsPage.svelte') : null);
  const editorMod = $derived(store.page === 'editor' ? import('./pages/EditorPage.svelte') : null);
</script>

<Header />

{#if !store.wsConnected}
  <div class="conn-banner" role="status">
    <span class="dot dot-warn"></span>
    <span>{store.t('status.offline_banner')}</span>
  </div>
{/if}

<main class="app-main">
  <!-- Persistent 3D stage: strictly paused (0 FPS) when hidden on 2D pages -->
  <SceneStage />
  <DetailDrawer />

  {#if dashboardMod}
    {#await dashboardMod then m}
      <m.default />
    {/await}
  {:else if devicesMod}
    {#await devicesMod then m}
      <m.default />
    {/await}
  {:else if settingsMod}
    {#await settingsMod then m}
      <m.default />
    {/await}
  {:else if editorMod}
    {#await editorMod then m}
      <m.default />
    {/await}
  {/if}
</main>

<TabBar />
<CommandPalette />
<ToastHost />
<ConfirmDialog />

{#if store.identifyBanner}
  <div class="identify-overlay">
    <div class="id-card">
      <div class="id-name">{store.profileField('name') || store.ownDevice?.name || 'floorlight'}</div>
      <div class="id-sub mono">{store.role.toUpperCase()}</div>
    </div>
  </div>
{/if}

<style>
  .app-main {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .conn-banner {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 6px 12px;
    background: color-mix(in oklab, var(--warn) 14%, var(--surface));
    border-bottom: 1px solid color-mix(in oklab, var(--warn) 32%, transparent);
    color: var(--warn);
    font-size: 12.5px;
    font-weight: 500;
    flex-shrink: 0;
    z-index: 50;
  }
  .identify-overlay {
    position: fixed;
    inset: 0;
    z-index: 200;
    background: rgba(0, 0, 0, 0.85);
    backdrop-filter: blur(16px);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .id-card {
    text-align: center;
    padding: 36px 52px;
    border-radius: var(--r-lg);
    border: 2px solid var(--edge);
    background: var(--panel);
  }
  .id-name {
    font-size: 36px;
    font-weight: 600;
  }
  .id-sub {
    margin-top: 8px;
    color: var(--dim);
  }
</style>
