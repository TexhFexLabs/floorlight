<script lang="ts">
  import { store } from '../lib/store.svelte';
  import type { IconName } from '../lib/icons';
  import type { HouseObject } from '../lib/types';
  import Icon from '../components/Icon.svelte';

  type Tab = 'smart' | 'sensors' | 'all' | 'unplaced';

  let tab = $state<Tab>('smart');
  let search = $state('');

  $effect(() => {
    if (tab === 'unplaced') {
      store.subscribeAllEntities();
    }
  });

  interface RowItem {
    id: string;
    objId: string | null;
    entityId: string | null;
    name: string;
    room: string;
    domain: string;
    stateText: string;
    active: boolean;
    toggleable: boolean;
    icon: IconName;
  }

  function iconFor(domain: string, active: boolean): IconName {
    if (domain === 'light') return 'light';
    if (domain === 'media_player') return 'speaker';
    if (domain === 'camera') return 'camera';
    if (domain === 'climate') return 'thermometer';
    if (domain === 'lock') return active ? 'unlock' : 'lock';
    if (domain === 'vacuum') return 'vacuum';
    if (domain === 'sensor' || domain === 'binary_sensor') return 'droplet';
    return 'power';
  }

  const placedEntityIds = $derived.by(() => {
    const set = new Set<string>();
    for (const f of store.house?.floors ?? []) {
      for (const o of f.objects) {
        if (o.entity) set.add(o.entity);
      }
    }
    return set;
  });

  const rows = $derived.by<RowItem[]>(() => {
    const _v = store.entityVersion;
    void _v;
    const q = search.trim().toLowerCase();
    const out: RowItem[] = [];

    if (tab === 'unplaced') {
      for (const [eid, st] of Object.entries(store.entities)) {
        if (placedEntityIds.has(eid)) continue;
        const domain = eid.split('.')[0];
        if (!['light', 'switch', 'fan', 'cover', 'climate', 'media_player', 'lock', 'vacuum', 'sensor', 'binary_sensor'].includes(domain)) {
          continue;
        }
        const name = store.friendlyName(eid);
        if (q && !name.toLowerCase().includes(q) && !eid.toLowerCase().includes(q)) continue;
        const active = store.isEntityOn(eid);
        const unit = String(st.attributes?.unit_of_measurement ?? '');
        out.push({
          id: `u:${eid}`,
          objId: null,
          entityId: eid,
          name,
          room: domain,
          domain,
          stateText: `${st.state}${unit ? ` ${unit}` : ''}`,
          active,
          toggleable: ['light', 'switch', 'fan', 'cover', 'media_player'].includes(domain),
          icon: iconFor(domain, active),
        });
      }
      return out.sort((a, b) => a.name.localeCompare(b.name));
    }

    const roomMap = new Map<string, string>();
    for (const fg of store.geometry?.floors ?? []) {
      const rByIdx = new Map(fg.rooms.map((r) => [r.index, r.name]));
      for (const op of fg.objects) {
        if (op.room_index !== null) {
          roomMap.set(op.id, rByIdx.get(op.room_index) ?? fg.name);
        } else {
          roomMap.set(op.id, fg.name);
        }
      }
    }

    const pushObj = (obj: HouseObject, floorName: string) => {
      const eid = obj.entity ?? null;
      const domain = eid?.split('.')[0] ?? '';
      const isSensor = domain === 'sensor' || domain === 'binary_sensor' || Boolean(obj.station);
      const isSmart = Boolean(eid && !isSensor) || Boolean(obj.server);

      if (tab === 'smart' && !isSmart) return;
      if (tab === 'sensors' && !isSensor) return;

      const name = eid ? store.friendlyName(eid, obj.id) : obj.id;
      const room = roomMap.get(obj.id) ?? floorName;
      if (
        q &&
        !name.toLowerCase().includes(q) &&
        !room.toLowerCase().includes(q) &&
        !(eid?.toLowerCase().includes(q) ?? false)
      ) {
        return;
      }
      const st = store.getEntity(eid);
      const active = store.isEntityOn(eid);
      const unit = String(st?.attributes?.unit_of_measurement ?? '');
      out.push({
        id: `o:${obj.id}`,
        objId: obj.id,
        entityId: eid,
        name,
        room,
        domain,
        stateText: st ? `${st.state}${unit ? ` ${unit}` : ''}` : obj.server ? 'Server' : '—',
        active,
        toggleable: Boolean(eid && ['light', 'switch', 'fan', 'cover', 'media_player'].includes(domain)),
        icon: obj.server ? 'server' : iconFor(domain, active),
      });
    };

    for (const fl of store.house?.floors ?? []) {
      for (const obj of fl.objects) pushObj(obj, fl.name);
    }
    return out;
  });

  // Group by room
  const grouped = $derived.by(() => {
    const map = new Map<string, RowItem[]>();
    for (const r of rows) {
      let arr = map.get(r.room);
      if (!arr) {
        arr = [];
        map.set(r.room, arr);
      }
      arr.push(r);
    }
    return Array.from(map.entries()).sort((a, b) => a[0].localeCompare(b[0]));
  });

  const activeCount = $derived(rows.filter((r) => r.active).length);

  function focusIn3D(row: RowItem) {
    if (!row.objId) return;
    store.page = 'home';
    store.selectObject(row.objId);
  }
