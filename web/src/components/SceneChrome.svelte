<script lang="ts">
  import { store } from '../lib/store.svelte';
  import type { CutawayMode, HeatmapMode } from '../lib/types';
  import Icon from './Icon.svelte';

  let openTool = $state<'walls' | 'heat' | 'layers' | null>(null);

  const floors = $derived(store.house?.floors ?? []);

  // Quick access items: hub quickList + house triggers (deduplicated, max 8)
  const quickItems = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    const raw = [...store.quickList, ...(store.house?.triggers ?? [])];
    const seen = new Set<string>();
    const list: string[] = [];
    for (const id of raw) {
      if (!seen.has(id) && list.length < 8) {
        seen.add(id);
        list.push(id);
      }
    }
    return list;
  });

  // Active playing media player for compact media pill
  const activePlayer = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    if (!store.localShowMedia) return null;
    for (const [id, st] of Object.entries(store.entities)) {
      if (id.startsWith('media_player.') && (st.state === 'playing' || st.state === 'paused')) {
        return { id, st };
      }
    }
    return null;
  });

  function toggleTool(t: 'walls' | 'heat' | 'layers') {
    openTool = openTool === t ? null : t;
  }

  function focusMediaPlayer(entityId: string) {
    if (store.house) {
      for (const f of store.house.floors) {
        const hit = f.objects.find((o) => o.entity === entityId);
        if (hit) {
          store.selectObject(hit.id);
          return;
        }
      }
    }
    store.toggleEntity(entityId);
  }
</script>

