<script lang="ts">
  import { onMount } from 'svelte';
  import { store } from '../lib/store.svelte';
  import type { Floor, House, HouseObject, ObjectKind, Opening, Room, Wall } from '../lib/types';
  import Icon from '../components/Icon.svelte';

  type Tool = 'select' | 'wall' | 'door' | 'window' | 'double_window' | 'room' | 'object';
  type Selection =
    | { kind: 'wall'; id: string }
    | { kind: 'room'; id: string }
    | { kind: 'object'; id: string }
    | { kind: 'node'; id: string }
    | null;

  let draft = $state<House | null>(null);
  let baseRev = $state(0);
  let dirty = $state(false);
  let floorIdx = $state(0);
  let tool = $state<Tool>('select');
  let wallThickness = $state(0.18);
  let selectedPreset = $state<string>('lamp:Ceiling');
  let selection = $state<Selection>(null);

  // Undo / redo history
  let undoStack = $state<string[]>([]);
  let redoStack = $state<string[]>([]);

  // 2D CAD Viewport (metres -> pixels)
  let panX = $state(0);
  let panY = $state(0);
  let zoom = $state(52); // px per metre
  let svgEl = $state<SVGSVGElement | null>(null);
  let cursorWorld = $state<[number, number]>([0, 0]);

  // Interactive drawing state
  let wallStartNode = $state<string | null>(null);
  let roomDraftNodes = $state<string[]>([]);
  let draggingNode = $state<string | null>(null);
  let draggingObj = $state<string | null>(null);
  let panning = $state(false);
  let panStart = { x: 0, y: 0, px: 0, py: 0 };

  // Entity picker filter
  let entitySearch = $state('');

  const floor = $derived<Floor | null>(draft?.floors[floorIdx] ?? null);

  onMount(() => {
    void store.fetchPresets();
    if (store.entityList.length === 0) store.requestEntityList();
    initFromStore();
  });

  function initFromStore() {
    if (store.house) {
      draft = structuredClone($state.snapshot(store.house));
      baseRev = store.houseRev;
    } else {
      draft = {
        schema: 2,
        name: 'My Home',
        north_deg: 0,
        units: 'Metric',
        floors: [
          {
            id: 'eg',
            name: 'EG',
            elevation: 0,
            height: 2.6,
            nodes: {},
            walls: [],
            rooms: [],
            objects: [],
          },
        ],
      };
      baseRev = 0;
    }
    dirty = false;
    undoStack = [];
    redoStack = [];
    centerView();
  }

  function centerView() {
    if (!floor || !svgEl) return;
    const pts = Object.values(floor.nodes);
    const w = svgEl.clientWidth || 800;
    const h = svgEl.clientHeight || 600;
    if (pts.length === 0) {
      panX = w * 0.5;
      panY = h * 0.5;
      zoom = 55;
      return;
    }
    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (const [x, y] of pts) {
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
    }
    const spanX = Math.max(4, maxX - minX);
    const spanY = Math.max(4, maxY - minY);
    zoom = Math.max(20, Math.min(110, Math.min((w - 140) / spanX, (h - 140) / spanY)));
    panX = w * 0.5 - ((minX + maxX) * 0.5) * zoom;
    panY = h * 0.5 + ((minY + maxY) * 0.5) * zoom;
  }

  function pushUndo() {
    if (!draft) return;
    undoStack = [...undoStack.slice(-39), JSON.stringify(draft)];
    redoStack = [];
    dirty = true;
    store.validateHouseDraft(draft);
  }

  function undo() {
    if (undoStack.length === 0 || !draft) return;
    redoStack = [...redoStack, JSON.stringify(draft)];
    draft = JSON.parse(undoStack[undoStack.length - 1]) as House;
    undoStack = undoStack.slice(0, -1);
    dirty = true;
    store.validateHouseDraft(draft);
  }

  function redo() {
    if (redoStack.length === 0 || !draft) return;
    undoStack = [...undoStack, JSON.stringify(draft)];
    draft = JSON.parse(redoStack[redoStack.length - 1]) as House;
    redoStack = redoStack.slice(0, -1);
    dirty = true;
    store.validateHouseDraft(draft);
  }

  function worldToScreen(x: number, y: number): [number, number] {
    return [panX + x * zoom, panY - y * zoom];
  }

  function screenToWorld(sx: number, sy: number): [number, number] {
    return [(sx - panX) / zoom, (panY - sy) / zoom];
  }

  function snap(v: number): number {
    return Math.round(v * 10) / 10; // 10 cm grid
  }

  function findNearbyNode(wx: number, wy: number): string | null {
    if (!floor) return null;
    const thresh = 14 / zoom;
    let best: string | null = null;
    let bestD = thresh;
    for (const [id, [nx, ny]] of Object.entries(floor.nodes)) {
      const d = Math.hypot(nx - wx, ny - wy);
      if (d < bestD) {
        bestD = d;
        best = id;
      }
    }
    return best;
  }

  function nextId(prefix: string, existing: Iterable<string>): string {
    const used = new Set(existing);
    let n = 1;
    while (used.has(`${prefix}${n}`)) n++;
    return `${prefix}${n}`;
  }

  function ensureNode(wx: number, wy: number): string {
    const near = findNearbyNode(wx, wy);
    if (near) return near;
    const id = nextId('n', Object.keys(floor!.nodes));
    floor!.nodes[id] = [snap(wx), snap(wy)];
    return id;
  }

  function onSvgPointerDown(e: PointerEvent) {
    if (!svgEl || !floor || !draft) return;
    const rect = svgEl.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const [wx, wy] = screenToWorld(sx, sy);

    if (e.button === 1 || e.button === 2 || (e.button === 0 && e.altKey)) {
      panning = true;
      panStart = { x: e.clientX, y: e.clientY, px: panX, py: panY };
      svgEl.setPointerCapture(e.pointerId);
      return;
    }
    if (e.button !== 0) return;

    if (tool === 'wall') {
      pushUndo();
      const nid = ensureNode(wx, wy);
      if (!wallStartNode) {
        wallStartNode = nid;
      } else if (wallStartNode !== nid) {
        const wid = nextId('w', floor.walls.map((w) => w.id));
        floor.walls.push({
          id: wid,
          from: wallStartNode,
          to: nid,
          thickness: wallThickness,
          height: null,
          openings: [],
        });
        wallStartNode = nid;
        selection = { kind: 'wall', id: wid };
      }
      return;
    }

    if (tool === 'room') {
      const nid = findNearbyNode(wx, wy);
      if (!nid) return;
      if (roomDraftNodes.length >= 3 && roomDraftNodes[0] === nid) {
        pushUndo();
        const rid = nextId('room_', floor.rooms.map((r) => r.id));
        floor.rooms.push({
          id: rid,
          name: `Room ${floor.rooms.length + 1}`,
          boundary: [...roomDraftNodes],
          outdoor: false,
        });
        roomDraftNodes = [];
        selection = { kind: 'room', id: rid };
      } else if (!roomDraftNodes.includes(nid)) {
        roomDraftNodes = [...roomDraftNodes, nid];
      }
      return;
    }

    if (tool === 'object') {
      pushUndo();
      const allObjIds = draft.floors.flatMap((f) => f.objects.map((o) => o.id));
      const oid = nextId('obj_', allObjIds);
      let kind: ObjectKind = { Lamp: 'Ceiling' };
      let size: [number, number, number] = [0.4, 0.4, 0.15];
      let z = 0;
      if (selectedPreset.startsWith('lamp:')) {
        const lk = selectedPreset.slice(5) as 'Ceiling' | 'Pendant' | 'FloorLamp' | 'TableLamp' | 'Spot';
        kind = { Lamp: lk };
        if (lk === 'Ceiling' || lk === 'Spot') z = Math.max(0, floor.height - 0.12);
      } else if (selectedPreset === 'camera') {
        kind = 'Camera';
        size = [0.22, 0.22, 0.22];
        z = Math.max(0, floor.height - 0.35);
      } else if (selectedPreset === 'vacuum') {
        kind = 'Vacuum';
        size = [0.36, 0.36, 0.1];
      } else if (selectedPreset === 'server') {
        kind = 'Server';
        size = [0.6, 0.8, 1.2];
      } else if (selectedPreset.startsWith('preset:')) {
        const pid = selectedPreset.slice(7);
        kind = { Preset: pid };
        const meta = store.presets?.catalogue.find((c) => c.id === pid);
        if (meta) size = [...meta.default_size];
      }
      floor.objects.push({
        id: oid,
        kind,
        pos: [snap(wx), snap(wy), z],
        yaw: 0,
        size,
        room_switch: true,
      });
      selection = { kind: 'object', id: oid };
      tool = 'select';
      return;
    }

    if (tool === 'select') {
      selection = null;
    }
  }

  function onSvgPointerMove(e: PointerEvent) {
    if (!svgEl || !floor) return;
    const rect = svgEl.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const [wx, wy] = screenToWorld(sx, sy);
    cursorWorld = [snap(wx), snap(wy)];

    if (panning) {
      panX = panStart.px + (e.clientX - panStart.x);
      panY = panStart.py + (e.clientY - panStart.y);
      return;
    }
    if (draggingNode && floor.nodes[draggingNode]) {
      floor.nodes[draggingNode] = [snap(wx), snap(wy)];
      dirty = true;
    } else if (draggingObj) {
      const obj = floor.objects.find((o) => o.id === draggingObj);
      if (obj) {
        obj.pos = [snap(wx), snap(wy), obj.pos[2]];
        dirty = true;
      }
    }
  }

  function onSvgPointerUp() {
    if ((draggingNode || draggingObj) && draft) {
      store.validateHouseDraft(draft);
    }
    panning = false;
    draggingNode = null;
    draggingObj = null;
  }

  function onSvgWheel(e: WheelEvent) {
    e.preventDefault();
    if (!svgEl) return;
    const rect = svgEl.getBoundingClientRect();
    const sx = e.clientX - rect.left;
    const sy = e.clientY - rect.top;
    const [wx, wy] = screenToWorld(sx, sy);
    const factor = Math.exp(-e.deltaY * 0.0012);
    zoom = Math.max(15, Math.min(200, zoom * factor));
    panX = sx - wx * zoom;
    panY = sy + wy * zoom;
  }

  function onWallClick(e: MouseEvent, w: Wall) {
    e.stopPropagation();
    if (!floor) return;
    if (tool === 'door' || tool === 'window' || tool === 'double_window') {
      const a = floor.nodes[w.from];
      const b = floor.nodes[w.to];
      if (!a || !b) return;
      const len = Math.hypot(b[0] - a[0], b[1] - a[1]);
      const width = tool === 'door' ? 0.9 : tool === 'double_window' ? 1.6 : 1.1;
      if (len < width + 0.2) {
        store.toast('Wall too short for opening', 'warn');
        return;
      }
      pushUndo();
      const oid = nextId('op_', floor.walls.flatMap((wl) => wl.openings.map((o) => o.id)));
      const opening: Opening = {
        id: oid,
        kind: tool === 'door' ? 'Door' : tool === 'double_window' ? 'DoubleWindow' : 'Window',
        offset: Math.round(((len - width) * 0.5) * 100) / 100,
        width,
        sill: tool === 'door' ? 0 : 0.9,
        height: tool === 'door' ? 2.1 : 1.2,
        hinge: 'Left',
        swing: 'Inward',
      };
      w.openings.push(opening);
      selection = { kind: 'wall', id: w.id };
      tool = 'select';
      return;
    }
    selection = { kind: 'wall', id: w.id };
  }

  function deleteSelection() {
    if (!floor || !selection) return;
    pushUndo();
    if (selection.kind === 'wall') {
      floor.walls = floor.walls.filter((w) => w.id !== selection!.id);
    } else if (selection.kind === 'room') {
      floor.rooms = floor.rooms.filter((r) => r.id !== selection!.id);
    } else if (selection.kind === 'object') {
      floor.objects = floor.objects.filter((o) => o.id !== selection!.id);
    } else if (selection.kind === 'node') {
      const nid = selection.id;
      delete floor.nodes[nid];
      floor.walls = floor.walls.filter((w) => w.from !== nid && w.to !== nid);
    }
    selection = null;
  }

  function addFloor() {
    if (!draft) return;
    pushUndo();
    const idx = draft.floors.length;
    const prev = draft.floors[idx - 1];
    const id = nextId('floor_', draft.floors.map((f) => f.id));
    draft.floors.push({
      id,
      name: `OG ${idx}`,
      elevation: prev ? prev.elevation + prev.height : 0,
      height: 2.6,
      nodes: {},
      walls: [],
      rooms: [],
      objects: [],
    });
    floorIdx = idx;
  }

  function saveHouse() {
    if (!draft) return;
    store.saveHouseJson(draft, baseRev);
  }

  $effect(() => {
    const res = store.lastSaveResult;
    if (res && res.status === 'saved' && res.rev !== undefined) {
      baseRev = res.rev;
      dirty = false;
    }
  });

  async function onImportRon(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    const doc = await file.text();
    store.send({ type: 'save_house', base_revision: baseRev, doc });
  }

  async function onUploadUnderlay(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    const bytes = new Uint8Array(await file.arrayBuffer());
    store.uploadAsset(file.name, bytes);
    store.toast('Underlay uploaded', 'ok');
  }

  const selectedWall = $derived(
    selection?.kind === 'wall' ? floor?.walls.find((w) => w.id === selection!.id) ?? null : null,
  );
  const selectedRoom = $derived(
    selection?.kind === 'room' ? floor?.rooms.find((r) => r.id === selection!.id) ?? null : null,
  );
  const selectedObj = $derived(
    selection?.kind === 'object' ? floor?.objects.find((o) => o.id === selection!.id) ?? null : null,
  );

  const filteredEntities = $derived.by(() => {
    const q = entitySearch.trim().toLowerCase();
    return store.entityList
      .filter((e) => !q || e.id.toLowerCase().includes(q) || e.name.toLowerCase().includes(q))
      .slice(0, 40);
  });

  const findings = $derived(store.liveValidation?.findings ?? store.findings);
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      wallStartNode = null;
      roomDraftNodes = [];
      tool = 'select';
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') {
      e.preventDefault();
      if (e.shiftKey) redo();
      else undo();
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 's') {
      e.preventDefault();
      saveHouse();
    }
  }}