</script>

<div class="page-scroll">
  <div class="dev-toolbar">
    <div class="segmented">
      {#each ['smart', 'sensors', 'all', 'unplaced'] as t}
        <button class:active={tab === t} onclick={() => (tab = t as Tab)}>
          {store.t(`devices.tab.${t}`)}
        </button>
      {/each}
    </div>

    <div class="search-box">
      <Icon name="search" size={14} />
      <input
        class="search-input"
        type="search"
        bind:value={search}
        placeholder={store.t('devices.search')}
      />
      <span class="count-pill mono">
        {store.t('devices.active_count', { on: activeCount, total: rows.length })}
      </span>
    </div>
  </div>

  {#if grouped.length === 0}
    <div class="card empty-state">{store.t('devices.empty')}</div>
  {:else}
    <div class="room-groups">
      {#each grouped as [roomName, items] (roomName)}
        <section class="group">
          <h3 class="section-label">{roomName}</h3>
          <div class="dev-grid">
            {#each items as item (item.id)}
              <div class="dev-card" class:active={item.active}>
                <button class="dev-info" onclick={() => focusIn3D(item)}>
                  <span class="dev-ico" class:lit={item.active}>
                    <Icon name={item.icon} size={16} />
                  </span>
                  <div class="dev-txt">
                    <div class="dev-name">{item.name}</div>
                    <div class="dev-state mono">{item.stateText}</div>
                  </div>
                </button>
                {#if item.toggleable && item.entityId && store.canControl}
                  <button
                    class="fl-switch"
                    role="switch"
                    aria-checked={item.active}
                    aria-label={item.name}
                    onclick={() => store.toggleEntity(item.entityId!)}
                  >
                    <span class="fl-switch-thumb"></span>
                  </button>
                {/if}
              </div>
            {/each}
          </div>
        </section>
      {/each}
    </div>
  {/if}
</div>

<style>
  .dev-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin-bottom: 20px;
  }
  .search-box {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 10px;
    border-radius: var(--r-sm);
    border: 1px solid var(--border);
    background: var(--panel);
    color: var(--dim);
    flex: 1;
    max-width: 380px;
    min-width: 220px;
  }
  .search-input {
    flex: 1;
    border: 0;
    background: transparent;
    color: var(--text);
    outline: none;
    font-size: 13px;
  }
  .count-pill {
    font-size: 11px;
    color: var(--faint);
    white-space: nowrap;
  }
  .empty-state {
    padding: 40px;
    text-align: center;
    color: var(--dim);
  }
  .room-groups {
    display: flex;
    flex-direction: column;
    gap: 22px;
  }
  .dev-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 10px;
  }
  .dev-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: var(--r-md);
    background: var(--panel);
    border: 1px solid var(--border);
    transition: border-color var(--t-fast) var(--ease);
  }
  .dev-card:hover {
    border-color: var(--border-strong);
  }
  .dev-card.active {
    border-color: color-mix(in oklab, var(--glow) 35%, var(--border));
  }
  .dev-info {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    border: 0;
    background: transparent;
    color: var(--text);
    text-align: left;
    cursor: pointer;
    padding: 0;
  }
  .dev-ico {
    width: 34px;
    height: 34px;
    border-radius: var(--r-sm);
    background: var(--surface);
    color: var(--dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .dev-ico.lit {
    background: color-mix(in oklab, var(--glow) 18%, var(--surface));
    color: var(--glow);
  }
  .dev-txt {
    min-width: 0;
    flex: 1;
  }
  .dev-name {
    font-size: 13.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dev-state {
    font-size: 12px;
    color: var(--dim);
    margin-top: 1px;
  }
</style>
