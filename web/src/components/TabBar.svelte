<script lang="ts">
  import { store } from '../lib/store.svelte';
  import type { IconName } from '../lib/icons';
  import type { PageId } from '../lib/types';
  import Icon from './Icon.svelte';

  const tabs = $derived<{ id: PageId; label: string; icon: IconName }[]>([
    { id: 'home', label: store.t('nav.home'), icon: 'home' },
    { id: 'dashboard', label: store.t('nav.dashboard'), icon: 'dashboard' },
    { id: 'devices', label: store.t('nav.devices'), icon: 'devices' },
    { id: 'settings', label: store.t('nav.settings'), icon: 'settings' },
  ]);
</script>

<nav class="tabbar" aria-label="Mobile Navigation">
  {#each tabs as tab (tab.id)}
    <button
      class="tab"
      class:active={store.page === tab.id}
      aria-current={store.page === tab.id ? 'page' : undefined}
      onclick={() => (store.page = tab.id)}
    >
      <Icon name={tab.icon} size={20} />
      <span>{tab.label}</span>
    </button>
  {/each}
</nav>

<style>
  .tabbar {
    display: none;
  }
  @media (max-width: 760px) {
    .tabbar {
      position: fixed;
      left: 0;
      right: 0;
      bottom: 0;
      height: calc(var(--tabbar-h) + var(--safe-bottom));
      padding: 6px 8px calc(6px + var(--safe-bottom));
      display: grid;
      grid-template-columns: repeat(4, 1fr);
      background: var(--glass);
      backdrop-filter: blur(18px) saturate(150%);
      -webkit-backdrop-filter: blur(18px) saturate(150%);
      border-top: 1px solid var(--border);
      z-index: 55;
    }
    .tab {
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      gap: 3px;
      border: 0;
      background: transparent;
      color: var(--dim);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      border-radius: var(--r-sm);
    }
    .tab.active {
      color: var(--text);
    }
  }
</style>
