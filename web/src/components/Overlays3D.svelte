<script lang="ts">
  import { store } from '../lib/store.svelte';
  import type { IconName } from '../lib/icons';
  import type { ProjectedLabel } from '../scene/SceneEngine';
  import Icon from './Icon.svelte';

  let {
    labels,
    cameraDist,
    stageW,
    stageH,
  }: {
    labels: ProjectedLabel[];
    cameraDist: number;
    stageW: number;
    stageH: number;
  } = $props();

  const floor = $derived(store.activeFloor);

  // Clamp coordinates strictly inside the safe visible viewport (never clip past header/drawer/bottom bar)
  function clampX(x: number): number {
    const rightMargin = store.selectedObjectId || store.selectedRoomId ? (stageW >= 900 ? 384 : 56) : 56;
    return Math.max(64, Math.min(stageW - rightMargin, x));
  }
  function clampY(y: number): number {
    return Math.max(26, Math.min(stageH - 86, y));
  }

  const roomPills = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    if (!floor || store.effectiveMarkerDensity === 'off') return [];
    const byId = new Map(floor.rooms.map((r) => [r.id, r]));
    const out: {
      id: string;
      name: string;
      temp: string | null;
      occupied: boolean;
      selected: boolean;
      x: number;
      y: number;
    }[] = [];

    for (const lb of labels) {
      if (lb.kind !== 'room' || !lb.visible) continue;
      if (lb.x < -30 || lb.x > stageW + 30 || lb.y < -30 || lb.y > stageH + 30) continue;
      const room = byId.get(lb.id);
      if (!room) continue;
      const tempRaw = room.climate?.temperature ? store.getEntity(room.climate.temperature)?.state : null;
      const tempNum = tempRaw !== null && tempRaw !== undefined ? Number(tempRaw) : NaN;
      const temp = Number.isFinite(tempNum) ? `${tempNum.toFixed(1)}°` : null;
      const occupied = room.occupancy ? store.isEntityOn(room.occupancy) : false;
      out.push({
        id: room.id,
        name: room.name,
        temp,
        occupied,
        selected: store.selectedRoomId === room.id,
        x: clampX(lb.x),
        y: clampY(lb.y),
      });
    }
    return out;
  });

  // Zoom-LOD smart device markers: calm at overview distance, detailed on zoom-in, never cluttered
  const objectMarkers = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    const density = store.effectiveMarkerDensity;
    if (!floor || density === 'off') return [];
    const byId = new Map(floor.objects.map((o) => [o.id, o]));
    const alertObjs = new Set(store.alerts.map((a) => a.object).filter(Boolean));
    const placed: { x: number; y: number }[] = roomPills.map((r) => ({ x: r.x, y: r.y }));
    const out: {
      id: string;
      icon: IconName;
      active: boolean;
      alert: boolean;
      selected: boolean;
      title: string;
      x: number;
      y: number;
    }[] = [];

    for (const lb of labels) {
      if (lb.kind !== 'object' || !lb.visible) continue;
      if (lb.x < 12 || lb.x > stageW - 12 || lb.y < 12 || lb.y > stageH - 72) continue;
      const obj = byId.get(lb.id);
      if (!obj) continue;
      if (obj.overlay?.visibility === 'Never') continue;

      const active = obj.entity ? store.isEntityOn(obj.entity) : false;
      const hasAlert = alertObjs.has(obj.id);
      const selected = store.selectedObjectId === obj.id;

      // Calm Zoom-LOD rules:
      // - minimal: only alerts & selected
      // - active: active devices, alerts, selected, or all when zoomed in (< 11m)
      // - all: all bound devices when zoomed in (< 18m), active/alerts always
      if (!selected && !hasAlert) {
        if (density === 'minimal') continue;
        if (density === 'active' && !active && cameraDist > 10.5) continue;
        if (density === 'all' && !active && cameraDist > 18) continue;
      }

      const x = clampX(lb.x);
      const y = clampY(lb.y);
      // Lightweight screen-space collision avoidance (min 30 px gap)
      if (!selected && !hasAlert && placed.some((p) => Math.hypot(p.x - x, p.y - y) < 30)) {
        continue;
      }
      placed.push({ x, y });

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
                  ? active
                    ? 'unlock'
                    : 'lock'
                  : dom === 'vacuum'
                    ? 'vacuum'
                    : obj.server
                      ? 'server'
                      : 'power';
      out.push({
        id: obj.id,
        icon,
        active,
        alert: hasAlert,
        selected,
        title: obj.entity ? store.friendlyName(obj.entity, obj.id) : obj.id,
        x,
        y,
      });
    }
    return out;
  });
</script>

<div class="overlays" aria-hidden="false">
  {#each roomPills as r (r.id)}
    <button
      class="room-pill glass"
      class:selected={r.selected}
      style="transform: translate3d({r.x}px, {r.y}px, 0) translate(-50%, -50%);"
      onclick={() => store.selectRoom(r.id)}
    >
      {#if r.occupied}
        <span class="occ-dot"></span>
      {/if}
      <span class="r-name">{r.name}</span>
      {#if r.temp}
        <span class="r-temp mono">{r.temp}</span>
      {/if}
    </button>
  {/each}

  {#each objectMarkers as m (m.id)}
    <button
      class="obj-pin"
      class:active={m.active}
      class:alert={m.alert}
      class:selected={m.selected}
      style="transform: translate3d({m.x}px, {m.y}px, 0) translate(-50%, -50%);"
      title={m.title}
      onclick={() => store.selectObject(m.id)}
    >
      <Icon name={m.icon} size={13} />
    </button>
  {/each}
</div>

<style>
  .overlays {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: hidden;
    z-index: 20;
  }
  .room-pill {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: var(--r-pill);
    color: var(--text);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    box-shadow: var(--shadow-sm);
    transition: border-color var(--t-fast) var(--ease), background var(--t-fast) var(--ease);
  }
  .room-pill:hover,
  .room-pill.selected {
    border-color: var(--edge);
    background: var(--panel);
  }
  .occ-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
  }
  .r-temp {
    font-size: 11px;
    color: var(--dim);
  }
  .obj-pin {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: auto;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: 1px solid var(--border-strong);
    background: var(--glass);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    color: var(--dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    box-shadow: var(--shadow-sm);
    transition: border-color var(--t-fast) var(--ease), color var(--t-fast) var(--ease),
      background var(--t-fast) var(--ease);
  }
  .obj-pin.active {
    color: var(--bg);
    background: var(--glow);
    border-color: transparent;
  }
  .obj-pin.alert {
    color: #fff;
    background: var(--alert);
    border-color: transparent;
  }
  .obj-pin.selected {
    border: 2px solid var(--edge);
    box-shadow: 0 0 0 3px color-mix(in oklab, var(--edge) 28%, transparent);
  }
</style>
