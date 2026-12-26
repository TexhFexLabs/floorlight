<script lang="ts">
  import { store } from '../lib/store.svelte';
  import type { IconName } from '../lib/icons';
  import Icon from './Icon.svelte';

  interface SearchEntry {
    id: string;
    group: 'pages' | 'rooms' | 'devices' | 'actions';
    label: string;
    sub?: string;
    icon: IconName;
    active?: boolean;
    run: () => void;
  }

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);
  let query = $state('');
  let selectedIdx = $state(0);

  $effect(() => {
    if (!dialogEl) return;
    if (store.searchOpen) {
      query = '';
      selectedIdx = 0;
      if (!dialogEl.open) dialogEl.showModal();
      queueMicrotask(() => inputEl?.focus());
    } else if (dialogEl.open) {
      dialogEl.close();
    }
  });

  const allEntries = $derived.by<SearchEntry[]>(() => {
    const _v = store.entityVersion;
    void _v;
    const list: SearchEntry[] = [
      { id: 'p:home', group: 'pages', label: store.t('nav.home'), icon: 'home', run: () => (store.page = 'home') },
      { id: 'p:dash', group: 'pages', label: store.t('nav.dashboard'), icon: 'dashboard', run: () => (store.page = 'dashboard') },
      { id: 'p:dev', group: 'pages', label: store.t('nav.devices'), icon: 'devices', run: () => (store.page = 'devices') },
      { id: 'p:set', group: 'pages', label: store.t('nav.settings'), icon: 'settings', run: () => (store.page = 'settings') },
    ];
    if (store.isAdmin) {
      list.push({
        id: 'p:edit',
        group: 'pages',
        label: store.t('nav.editor'),
        icon: 'editor',
        run: () => (store.page = 'editor'),
      });
    }
    if (store.house) {
      for (const floor of store.house.floors) {
        for (const room of floor.rooms) {
          list.push({
            id: `r:${room.id}`,
            group: 'rooms',
            label: room.name,
            sub: floor.name,
            icon: 'home',
            run: () => {
              store.page = 'home';
              store.selectRoom(room.id);
            },
          });
        }
        for (const obj of floor.objects) {
          if (!obj.entity && !obj.server && !obj.station) continue;
          const label = obj.entity ? store.friendlyName(obj.entity, obj.id) : obj.id;
          const dom = obj.entity?.split('.')[0] ?? '';
          const icon: IconName =
            dom === 'light'
              ? 'light'
              : dom === 'media_player'
                ? 'speaker'
                : dom === 'camera'
                  ? 'camera'
                  : dom === 'climate'
                    ? 'thermometer'
                    : dom === 'lock'
                      ? 'lock'
                      : obj.server
                        ? 'server'
                        : 'power';
          list.push({
            id: `o:${obj.id}`,
            group: 'devices',
            label,
            sub: obj.entity ?? floor.name,
            icon,
            active: obj.entity ? store.isEntityOn(obj.entity) : false,
            run: () => {
              store.page = 'home';
              store.selectObject(obj.id);
            },
          });
        }
      }
      for (const trig of store.house.triggers ?? []) {
        list.push({
          id: `t:${trig}`,
          group: 'actions',
          label: store.friendlyName(trig),
          sub: trig,
          icon: 'zap',
          run: () => store.toggleEntity(trig),
        });
      }
    }
    return list;
  });

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return allEntries.slice(0, 20);
    return allEntries
      .filter((e) => e.label.toLowerCase().includes(q) || (e.sub?.toLowerCase().includes(q) ?? false))
      .slice(0, 24);
  });

  function runEntry(entry: SearchEntry) {
    store.searchOpen = false;
    entry.run();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      selectedIdx = Math.min(filtered.length - 1, selectedIdx + 1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      selectedIdx = Math.max(0, selectedIdx - 1);
    } else if (e.key === 'Enter' && filtered[selectedIdx]) {
      e.preventDefault();
      runEntry(filtered[selectedIdx]);
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      store.searchOpen = !store.searchOpen;
    }
  }}
/>

<dialog
  bind:this={dialogEl}
  class="fl-dialog cmd-dialog"
  onclose={() => (store.searchOpen = false)}
  onclick={(e) => {
    if (e.target === dialogEl) store.searchOpen = false;
  }}
>
  <div class="cmd-head">
    <Icon name="search" size={16} />
    <input
      bind:this={inputEl}
      bind:value={query}
      onkeydown={onKeydown}
      placeholder={store.t('cmd.placeholder')}
      class="cmd-input"
      type="search"
      autocomplete="off"
    />
    <kbd class="esc mono">ESC</kbd>
  </div>

  <div class="cmd-list" role="listbox">
    {#if filtered.length === 0}
      <div class="cmd-empty">{store.t('cmd.empty')}</div>
    {:else}
      {#each filtered as entry, i (entry.id)}
        <button
          class="cmd-item"
          class:selected={i === selectedIdx}
          role="option"
          aria-selected={i === selectedIdx}
          onmouseenter={() => (selectedIdx = i)}
          onclick={() => runEntry(entry)}
        >
          <span class="cmd-icon" class:lit={entry.active}>
            <Icon name={entry.icon} size={15} />
          </span>
          <span class="cmd-label">{entry.label}</span>
          {#if entry.sub}
            <span class="cmd-sub mono">{entry.sub}</span>
          {/if}
        </button>
      {/each}
    {/if}
  </div>
</dialog>

<style>
  .cmd-dialog {
    margin-top: 12vh;
  }
  .cmd-head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--border);
    color: var(--dim);
  }
  .cmd-input {
    flex: 1;
    border: 0;
    background: transparent;
    color: var(--text);
    font-size: 14.5px;
    outline: none;
  }
  .esc {
    font-size: 10.5px;
    padding: 2px 6px;
    border-radius: 4px;
    border: 1px solid var(--border);
    color: var(--faint);
  }
  .cmd-list {
    max-height: 52dvh;
    overflow-y: auto;
    padding: 6px;
  }
  .cmd-empty {
    padding: 24px;
    text-align: center;
    color: var(--dim);
    font-size: 13px;
  }
  .cmd-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text);
    cursor: pointer;
    text-align: left;
  }
  .cmd-item.selected {
    background: var(--active);
  }
  .cmd-icon {
    width: 26px;
    height: 26px;
    border-radius: var(--r-xs);
    background: var(--surface);
    color: var(--dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .cmd-icon.lit {
    color: var(--glow);
    background: color-mix(in oklab, var(--glow) 15%, var(--surface));
  }
  .cmd-label {
    font-size: 13.5px;
    font-weight: 500;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cmd-sub {
    font-size: 11.5px;
    color: var(--faint);
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
