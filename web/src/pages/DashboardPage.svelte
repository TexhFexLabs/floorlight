<script lang="ts">
  import { store } from '../lib/store.svelte';
  import type { DashTile, MetricKind, ServerDash } from '../lib/types';
  import Icon from '../components/Icon.svelte';
  import Sparkline from '../components/Sparkline.svelte';

  let selectedServerId = $state<string>('');
  let configOpen = $state(false);
  let draftServers = $state<ServerDash[]>([]);
  let configDialog = $state<HTMLDialogElement | null>(null);

  const servers = $derived(store.dashboards.servers);
  const activeServer = $derived.by(() => {
    if (servers.length === 0) return null;
    return servers.find((s) => s.id === selectedServerId) ?? servers[0];
  });

  // Request 24h history whenever active server changes
  $effect(() => {
    const srv = activeServer;
    if (!srv) return;
    const ids: string[] = [];
    for (const tile of srv.tiles) {
      if (['cpu_percent', 'ram_percent', 'temperature', 'load', 'net_rx', 'net_tx', 'generic'].includes(tile.metric)) {
        for (const e of tile.entities) ids.push(e);
      }
    }
    if (ids.length > 0) store.requestHistory(ids);
  });

  $effect(() => {
    if (!configDialog) return;
    if (configOpen) {
      if (!configDialog.open) configDialog.showModal();
    } else if (configDialog.open) {
      configDialog.close();
    }
  });

  function tileStateTone(tile: DashTile): 'ok' | 'warn' | 'alert' | 'dim' {
    const _v = store.entityVersion;
    void _v;
    if (tile.metric === 'services') {
      const anyDown = tile.entities.some((e) => {
        const st = store.getEntity(e)?.state;
        return st === 'off' || st === 'stopped' || st === 'failed' || st === 'unavailable';
      });
      return anyDown ? 'alert' : 'ok';
    }
    const val = Number(store.getEntity(tile.entities[0])?.state);
    if (!Number.isFinite(val)) return 'dim';
    if (tile.crit !== null && val >= tile.crit) return 'alert';
    if (tile.warn !== null && val >= tile.warn) return 'warn';
    return 'ok';
  }

  function serverTone(s: ServerDash): 'ok' | 'warn' | 'alert' | 'dim' {
    let worst: 'ok' | 'warn' | 'alert' | 'dim' = 'ok';
    for (const t of s.tiles) {
      const tone = tileStateTone(t);
      if (tone === 'alert') return 'alert';
      if (tone === 'warn') worst = 'warn';
    }
    return worst;
  }

  function formatTileVal(tile: DashTile, entityId: string): string {
    const _v = store.entityVersion;
    void _v;
    const st = store.getEntity(entityId);
    if (!st) return '—';
    const num = Number(st.state);
    const unit = String(st.attributes?.unit_of_measurement ?? '');
    if (Number.isFinite(num)) {
      const digits = tile.metric === 'load' ? 2 : tile.metric === 'cpu_percent' || tile.metric === 'ram_percent' ? 0 : 1;
      return `${num.toFixed(digits)}${unit ? ` ${unit}` : ''}`;
    }
    return st.state;
  }

  const kpiTiles = $derived(
    (activeServer?.tiles ?? []).filter((t) =>
      ['cpu_percent', 'ram_percent', 'temperature', 'load', 'uptime'].includes(t.metric),
    ),
  );
  const chartTiles = $derived(
    (activeServer?.tiles ?? []).filter((t) =>
      ['cpu_percent', 'ram_percent', 'temperature', 'net_rx', 'net_tx', 'generic'].includes(t.metric),
    ),
  );
  const diskTiles = $derived((activeServer?.tiles ?? []).filter((t) => t.metric === 'disk'));
  const serviceTiles = $derived((activeServer?.tiles ?? []).filter((t) => t.metric === 'services'));

  function openConfig() {
    draftServers = structuredClone($state.snapshot(store.dashboards.servers));
    configOpen = true;
  }

  function addServer() {
    const id = `server_${Date.now().toString(36)}`;
    draftServers = [
      ...draftServers,
      {
        id,
        name: `Server ${draftServers.length + 1}`,
        tiles: [{ metric: 'cpu_percent', label: 'CPU', entities: [], warn: 80, crit: 95 }],
      },
    ];
  }

  function saveConfig() {
    store.send({ type: 'set_dashboards', dashboards: { servers: draftServers } });
    configOpen = false;
    store.toast(store.t('common.done'), 'ok');
  }

  const METRICS: MetricKind[] = [
    'cpu_percent',
    'ram_percent',
    'temperature',
    'load',
    'disk',
    'net_rx',
    'net_tx',
    'uptime',
    'services',
    'generic',
  ];
</script>

