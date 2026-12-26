<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { store } from '../lib/store.svelte';
  import { SceneEngine, type ProjectedLabel } from '../scene/SceneEngine';
  import Overlays3D from './Overlays3D.svelte';
  import SceneChrome from './SceneChrome.svelte';

  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let stageEl = $state<HTMLDivElement | null>(null);
  let engine = $state<SceneEngine | null>(null);
  let labels = $state<ProjectedLabel[]>([]);
  let cameraDist = $state(16);
  let stageW = $state(1200);
  let stageH = $state(800);
  let showStatsHud = $state(false);

  onMount(() => {
    showStatsHud = new URLSearchParams(window.location.search).get('stats') === '1';
    if (!canvasEl) return;
    const eng = new SceneEngine(canvasEl, {
      onPickObject: (id) => store.selectObject(id),
      onPickRoom: (id) => store.selectRoom(id),
      onClearSelection: () => {
        store.selectedObjectId = null;
        store.selectedRoomId = null;
      },
      onStats: (st) => {
        store.rendererStats = st;
      },
      onProjectOverlays: (nextLabels, dist) => {
        labels = nextLabels;
        cameraDist = dist;
        if (stageEl) {
          stageW = stageEl.clientWidth;
          stageH = stageEl.clientHeight;
        }
      },
    });
    engine = eng;

    return () => {
      eng.destroy();
      engine = null;
    };
  });

  onDestroy(() => {
    engine?.destroy();
  });

  // Strict render-on-demand pause whenever 2D page is active
  $effect(() => {
    engine?.setPaused(store.page !== 'home');
  });

  // Quality & motion sync
  $effect(() => {
    engine?.setQuality(store.effectiveQuality);
    engine?.setReducedMotion(store.localReducedMotion);
  });

  // Palette sync
  $effect(() => {
    engine?.setPalette(store.palette);
  });

  // Geometry sync
  $effect(() => {
    if (engine && store.house && store.geometry) {
      engine.setGeometry(store.house, store.geometry);
    }
  });

  // Live entities sync
  $effect(() => {
    const _v = store.entityVersion;
    void _v;
    engine?.setEntities(store.entities);
  });

  // View state sync
  $effect(() => {
    engine?.setViewState({
      activeFloorIdx: store.activeFloorIdx,
      cutawayMode: store.cutawayMode,
      heatmapMode: store.heatmapMode,
      showRoof: store.showRoof,
      showXray: store.showXray,
      exploded: store.exploded,
      selectedObjectId: store.selectedObjectId,
      selectedRoomId: store.selectedRoomId,
      offline: !store.wsConnected || store.haStatus.state !== 'connected',
    });
  });

  // Shift stage cleanly when desktop right drawer OR mobile bottom sheet is open
  $effect(() => {
    const hasDrawer = Boolean(store.selectedObjectId || store.selectedRoomId);
    const isDesktop = stageW >= 900;
    const shiftX = hasDrawer && isDesktop ? 160 : 0;
    const shiftY = hasDrawer && !isDesktop ? Math.round(stageH * 0.21) : 0;
    engine?.setStageShift(shiftX, shiftY);
  });

  // Focus target animations
  $effect(() => {
    const ft = store.focusTarget;
    if (ft && engine) {
      engine.cam.focusPoint(ft.x, ft.y, ft.z, { span: ft.span, kind: ft.kind });
      engine.requestRender();
    }
  });

  // Explicit toolbar camera actions
  $effect(() => {
    const act = store.cameraAction;
    if (!act || !engine) return;
    if (act.kind === 'zoomIn') engine.cam.zoom(0.78);
    else if (act.kind === 'zoomOut') engine.cam.zoom(1.28);
    else if (act.kind === 'north') engine.cam.alignNorth(store.house?.north_deg ?? 0);
    else if (act.kind === 'home') engine.resetHomeCamera();
    engine.requestRender();
  });
</script>

<div class="stage" bind:this={stageEl} class:hidden={store.page !== 'home'}>
  <canvas bind:this={canvasEl} class="stage-canvas"></canvas>

  {#if store.house && store.geometry}
    <Overlays3D {labels} {cameraDist} {stageW} {stageH} />
    <SceneChrome />
  {:else if store.wsConnected && !store.geometryLoading && !store.house}
    <div class="empty-stage">
      <div class="empty-card card">
        <h3>{store.t('scene.no_house')}</h3>
        {#if store.isAdmin}
          <button class="btn btn-primary" onclick={() => (store.page = 'editor')}>
            {store.t('scene.open_editor')}
          </button>
        {/if}
      </div>
    </div>
  {/if}

  {#if showStatsHud}
    <div class="stats-hud mono">
      {store.rendererStats.quality.toUpperCase()} · {store.rendererStats.dpr.toFixed(1)}× ·
      {store.rendererStats.drawMs.toFixed(2)}ms · #{store.rendererStats.framesRendered}
    </div>
  {/if}
</div>

<style>
  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    width: 100%;
    overflow: hidden;
    touch-action: none;
  }
  .stage.hidden {
    display: none;
  }
  .stage-canvas {
    display: block;
    width: 100%;
    height: 100%;
    cursor: grab;
  }
  .stage-canvas:active {
    cursor: grabbing;
  }
  .empty-stage {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none;
  }
  .empty-card {
    pointer-events: auto;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    padding: 24px 28px;
  }
  .empty-card h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 500;
  }
  .stats-hud {
    position: absolute;
    top: 10px;
    right: 12px;
    padding: 4px 8px;
    border-radius: var(--r-xs);
    background: rgba(0, 0, 0, 0.72);
    border: 1px solid var(--border);
    color: var(--ok);
    font-size: 11px;
    pointer-events: none;
    z-index: 45;
  }
  @media (max-width: 760px) {
    .stats-hud {
      left: 10px;
      right: auto;
    }
  }
</style>