/>

<div class="editor-shell">
  <!-- Context Bar -->
  <div class="ed-bar">
    <div class="ed-group">
      {#if draft}
        <select class="select floor-sel" bind:value={floorIdx}>
          {#each draft.floors as fl, idx (fl.id)}
            <option value={idx}>{fl.name} ({fl.elevation}m)</option>
          {/each}
        </select>
        <button class="btn btn-sm" onclick={addFloor} title={store.t('editor.add_floor')}>
          <Icon name="plus" size={14} />
        </button>
      {/if}
      <div class="sep-v"></div>
      <button class="btn btn-sm btn-icon" disabled={undoStack.length === 0} onclick={undo} title={store.t('editor.undo')}>
        <Icon name="undo" size={14} />
      </button>
      <button class="btn btn-sm btn-icon" disabled={redoStack.length === 0} onclick={redo} title={store.t('editor.redo')}>
        <Icon name="redo" size={14} />
      </button>
    </div>

    <div class="segmented">
      {#each ['select', 'wall', 'door', 'window', 'double_window', 'room', 'object'] as t}
        <button
          class:active={tool === t}
          onclick={() => {
            tool = t as Tool;
            wallStartNode = null;
            roomDraftNodes = [];
          }}
        >
          {store.t(`editor.tool.${t}`)}
        </button>
      {/each}
    </div>

    <div class="ed-group">
      {#if tool === 'object'}
        <select class="select preset-sel" bind:value={selectedPreset}>
          <optgroup label="Smart Devices">
            <option value="lamp:Ceiling">Ceiling Lamp</option>
            <option value="lamp:Pendant">Pendant Lamp</option>
            <option value="lamp:FloorLamp">Floor Lamp</option>
            <option value="lamp:TableLamp">Table Lamp</option>
            <option value="lamp:Spot">Spot</option>
            <option value="camera">Camera</option>
            <option value="vacuum">Vacuum</option>
            <option value="server">Server</option>
          </optgroup>
          {#if store.presets}
            <optgroup label="Furniture">
              {#each store.presets.catalogue as p (p.id)}
                <option value={`preset:${p.id}`}>{p.id} ({p.group})</option>
              {/each}
            </optgroup>
          {/if}
        </select>
      {/if}

      <label class="btn btn-sm" title={store.t('editor.underlay')}>
        <Icon name="upload" size={14} />
        <input type="file" accept="image/png,image/jpeg" onchange={onUploadUnderlay} hidden />
      </label>
      <label class="btn btn-sm" title={store.t('editor.import_ron')}>
        RON
        <input type="file" accept=".ron" onchange={onImportRon} hidden />
      </label>
      <button class="btn btn-sm btn-primary" disabled={!dirty} onclick={saveHouse}>
        {store.t('editor.save')}{dirty ? ' *' : ''}
      </button>
    </div>
  </div>

  <!-- Main CAD Split -->
  <div class="ed-body">
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <svg
      bind:this={svgEl}
      class="cad-svg"
      role="application"
      aria-label="2D floor plan editor"
      onpointerdown={onSvgPointerDown}
      onpointermove={onSvgPointerMove}
      onpointerup={onSvgPointerUp}
      onwheel={onSvgWheel}
      oncontextmenu={(e) => e.preventDefault()}
    >
      <defs>
        <pattern
          id="cad-grid"
          width={zoom}
          height={zoom}
          patternUnits="userSpaceOnUse"
          x={panX % zoom}
          y={panY % zoom}
        >
          <path d={`M ${zoom} 0 L 0 0 0 ${zoom}`} fill="none" stroke="var(--border)" stroke-width="0.8" />
        </pattern>
      </defs>
      <rect width="100%" height="100%" fill="url(#cad-grid)" />

      {#if floor}
        <!-- Rooms -->
        {#each floor.rooms as r (r.id)}
          {@const pts = r.boundary
            .map((nid) => floor.nodes[nid])
            .filter(Boolean)
            .map(([x, y]) => worldToScreen(x, y).join(','))
            .join(' ')}
          {#if pts}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <polygon
              points={pts}
              fill={r.outdoor ? 'rgba(70, 200, 120, 0.12)' : 'rgba(120, 200, 255, 0.08)'}
              stroke={selection?.kind === 'room' && selection.id === r.id ? 'var(--edge)' : 'transparent'}
              stroke-width="2"
              onclick={(e) => {
                e.stopPropagation();
                if (tool === 'select') selection = { kind: 'room', id: r.id };
              }}
            />
          {/if}
        {/each}

        <!-- Walls -->
        {#each floor.walls as w (w.id)}
          {@const a = floor.nodes[w.from]}
          {@const b = floor.nodes[w.to]}
          {#if a && b}
            {@const [ax, ay] = worldToScreen(a[0], a[1])}
            {@const [bx, by] = worldToScreen(b[0], b[1])}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <line
              x1={ax}
              y1={ay}
              x2={bx}
              y2={by}
              stroke={selection?.kind === 'wall' && selection.id === w.id ? 'var(--glow)' : 'var(--edge)'}
              stroke-width={Math.max(4, w.thickness * zoom)}
              stroke-linecap="round"
              opacity="0.85"
              onclick={(e) => onWallClick(e, w)}
            />
          {/if}
        {/each}

        <!-- Wall preview while drawing -->
        {#if tool === 'wall' && wallStartNode && floor.nodes[wallStartNode]}
          {@const [ax, ay] = worldToScreen(floor.nodes[wallStartNode][0], floor.nodes[wallStartNode][1])}
          {@const [bx, by] = worldToScreen(cursorWorld[0], cursorWorld[1])}
          {@const len = Math.hypot(
            cursorWorld[0] - floor.nodes[wallStartNode][0],
            cursorWorld[1] - floor.nodes[wallStartNode][1],
          )}
          <line x1={ax} y1={ay} x2={bx} y2={by} stroke="var(--glow)" stroke-width="2" stroke-dasharray="5 4" />
          <text x={(ax + bx) * 0.5} y={(ay + by) * 0.5 - 8} fill="var(--text)" font-size="11" text-anchor="middle">
            {len.toFixed(2)} m
          </text>
        {/if}

        <!-- Objects -->
        {#each floor.objects as obj (obj.id)}
          {@const [ox, oy] = worldToScreen(obj.pos[0], obj.pos[1])}
          {@const rw = Math.max(12, obj.size[0] * zoom)}
          {@const rh = Math.max(12, obj.size[1] * zoom)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <g
            transform={`translate(${ox}, ${oy}) rotate(${-obj.yaw})`}
            onpointerdown={(e) => {
              if (tool !== 'select') return;
              e.stopPropagation();
              selection = { kind: 'object', id: obj.id };
              draggingObj = obj.id;
            }}
          >
            <rect
              x={-rw * 0.5}
              y={-rh * 0.5}
              width={rw}
              height={rh}
              rx="3"
              fill={obj.entity ? 'rgba(255, 213, 154, 0.25)' : 'rgba(255,255,255,0.08)'}
              stroke={selection?.kind === 'object' && selection.id === obj.id ? 'var(--glow)' : 'var(--dim)'}
              stroke-width="1.5"
            />
          </g>
        {/each}

        <!-- Nodes -->
        {#each Object.entries(floor.nodes) as [nid, [nx, ny]] (nid)}
          {@const [sx, sy] = worldToScreen(nx, ny)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <circle
            cx={sx}
            cy={sy}
            r={selection?.kind === 'node' && selection.id === nid ? 6 : 4.5}
            fill={roomDraftNodes.includes(nid) ? 'var(--ok)' : 'var(--text)'}
            stroke="var(--bg)"
            stroke-width="1.5"
            onpointerdown={(e) => {
              if (tool !== 'select') return;
              e.stopPropagation();
              selection = { kind: 'node', id: nid };
              draggingNode = nid;
            }}
          />
        {/each}

        <!-- Findings markers -->
        {#each findings.filter((f) => f.floor === floor.id) as f}
          {@const [fx, fy] = worldToScreen(f.at[0], f.at[1])}
          <circle cx={fx} cy={fy} r="8" fill="none" stroke={f.problem ? 'var(--alert)' : 'var(--warn)'} stroke-width="2" />
        {/each}
      {/if}
    </svg>

    <!-- Right Inspector -->
    <aside class="inspector">
      <div class="insp-section">
        <div class="section-label">{store.t('editor.inspector')}</div>
        {#if selectedWall}
          <div class="stack">
            <div class="mono id-tag">Wall {selectedWall.id}</div>
            <label class="fld">
              <span>Thickness (m)</span>
              <input class="input mono" type="number" step="0.02" bind:value={selectedWall.thickness} oninput={() => (dirty = true)} />
            </label>
            <div class="mono sub-info">Openings: {selectedWall.openings.length}</div>
            <button class="btn btn-danger btn-sm" onclick={deleteSelection}>
              <Icon name="trash" size={13} />
              {store.t('editor.delete')}
            </button>
          </div>
        {:else if selectedRoom}
          <div class="stack">
            <div class="mono id-tag">Room {selectedRoom.id}</div>
            <label class="fld">
              <span>Name</span>
              <input class="input" bind:value={selectedRoom.name} oninput={() => (dirty = true)} />
            </label>
            <label class="fld-inline">
              <span>Outdoor</span>
              <input type="checkbox" bind:checked={selectedRoom.outdoor} onchange={() => (dirty = true)} />
            </label>
            <button class="btn btn-danger btn-sm" onclick={deleteSelection}>
              <Icon name="trash" size={13} />
              {store.t('editor.delete')}
            </button>
          </div>
        {:else if selectedObj}
          <div class="stack">
            <div class="mono id-tag">{selectedObj.id}</div>
            <div class="xy-grid">
              <label class="fld"><span>X</span><input class="input mono" type="number" step="0.1" bind:value={selectedObj.pos[0]} oninput={() => (dirty = true)} /></label>
              <label class="fld"><span>Y</span><input class="input mono" type="number" step="0.1" bind:value={selectedObj.pos[1]} oninput={() => (dirty = true)} /></label>
              <label class="fld"><span>Z</span><input class="input mono" type="number" step="0.1" bind:value={selectedObj.pos[2]} oninput={() => (dirty = true)} /></label>
              <label class="fld"><span>Yaw°</span><input class="input mono" type="number" step="15" bind:value={selectedObj.yaw} oninput={() => (dirty = true)} /></label>
            </div>
            <label class="fld">
              <span>Entity</span>
              <input
                class="input mono"
                bind:value={selectedObj.entity}
                placeholder="light.kitchen"
                oninput={() => (dirty = true)}
              />
            </label>
            <input class="input" bind:value={entitySearch} placeholder="Filter HA entities…" />
            {#if filteredEntities.length > 0}
              <div class="entity-picker">
                {#each filteredEntities as ent (ent.id)}
                  <button
                    class="ep-row"
                    onclick={() => {
                      selectedObj.entity = ent.id;
                      dirty = true;
                    }}
                  >
                    <span>{ent.name}</span>
                    <span class="mono ep-id">{ent.id}</span>
                  </button>
                {/each}
              </div>
            {/if}
            <button class="btn btn-danger btn-sm" onclick={deleteSelection}>
              <Icon name="trash" size={13} />
              {store.t('editor.delete')}
            </button>
          </div>
        {:else}
          <p class="hint mono">Cursor: {cursorWorld[0].toFixed(1)}m, {cursorWorld[1].toFixed(1)}m</p>
        {/if}
      </div>

      <div class="insp-section">
        <div class="section-label">{store.t('editor.findings')} ({findings.length})</div>
        {#if store.liveValidation?.error}
          <div class="finding problem">{store.liveValidation.error}</div>
        {:else if findings.length === 0}
          <div class="hint">{store.t('editor.no_findings')}</div>
        {:else}
          {#each findings as f}
            <div class="finding" class:problem={f.problem}>
              <span class="mono">{f.kind}</span> · {f.floor}
            </div>
          {/each}
        {/if}
      </div>
    </aside>
  </div>
</div>

<style>
  .editor-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .ed-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 14px;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .ed-group {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .floor-sel {
    width: auto;
    height: 28px;
    font-size: 12px;
  }
  .preset-sel {
    width: 170px;
    height: 28px;
    font-size: 12px;
  }
  .sep-v {
    width: 1px;
    height: 20px;
    background: var(--border);
    margin: 0 2px;
  }
  .ed-body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr 290px;
  }
  .cad-svg {
    width: 100%;
    height: 100%;
    background: var(--bg);
    cursor: crosshair;
    touch-action: none;
  }
  .inspector {
    border-left: 1px solid var(--border);
    background: var(--panel);
    padding: 14px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  .insp-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .stack {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .id-tag {
    font-size: 12px;
    color: var(--edge);
  }
  .fld {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
    color: var(--dim);
  }
  .fld-inline {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12.5px;
  }
  .xy-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .entity-picker {
    max-height: 160px;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: var(--r-sm);
    background: var(--surface);
  }
  .ep-row {
    width: 100%;
    display: flex;
    flex-direction: column;
    padding: 6px 8px;
    border: 0;
    border-bottom: 1px solid var(--border);
    background: transparent;
    color: var(--text);
    text-align: left;
    font-size: 12px;
    cursor: pointer;
  }
  .ep-row:hover {
    background: var(--hover);
  }
  .ep-id {
    font-size: 10.5px;
    color: var(--faint);
  }
  .hint,
  .sub-info {
    font-size: 12px;
    color: var(--dim);
    margin: 0;
  }
  .finding {
    padding: 6px 8px;
    border-radius: var(--r-xs);
    background: color-mix(in oklab, var(--warn) 14%, var(--surface));
    color: var(--warn);
    font-size: 11.5px;
  }
  .finding.problem {
    background: color-mix(in oklab, var(--alert) 16%, var(--surface));
    color: var(--alert);
  }

  @media (max-width: 820px) {
    .ed-body {
      grid-template-columns: 1fr;
      grid-template-rows: 1fr 240px;
    }
    .inspector {
      border-left: 0;
      border-top: 1px solid var(--border);
    }
  }
</style>
