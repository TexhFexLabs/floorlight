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
  const isCompact = $derived(stageW < 640);

  function clampX(x: number): number {
    const rightMargin = store.selectedObjectId || store.selectedRoomId ? (stageW >= 900 ? 384 : 44) : 44;
    return Math.max(44, Math.min(stageW - rightMargin, x));
  }
  function clampY(y: number): number {
    const bottomPad = isCompact ? 76 : 74;
    return Math.max(24, Math.min(stageH - bottomPad, y));
  }

  function tempTone(val: number): 'cool' | 'mild' | 'warm' {
    if (val < 18.0) return 'cool';
    if (val > 24.0) return 'warm';
    return 'mild';
  }

  const roomLabels = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    if (!floor || store.effectiveMarkerDensity === 'off') return [];
    const byId = new Map(floor.rooms.map((r) => [r.id, r]));
    const placed: { x: number; y: number }[] = [];
    const out: {
      id: string;
      name: string;
      temp: string | null;
      tone: 'cool' | 'mild' | 'warm';
      occupied: boolean;
      selected: boolean;
      outdoor: boolean;
      x: number;
      y: number;
    }[] = [];

    for (const lb of labels) {
      if (lb.kind !== 'room' || !lb.visible) continue;
      if (lb.x < -20 || lb.x > stageW + 20 || lb.y < -20 || lb.y > stageH + 20) continue;
      const room = byId.get(lb.id);
      if (!room) continue;
      const tempRaw = room.climate?.temperature ? store.getEntity(room.climate.temperature)?.state : null;
      const tempNum = tempRaw !== null && tempRaw !== undefined ? Number(tempRaw) : NaN;
      const temp = Number.isFinite(tempNum) ? `${tempNum.toFixed(1)}°` : null;
      const tone = Number.isFinite(tempNum) ? tempTone(tempNum) : 'mild';
      const occupied = room.occupancy ? store.isEntityOn(room.occupancy) : false;

      let x = clampX(lb.x);
      let y = clampY(lb.y);
      // Gentle vertical nudge if two room labels would overlap
      for (const prev of placed) {
        if (Math.abs(prev.x - x) < 76 && Math.abs(prev.y - y) < 26) {
          y = clampY(y + (y >= prev.y ? 26 : -26));
        }
      }
      placed.push({ x, y });

      out.push({
        id: room.id,
        name: room.name,
        temp,
        tone,
        occupied,
        selected: store.selectedRoomId === room.id,
        outdoor: Boolean(room.outdoor),
        x,
        y,
      });
    }
    return out;
  });

  // Calm Zoom-LOD smart device pins
  const objectMarkers = $derived.by(() => {
    const _v = store.entityVersion;
    void _v;
    const density = store.effectiveMarkerDensity;
    if (!floor || density === 'off') return [];
    const byId = new Map(floor.objects.map((o) => [o.id, o]));
    const alertObjs = new Set(store.alerts.map((a) => a.object).filter(Boolean));
    const placed: { x: number; y: number }[] = roomLabels.map((r) => ({ x: r.x, y: r.y }));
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

      if (!selected && !hasAlert) {
        if (density === 'minimal') continue;
        if (density === 'active' && !active && cameraDist > 10.0) continue;
        if (density === 'all' && !active && cameraDist > 17.0) continue;
      }

      const x = clampX(lb.x);
      const y = clampY(lb.y);
      if (!selected && !hasAlert && placed.some((p) => Math.hypot(p.x - x, p.y - y) < 32)) {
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
  {#each roomLabels as r (r.id)}
    <button
      class="room-label"
      class:selected={r.selected}
      class:outdoor={r.outdoor}
      style="transform: translate3d({r.x}px, {r.y}px, 0) translate(-50%, -50%);"
      onclick={() => store.selectRoom(r.id)}
    >
      <span class="r-row">
        {#if r.occupied}
          <span class="occ-dot" aria-label="Occupied"></span>
        {/if}
        <span class="r-name">{r.name}</span>
      </span>
      {#if r.temp}
        <span class="r-temp mono tone-{r.tone}">{r.temp}</span>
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

  /* Borderless architectural typography floating over each room */
  .room-label {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: auto;
    display: inline-flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    padding: 4px 8px;
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text);
    cursor: pointer;
    white-space: nowrap;
    text-shadow:
      0 1px 4px rgba(0, 0, 0, 0.92),
      0 0 14px rgba(0, 0, 0, 0.78);
    transition:
      background var(--t-fast) var(--ease),
      transform var(--t-fast) var(--ease),
      opacity var(--t-fast) var(--ease);
  }
  :global(html[data-theme='light']) .room-label {
    text-shadow:
      0 1px 4px rgba(255, 255, 255, 0.95),
      0 0 10px rgba(255, 255, 255, 0.85);
  }
  .room-label:hover {
    background: color-mix(in oklab, var(--panel) 52%, transparent);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
  }
  .room-label.selected {
    background: color-mix(in oklab, var(--panel) 72%, transparent);
    backdrop-filter: blur(10px);
    -webkit-backdrop-filter: blur(10px);
    box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--edge) 55%, transparent);
  }
  .r-row {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .r-name {
    font-size: 11px;
    font-weight: 500;
    letter-spacing: 0.025em;
    color: color-mix(in oklab, var(--text) 92%, transparent);
  }
  .room-label.outdoor .r-name {
    color: color-mix(in oklab, var(--text) 76%, transparent);
  }
  .r-temp {
    font-size: 10.5px;
    font-weight: 500;
    letter-spacing: 0.02em;
    opacity: 0.88;
  }
  .r-temp.tone-cool {
    color: #8fd3ff;
  }
  .r-temp.tone-mild {
    color: color-mix(in oklab, var(--glow) 45%, var(--text));
  }
  .r-temp.tone-warm {
    color: #ffb86c;
  }
  :global(html[data-theme='light']) .r-temp.tone-cool {
    color: #0e64a4;
  }
  :global(html[data-theme='light']) .r-temp.tone-mild {
    color: var(--dim);
  }
  :global(html[data-theme='light']) .r-temp.tone-warm {
    color: #b45309;
  }

  .occ-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
    box-shadow: 0 0 8px color-mix(in oklab, var(--ok) 80%, transparent);
    animation: fl-breathe 2.8s ease-in-out infinite;
  }
  @keyframes fl-breathe {
    0%,
    100% {
      opacity: 0.65;
      transform: scale(0.9);
    }
    50% {
      opacity: 1;
      transform: scale(1.15);
    }
  }

  .obj-pin {
    position: absolute;
    top: 0;
    left: 0;
    pointer-events: auto;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 1px solid color-mix(in oklab, var(--text) 16%, transparent);
    background: color-mix(in oklab, var(--panel) 72%, transparent);
    backdrop-filter: blur(10px);
    -webkit-backdrop-filter: blur(10px);
    color: var(--dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    box-shadow: var(--shadow-sm);
    transition:
      border-color var(--t-fast) var(--ease),
      color var(--t-fast) var(--ease),
      background var(--t-fast) var(--ease),
      box-shadow var(--t-fast) var(--ease);
  }
  .obj-pin.active {
    color: #161006;
    background: var(--glow);
    border-color: color-mix(in oklab, #ffffff 45%, var(--glow));
    box-shadow:
      0 0 14px color-mix(in oklab, var(--glow) 60%, transparent),
      0 2px 6px rgba(0, 0, 0, 0.35);
  }
  .obj-pin.alert {
    color: #fff;
    background: var(--alert);
    border-color: transparent;
    box-shadow: 0 0 14px color-mix(in oklab, var(--alert) 65%, transparent);
  }
  .obj-pin.selected {
    border: 2px solid var(--edge);
    box-shadow: 0 0 0 3px color-mix(in oklab, var(--edge) 32%, transparent);
  }
</style>
