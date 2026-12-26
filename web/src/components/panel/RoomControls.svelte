<script lang="ts">
  import { store } from '../../lib/store.svelte';
  import type { HouseObject, Room } from '../../lib/types';
  import Icon from '../Icon.svelte';

  let { room }: { room: Room } = $props();

  const roomDevices = $derived.by<HouseObject[]>(() => {
    const _v = store.entityVersion;
    void _v;
    const floor = store.activeFloor;
    const fg = store.geometry?.floors[store.activeFloorIdx];
    if (!floor || !fg) return [];
    const rMeta = fg.rooms.find((r) => r.id === room.id);
    if (!rMeta) return [];
    const idsInRoom = new Set(
      fg.objects.filter((o) => o.room_index === rMeta.index).map((o) => o.id),
    );
    return floor.objects.filter((o) => idsInRoom.has(o.id) && (o.entity || o.station || o.server));
  });

  const switchable = $derived(
    roomDevices.filter((o) => {
      if (o.room_switch === false || !o.entity) return false;
      const dom = o.entity.split('.')[0];
      return dom === 'light' || dom === 'switch';
    }),
  );

  const vacuumEntity = $derived.by(() => {
    if (!room.vacuum_segment) return null;
    for (const id of Object.keys(store.entities)) {
      if (id.startsWith('vacuum.')) return id;
    }
    return null;
  });

  function switchAll(on: boolean) {
    for (const o of switchable) {
      if (!o.entity) continue;
      const dom = o.entity.split('.')[0];
      store.callService(dom, on ? 'turn_on' : 'turn_off', o.entity, {}, { state: on ? 'on' : 'off' });
    }
  }

  function fmtNum(raw: string | undefined, decimals: number): string {
    if (raw === undefined || raw === null || raw === '') return '—';
    const n = Number(raw);
    if (!Number.isFinite(n)) return raw;
    return n.toFixed(decimals);
  }

  function cleanRoom() {
    if (!vacuumEntity || !room.vacuum_segment) return;
    store.confirm({
      title: store.t('panel.room_clean'),
      message: `${room.name} (${room.vacuum_segment})`,
      onConfirm: () => {
        store.callService('vacuum', 'send_command', vacuumEntity, {
          command: 'app_segment_clean',
          params: [Number(room.vacuum_segment) || room.vacuum_segment],
        });
      },
    });
  }
</script>

<!-- Room Climate KPIs -->
{#if room.climate || room.power}
  <div class="kpi-row">
    {#if room.climate?.temperature}
      {@const s = store.getEntity(room.climate.temperature)}
      <div class="kpi-box">
        <span class="kpi-lbl">{store.t('scene.heatmap.temperature')}</span>
        <span class="kpi-val mono">{fmtNum(s?.state, 1)} °C</span>
      </div>
    {/if}
    {#if room.climate?.humidity}
      {@const s = store.getEntity(room.climate.humidity)}
      <div class="kpi-box">
        <span class="kpi-lbl">{store.t('scene.heatmap.humidity')}</span>
        <span class="kpi-val mono">{fmtNum(s?.state, 0)} %</span>
      </div>
    {/if}
    {#if room.climate?.co2}
      {@const s = store.getEntity(room.climate.co2)}
      <div class="kpi-box">
        <span class="kpi-lbl">CO₂</span>
        <span class="kpi-val mono">{fmtNum(s?.state, 0)} ppm</span>
      </div>
    {/if}
    {#if room.power}
      {@const s = store.getEntity(room.power)}
      <div class="kpi-box">
        <span class="kpi-lbl">{store.t('scene.heatmap.power')}</span>
        <span class="kpi-val mono">{fmtNum(s?.state, Number(s?.state) < 10 ? 1 : 0)} W</span>
      </div>
    {/if}
  </div>
{/if}

<!-- All On / All Off -->
{#if switchable.length > 0 && store.canControl}
  <div class="action-row">
    <button class="btn btn-primary" onclick={() => switchAll(true)}>
      <Icon name="light" size={14} />
      {store.t('panel.room_all_on')}
    </button>
    <button class="btn" onclick={() => switchAll(false)}>
      <Icon name="power" size={14} />
      {store.t('panel.room_all_off')}
    </button>
  </div>
{/if}

<!-- Room Scenes -->
{#if (room.scenes?.length ?? 0) > 0 && store.canControl}
  <div>
    <div class="section-label">{store.t('panel.room_scenes')}</div>
    <div class="scene-wrap">
      {#each room.scenes ?? [] as sc (sc)}
        <button class="btn btn-sm" onclick={() => store.toggleEntity(sc)}>
          <Icon name="zap" size={13} />
          {store.friendlyName(sc)}
        </button>
      {/each}
    </div>
  </div>
{/if}

<!-- Vacuum clean room -->
{#if vacuumEntity && store.canControl}
  <button class="btn" onclick={cleanRoom}>
    <Icon name="vacuum" size={15} />
    {store.t('panel.room_clean')}
  </button>
{/if}

<!-- Smart devices inside this room -->
<div>
  <div class="section-label">{store.t('panel.room_devices')}</div>
  <div class="dev-list">
    {#each roomDevices as dev (dev.id)}
      {@const on = store.isEntityOn(dev.entity)}
      <div class="dev-row">
        <button class="dev-main" onclick={() => store.selectObject(dev.id)}>
          <span class="dot" class:dot-ok={on} class:dot-dim={!on}></span>
          <span class="dev-name">{dev.entity ? store.friendlyName(dev.entity, dev.id) : dev.id}</span>
          <span class="dev-state mono">{dev.entity ? (store.getEntity(dev.entity)?.state ?? '—') : ''}</span>
        </button>
        {#if dev.entity && store.canControl && ['light', 'switch', 'fan'].includes(dev.entity.split('.')[0])}
          <button
            class="fl-switch"
            role="switch"
            aria-checked={on}
            aria-label={store.friendlyName(dev.entity, dev.id)}
            onclick={() => store.toggleEntity(dev.entity!)}
          >
            <span class="fl-switch-thumb"></span>
          </button>
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .kpi-row {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 8px;
  }
  .kpi-box {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: var(--r-sm);
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .kpi-lbl {
    font-size: 11px;
    color: var(--faint);
  }
  .kpi-val {
    font-size: 16px;
    font-weight: 600;
  }
  .action-row {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .scene-wrap {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .dev-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .dev-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: var(--r-sm);
    background: var(--card);
    border: 1px solid var(--border);
  }
  .dev-main {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    border: 0;
    background: transparent;
    color: var(--text);
    cursor: pointer;
    text-align: left;
    padding: 2px 0;
  }
  .dev-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13px;
    font-weight: 500;
  }
  .dev-state {
    font-size: 11.5px;
    color: var(--dim);
  }
</style>
