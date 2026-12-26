<script lang="ts">
  import { store } from '../../lib/store.svelte';
  import Icon from '../Icon.svelte';
  import DeviceControls from './DeviceControls.svelte';
  import RoomControls from './RoomControls.svelte';

  let sheetExpanded = $state(false);
  let dragStartY = 0;

  const isOpen = $derived(Boolean(store.selectedObject || store.selectedRoom));

  const title = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    if (store.selectedObject) {
      return store.selectedObject.entity
        ? store.friendlyName(store.selectedObject.entity, store.selectedObject.id)
        : store.selectedObject.id;
    }
    if (store.selectedRoom) return store.selectedRoom.name;
    return '';
  });

  const subtitle = $derived.by(() => {
    if (store.selectedObject && store.geometry) {
      for (const fg of store.geometry.floors) {
        const op = fg.objects.find((o) => o.id === store.selectedObject?.id);
        if (op && op.room_index !== null) {
          const rm = fg.rooms.find((r) => r.index === op.room_index);
          if (rm) return rm.name;
        }
      }
      return store.activeFloor?.name ?? '';
    }
    if (store.selectedRoom) return store.activeFloor?.name ?? '';
    return '';
  });

  const canQuickToggle = $derived.by(() => {
    const e = store.selectedObject?.entity;
    if (!e || !store.canControl) return false;
    const dom = e.split('.')[0];
    return ['light', 'switch', 'fan', 'input_boolean', 'cover', 'media_player'].includes(dom);
  });

  const isOn = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    return store.isEntityOn(store.selectedObject?.entity);
  });

  function close() {
    store.selectedObjectId = null;
    store.selectedRoomId = null;
    sheetExpanded = false;
  }

  function onHandleDown(e: PointerEvent) {
    dragStartY = e.clientY;
  }
  function onHandleUp(e: PointerEvent) {
    const dy = e.clientY - dragStartY;
    if (dy > 55) {
      if (sheetExpanded) sheetExpanded = false;
      else close();
    } else if (dy < -40) {
      sheetExpanded = true;
    } else {
      sheetExpanded = !sheetExpanded;
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape' && isOpen && !store.searchOpen && !store.confirmDialog) {
      close();
    }
  }}
/>

{#if isOpen && store.page === 'home'}
  <aside class="drawer glass" class:expanded={sheetExpanded} aria-label={title}>
    <!-- Mobile drag handle -->
    <button
      class="sheet-handle"
      onpointerdown={onHandleDown}
      onpointerup={onHandleUp}
      aria-label="Resize panel"
    >
      <span class="handle-bar"></span>
    </button>

    <div class="drawer-head">
      <div class="head-text">
        <h2>{title}</h2>
        {#if subtitle}
          <span class="head-sub">{subtitle}</span>
        {/if}
      </div>
      <div class="head-actions">
        {#if canQuickToggle && store.selectedObject?.entity}
          <button
            class="fl-switch"
            role="switch"
            aria-checked={isOn}
            aria-label={title}
            onclick={() => store.toggleEntity(store.selectedObject!.entity!)}
          >
            <span class="fl-switch-thumb"></span>
          </button>
        {/if}
        <button class="btn btn-ghost btn-icon" onclick={close} aria-label={store.t('common.close')}>
          <Icon name="x" size={16} />
        </button>
      </div>
    </div>

    <div class="drawer-body">
      {#if store.selectedObject}
        <DeviceControls obj={store.selectedObject} />
      {:else if store.selectedRoom}
        <RoomControls room={store.selectedRoom} />
      {/if}
    </div>
  </aside>
{/if}

<style>
  .drawer {
    position: fixed;
    top: calc(var(--header-h) + var(--safe-top));
    right: 0;
    bottom: 0;
    width: var(--drawer-w);
    display: flex;
    flex-direction: column;
    border-top: 0;
    border-right: 0;
    border-bottom: 0;
    z-index: 45;
    box-shadow: var(--shadow-lg);
    animation: slideIn var(--t-med) var(--ease);
  }
  @keyframes slideIn {
    from {
      transform: translateX(24px);
      opacity: 0;
    }
    to {
      transform: translateX(0);
      opacity: 1;
    }
  }
  .sheet-handle {
    display: none;
  }
  .drawer-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 14px 14px 12px 18px;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .head-text {
    min-width: 0;
    flex: 1;
  }
  h2 {
    margin: 0;
    font-size: 15.5px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .head-sub {
    display: block;
    font-size: 12px;
    color: var(--dim);
    margin-top: 1px;
  }
  .head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }
  .drawer-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 16px 18px calc(22px + var(--safe-bottom));
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  @media (max-width: 899px) {
    .drawer {
      top: auto;
      left: 0;
      right: 0;
      bottom: calc(var(--tabbar-h) + var(--safe-bottom));
      width: 100%;
      max-height: 44dvh;
      border-left: 0;
      border-top: 1px solid var(--border-strong);
      border-radius: var(--r-lg) var(--r-lg) 0 0;
      transition: max-height var(--t-med) var(--ease);
      animation: slideUp var(--t-med) var(--ease);
    }
    .drawer.expanded {
      max-height: 82dvh;
    }
    @keyframes slideUp {
      from {
        transform: translateY(40px);
        opacity: 0;
      }
      to {
        transform: translateY(0);
        opacity: 1;
      }
    }
    .sheet-handle {
      display: flex;
      justify-content: center;
      padding: 8px 0 2px;
      border: 0;
      background: transparent;
      cursor: pointer;
    }
    .handle-bar {
      width: 36px;
      height: 4px;
      border-radius: 999px;
      background: color-mix(in oklab, var(--text) 24%, transparent);
    }
  }
</style>