{#if openTool}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="tool-backdrop" onclick={() => (openTool = null)}></div>
{/if}

<!-- Floating Camera & Layer Stack (vertical left on desktop, compact horizontal top-right on phone) -->
<div class="tool-stack glass">
  <button class="tool-btn desktop-only" onclick={() => store.triggerCamera('zoomIn')} title={store.t('scene.zoom_in')}>
    <Icon name="plus" size={15} />
  </button>
  <button class="tool-btn desktop-only" onclick={() => store.triggerCamera('zoomOut')} title={store.t('scene.zoom_out')}>
    <Icon name="minus" size={15} />
  </button>
  <div class="divider desktop-only"></div>
  <button class="tool-btn desktop-only" onclick={() => store.triggerCamera('north')} title={store.t('scene.north')}>
    <Icon name="compass" size={15} />
  </button>
  <button class="tool-btn" onclick={() => store.triggerCamera('home')} title={store.t('scene.home')}>
    <Icon name="home" size={15} />
  </button>
  <div class="divider desktop-only"></div>
  <button
    class="tool-btn"
    class:active={openTool === 'walls' || store.cutawayMode !== 'auto'}
    onclick={() => toggleTool('walls')}
    title={store.t('scene.walls')}
  >
    <Icon name="wall" size={15} />
  </button>
  <button
    class="tool-btn"
    class:active={openTool === 'heat' || store.heatmapMode !== 'off'}
    onclick={() => toggleTool('heat')}
    title={store.t('scene.heatmap')}
  >
    <Icon name="flame" size={15} />
  </button>
  <button
    class="tool-btn"
    class:active={openTool === 'layers' || store.showRoof || store.showXray || store.exploded}
    onclick={() => toggleTool('layers')}
    title={store.t('scene.layers')}
  >
    <Icon name="layers" size={15} />
  </button>
</div>

{#if openTool === 'walls'}
  <div class="fl-popover tool-pop">
    <div class="pop-head">{store.t('scene.walls')}</div>
    {#each ['auto', 'high', 'low'] as m}
      <button
        class="pop-opt"
        class:selected={store.cutawayMode === m}
        onclick={() => {
          store.cutawayMode = m as CutawayMode;
          openTool = null;
        }}
      >
        <span>{store.t(`scene.walls.${m}`)}</span>
        {#if store.cutawayMode === m}<Icon name="check" size={14} />{/if}
      </button>
    {/each}
  </div>
{/if}

{#if openTool === 'heat'}
  <div class="fl-popover tool-pop">
    <div class="pop-head">{store.t('scene.heatmap')}</div>
    {#each ['off', 'temperature', 'humidity', 'co2', 'power'] as m}
      <button
        class="pop-opt"
        class:selected={store.heatmapMode === m}
        onclick={() => {
          store.heatmapMode = m as HeatmapMode;
          openTool = null;
        }}
      >
        <span>{store.t(`scene.heatmap.${m}`)}</span>
        {#if store.heatmapMode === m}<Icon name="check" size={14} />{/if}
      </button>
    {/each}
  </div>
{/if}

{#if openTool === 'layers'}
  <div class="fl-popover tool-pop">
    <div class="pop-head">{store.t('scene.layers')}</div>
    <button class="pop-opt" onclick={() => (store.showRoof = !store.showRoof)}>
      <span>{store.t('scene.layer.roof')}</span>
      {#if store.showRoof}<Icon name="check" size={14} />{/if}
    </button>
    <button class="pop-opt" onclick={() => (store.showXray = !store.showXray)}>
      <span>{store.t('scene.layer.xray')}</span>
      {#if store.showXray}<Icon name="check" size={14} />{/if}
    </button>
    {#if floors.length > 1}
      <button class="pop-opt" onclick={() => (store.exploded = !store.exploded)}>
        <span>{store.t('scene.layer.exploded')}</span>
        {#if store.exploded}<Icon name="check" size={14} />{/if}
      </button>
    {/if}
  </div>
{/if}

<!-- Multi-floor selector -->
{#if floors.length > 1}
  <div class="floor-stack glass">
    {#each [...floors].reverse() as fl, revIdx (fl.id)}
      {@const idx = floors.length - 1 - revIdx}
      <button
        class="floor-btn"
        class:active={store.activeFloorIdx === idx}
        onclick={() => (store.activeFloorIdx = idx)}
        title={fl.name}
      >
        {fl.name}
      </button>
    {/each}
  </div>
{/if}

<!-- Centered single-border Quick-Access + Compact Media Pill -->
{#if (store.localShowQuick && quickItems.length > 0) || activePlayer}
  <div class="bottom-dock">
    {#if activePlayer}
      {@const playing = activePlayer.st.state === 'playing'}
      <div class="media-pill glass">
        <button class="media-info" onclick={() => focusMediaPlayer(activePlayer.id)}>
          <Icon name="speaker" size={14} />
          <span class="media-title">
            {String(activePlayer.st.attributes?.media_title || store.friendlyName(activePlayer.id))}
          </span>
        </button>
        <button
          class="media-act"
          onclick={() => store.callService('media_player', 'media_play_pause', activePlayer.id)}
          aria-label="Play or pause"
        >
          <Icon name={playing ? 'pause' : 'play'} size={13} />
        </button>
      </div>
    {/if}

    {#if store.localShowQuick && quickItems.length > 0}
      <div class="quick-bar glass" aria-label={store.t('scene.quick_access')}>
        {#each quickItems as eid (eid)}
          {@const on = store.isEntityOn(eid)}
          <button
            class="quick-chip"
            class:on
            disabled={!store.canControl}
            onclick={() => store.toggleEntity(eid)}
          >
            <span class="chip-dot" class:on></span>
            <span>{store.friendlyName(eid)}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .tool-backdrop {
    position: fixed;
    inset: 0;
    z-index: 25;
  }
  .tool-stack {
    position: absolute;
    top: 14px;
    left: 14px;
    display: flex;
    flex-direction: column;
    padding: 4px;
    border-radius: var(--r-md);
    gap: 2px;
    box-shadow: var(--shadow-md);
    z-index: 30;
  }
  .tool-btn {
    width: 32px;
    height: 32px;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--t-fast) var(--ease), color var(--t-fast) var(--ease);
  }
  .tool-btn:hover,
  .tool-btn.active {
    background: var(--active);
    color: var(--text);
  }
  .divider {
    height: 1px;
    background: var(--border);
    margin: 3px 5px;
  }
  .tool-pop {
    top: 120px;
    left: 62px;
    min-width: 196px;
  }
  .pop-head {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
    padding: 6px 8px;
  }
  .pop-opt {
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
  .pop-opt:hover,
  .pop-opt.selected {
    background: var(--hover);
  }
  .floor-stack {
    position: absolute;
    left: 14px;
    bottom: 18px;
    display: flex;
    flex-direction: column;
    padding: 4px;
    border-radius: var(--r-md);
    gap: 2px;
    z-index: 30;
  }
  .floor-btn {
    border: 0;
    border-radius: var(--r-sm);
    padding: 6px 10px;
    background: transparent;
    color: var(--dim);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
    white-space: nowrap;
  }
  .floor-btn:hover {
    color: var(--text);
  }
  .floor-btn.active {
    background: var(--active);
    color: var(--text);
  }
  .bottom-dock {
    position: absolute;
    left: 50%;
    bottom: 16px;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: calc(100% - 120px);
    z-index: 30;
  }
  .quick-bar {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border-radius: var(--r-pill);
    overflow-x: auto;
    scrollbar-width: none;
    box-shadow: var(--shadow-md);
  }
  .quick-bar::-webkit-scrollbar {
    display: none;
  }
  .quick-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 12px;
    border-radius: var(--r-pill);
    border: 0;
    background: transparent;
    color: var(--dim);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: background var(--t-fast) var(--ease), color var(--t-fast) var(--ease);
  }
  .quick-chip:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }
  .quick-chip.on {
    background: color-mix(in oklab, var(--glow) 18%, var(--card));
    color: var(--text);
  }
  .chip-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--faint);
  }
  .chip-dot.on {
    background: var(--glow);
  }
  .media-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 38px;
    padding: 0 6px 0 12px;
    border-radius: var(--r-pill);
    box-shadow: var(--shadow-md);
    flex-shrink: 0;
  }
  .media-info {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    border: 0;
    background: transparent;
    color: var(--text);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    max-width: 170px;
  }
  .media-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .media-act {
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: 0;
    background: var(--active);
    color: var(--text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  @media (max-width: 760px) {
    .desktop-only {
      display: none;
    }
    .tool-stack {
      top: 10px;
      left: auto;
      right: 10px;
      flex-direction: row;
      padding: 3px;
      border-radius: var(--r-pill);
      gap: 2px;
    }
    .tool-btn {
      width: 30px;
      height: 30px;
      border-radius: 50%;
    }
    .tool-pop {
      top: 96px;
      left: auto;
      right: 10px;
    }
    .bottom-dock {
      bottom: calc(var(--tabbar-h) + 10px + var(--safe-bottom));
      max-width: calc(100% - 20px);
    }
    .floor-stack {
      left: 10px;
      top: 10px;
      bottom: auto;
      flex-direction: row;
      border-radius: var(--r-pill);
      padding: 3px;
    }
    .floor-btn {
      border-radius: var(--r-pill);
      padding: 4px 10px;
      font-size: 11.5px;
    }
  }
</style>