<div class="page-scroll">
  <div class="dash-head">
    <div class="server-pills">
      {#each servers as s (s.id)}
        <button
          class="srv-pill"
          class:active={activeServer?.id === s.id}
          onclick={() => (selectedServerId = s.id)}
        >
          <span class="dot dot-{serverTone(s)}"></span>
          <span>{s.name}</span>
        </button>
      {/each}
    </div>
    {#if store.isAdmin}
      <button class="btn btn-sm" onclick={openConfig}>
        <Icon name="sliders" size={14} />
        {store.t('dash.configure')}
      </button>
    {/if}
  </div>

  {#if !activeServer}
    <div class="card empty-box">
      <Icon name="server" size={28} />
      <p>{store.t('dash.empty')}</p>
      {#if store.isAdmin}
        <button class="btn btn-primary" onclick={openConfig}>{store.t('dash.configure')}</button>
      {/if}
    </div>
  {:else}
    <!-- KPI Subgrid Strip -->
    {#if kpiTiles.length > 0}
      <section class="kpi-grid">
        {#each kpiTiles as tile, i (tile.metric + i)}
          {@const tone = tileStateTone(tile)}
          <div class="card kpi-card tone-{tone}">
            <div class="kpi-top">
              <span class="kpi-name">{tile.label || tile.metric.replace('_', ' ')}</span>
              <span class="dot dot-{tone}"></span>
            </div>
            <div class="kpi-value mono">{formatTileVal(tile, tile.entities[0] ?? '')}</div>
          </div>
        {/each}
      </section>
    {/if}

    <!-- 24h Interactive Charts -->
    {#if chartTiles.length > 0}
      <section class="chart-grid">
        {#each chartTiles as tile, i (tile.metric + i)}
          {@const eid = tile.entities[0] ?? ''}
          {@const st = store.getEntity(eid)}
          {@const tone = tileStateTone(tile)}
          <div class="card chart-card">
            <div class="chart-head">
              <div>
                <div class="chart-title">{tile.label || store.friendlyName(eid, tile.metric)}</div>
                <div class="chart-sub mono">{eid}</div>
              </div>
              <div class="chart-val mono tone-text-{tone}">{formatTileVal(tile, eid)}</div>
            </div>
            <Sparkline
              series={store.history[eid]}
              height={92}
              unit={String(st?.attributes?.unit_of_measurement ?? '')}
              warn={tile.warn}
              crit={tile.crit}
              color={tone === 'alert' ? 'var(--alert)' : tone === 'warn' ? 'var(--warn)' : 'var(--edge)'}
            />
          </div>
        {/each}
      </section>
    {/if}

    <!-- Disk / Mount CellBars -->
    {#if diskTiles.length > 0}
      <section class="card">
        <div class="section-label">{store.t('dash.mounts')}</div>
        <div class="disk-list">
          {#each diskTiles as tile}
            {#each tile.entities as eid (eid)}
              {@const val = Number(store.getEntity(eid)?.state)}
              {@const pct = Number.isFinite(val) ? Math.max(0, Math.min(100, val)) : 0}
              {@const tone =
                tile.crit !== null && pct >= tile.crit
                  ? 'alert'
                  : tile.warn !== null && pct >= tile.warn
                    ? 'warn'
                    : 'ok'}
              <div class="disk-row">
                <div class="disk-head">
                  <span>{store.friendlyName(eid)}</span>
                  <span class="mono">{formatTileVal(tile, eid)}</span>
                </div>
                <div class="bar-track">
                  <div class="bar-fill fill-{tone}" style="width: {pct}%;"></div>
                </div>
              </div>
            {/each}
          {/each}
        </div>
      </section>
    {/if}

    <!-- Services Table -->
    {#if serviceTiles.length > 0}
      <section class="card">
        <div class="section-label">{store.t('dash.services')}</div>
        <div class="svc-grid">
          {#each serviceTiles as tile}
            {#each tile.entities as eid (eid)}
              {@const st = store.getEntity(eid)}
              {@const ok = st && !['off', 'stopped', 'failed', 'unavailable'].includes(st.state)}
              <div class="svc-row">
                <span class="dot" class:dot-ok={ok} class:dot-alert={!ok}></span>
                <span class="svc-name">{store.friendlyName(eid)}</span>
                <span class="svc-state mono">{st?.state ?? '—'}</span>
              </div>
            {/each}
          {/each}
        </div>
      </section>
    {/if}
  {/if}
</div>

<!-- Admin Server Config Dialog -->
<dialog bind:this={configDialog} class="fl-dialog cfg-dialog" onclose={() => (configOpen = false)}>
  <div class="cfg-head">
    <h3>{store.t('dash.configure')}</h3>
    <button class="btn btn-sm" onclick={addServer}>
      <Icon name="plus" size={14} />
      {store.t('dash.add_server')}
    </button>
  </div>
  <div class="cfg-body">
    {#each draftServers as srv, si (srv.id)}
      <div class="cfg-server">
        <div class="cfg-srv-row">
          <input class="input" bind:value={srv.name} placeholder="Server name" />
          <button
            class="btn btn-danger btn-icon"
            onclick={() => (draftServers = draftServers.filter((_, i) => i !== si))}
            title={store.t('dash.remove_server')}
          >
            <Icon name="trash" size={14} />
          </button>
        </div>
        {#each srv.tiles as tile, ti}
          <div class="cfg-tile">
            <select class="select" bind:value={tile.metric}>
              {#each METRICS as m}<option value={m}>{m}</option>{/each}
            </select>
            <input
              class="input"
              placeholder="sensor.cpu, sensor.mem"
              value={tile.entities.join(', ')}
              onchange={(e) => {
                tile.entities = (e.currentTarget as HTMLInputElement).value
                  .split(',')
                  .map((x) => x.trim())
                  .filter(Boolean);
              }}
            />
            <button
              class="btn btn-ghost btn-icon"
              onclick={() => (srv.tiles = srv.tiles.filter((_, i) => i !== ti))}
            >
              <Icon name="x" size={14} />
            </button>
          </div>
        {/each}
        <button
          class="btn btn-sm"
          onclick={() =>
            (srv.tiles = [...srv.tiles, { metric: 'generic', label: null, entities: [], warn: null, crit: null }])}
        >
          <Icon name="plus" size={13} /> Tile
        </button>
      </div>
    {/each}
  </div>
  <div class="cfg-foot">
    <button class="btn" onclick={() => (configOpen = false)}>{store.t('dash.cancel')}</button>
    <button class="btn btn-primary" onclick={saveConfig}>{store.t('dash.save')}</button>
  </div>
</dialog>

<style>
  .dash-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 18px;
    flex-wrap: wrap;
  }
  .server-pills {
    display: flex;
    align-items: center;
    gap: 6px;
    overflow-x: auto;
    max-width: 100%;
  }
  .srv-pill {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    padding: 0 14px;
    border-radius: var(--r-pill);
    border: 1px solid var(--border);
    background: var(--panel);
    color: var(--dim);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }
  .srv-pill.active {
    background: var(--card);
    border-color: var(--border-strong);
    color: var(--text);
  }
  .empty-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    padding: 48px 20px;
    color: var(--dim);
    text-align: center;
  }
  .kpi-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(165px, 1fr));
    gap: 12px;
    margin-bottom: 16px;
  }
  .kpi-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .kpi-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .kpi-name {
    font-size: 12px;
    color: var(--dim);
    text-transform: capitalize;
  }
  .kpi-value {
    font-size: 24px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .chart-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
    gap: 12px;
    margin-bottom: 16px;
  }
  .chart-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .chart-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 10px;
  }
  .chart-title {
    font-size: 13.5px;
    font-weight: 600;
  }
  .chart-sub {
    font-size: 11px;
    color: var(--faint);
  }
  .chart-val {
    font-size: 18px;
    font-weight: 600;
    white-space: nowrap;
  }
  .tone-text-alert {
    color: var(--alert);
  }
  .tone-text-warn {
    color: var(--warn);
  }
  .disk-list {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .disk-head {
    display: flex;
    justify-content: space-between;
    font-size: 13px;
    margin-bottom: 5px;
  }
  .bar-track {
    height: 8px;
    border-radius: 999px;
    background: var(--surface);
    overflow: hidden;
  }
  .bar-fill {
    height: 100%;
    border-radius: 999px;
    transition: width var(--t-med) var(--ease);
  }
  .fill-ok {
    background: var(--edge);
  }
  .fill-warn {
    background: var(--warn);
  }
  .fill-alert {
    background: var(--alert);
  }
  .svc-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 8px;
  }
  .svc-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: var(--r-sm);
    background: var(--card);
    border: 1px solid var(--border);
  }
  .svc-name {
    flex: 1;
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .svc-state {
    font-size: 11.5px;
    color: var(--dim);
  }
  .cfg-dialog {
    max-width: 600px;
  }
  .cfg-head,
  .cfg-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border);
  }
  .cfg-foot {
    border-bottom: 0;
    border-top: 1px solid var(--border);
    justify-content: flex-end;
    gap: 8px;
  }
  .cfg-head h3 {
    margin: 0;
    font-size: 15px;
  }
  .cfg-body {
    padding: 16px 18px;
    max-height: 55dvh;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .cfg-server {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .cfg-srv-row,
  .cfg-tile {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .cfg-tile select {
    width: 150px;
    flex-shrink: 0;
  }
</style>
