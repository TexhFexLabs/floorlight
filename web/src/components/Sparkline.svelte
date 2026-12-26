<script lang="ts">
  import type { SeriesHistory } from '../lib/types';

  let {
    series,
    height = 72,
    unit = '',
    warn = null,
    crit = null,
    color = 'var(--edge)',
  }: {
    series: SeriesHistory | undefined;
    height?: number;
    unit?: string;
    warn?: number | null;
    crit?: number | null;
    color?: string;
  } = $props();

  let hoverIdx = $state<number | null>(null);

  const chart = $derived.by(() => {
    const buckets = series?.buckets ?? [];
    const pts: { i: number; min: number; avg: number; max: number }[] = [];
    for (let i = 0; i < buckets.length; i++) {
      const b = buckets[i];
      if (b && Number.isFinite(b[1])) {
        pts.push({ i, min: b[0], avg: b[1], max: b[2] });
      }
    }
    if (pts.length < 2) return null;

    let lo = Infinity;
    let hi = -Infinity;
    for (const p of pts) {
      if (p.min < lo) lo = p.min;
      if (p.max > hi) hi = p.max;
    }
    if (warn !== null && Number.isFinite(warn)) hi = Math.max(hi, warn);
    if (crit !== null && Number.isFinite(crit)) hi = Math.max(hi, crit);
    if (hi - lo < 1e-4) {
      lo -= 1;
      hi += 1;
    }
    const pad = (hi - lo) * 0.08;
    lo -= pad;
    hi += pad;

    const w = 280;
    const h = height;
    const n = Math.max(1, buckets.length - 1);
    const sx = (idx: number) => (idx / n) * w;
    const sy = (val: number) => h - 4 - ((val - lo) / (hi - lo)) * (h - 8);

    const line = pts.map((p, k) => `${k === 0 ? 'M' : 'L'}${sx(p.i).toFixed(1)},${sy(p.avg).toFixed(1)}`).join(' ');
    const area = `${line} L${sx(pts[pts.length - 1].i).toFixed(1)},${h} L${sx(pts[0].i).toFixed(1)},${h} Z`;
    const bandTop = pts.map((p, k) => `${k === 0 ? 'M' : 'L'}${sx(p.i).toFixed(1)},${sy(p.max).toFixed(1)}`).join(' ');
    const bandBot = [...pts].reverse().map((p) => `L${sx(p.i).toFixed(1)},${sy(p.min).toFixed(1)}`).join(' ');
    const band = `${bandTop} ${bandBot} Z`;

    return {
      w,
      h,
      pts,
      lo,
      hi,
      line,
      area,
      band,
      warnY: warn !== null ? sy(warn) : null,
      critY: crit !== null ? sy(crit) : null,
      sx,
      sy,
    };
  });

  const hovered = $derived.by(() => {
    if (!chart || hoverIdx === null) return null;
    const pt = chart.pts[Math.max(0, Math.min(chart.pts.length - 1, hoverIdx))];
    if (!pt || !series) return null;
    const minsAgo = series.buckets.length - 1 - pt.i;
    const d = new Date((series.end_minute - minsAgo) * 60_000);
    const hh = String(d.getHours()).padStart(2, '0');
    const mm = String(d.getMinutes()).padStart(2, '0');
    return {
      val: pt.avg.toFixed(1),
      time: `${hh}:${mm}`,
      x: chart.sx(pt.i),
      y: chart.sy(pt.avg),
    };
  });

  function onPointerMove(e: PointerEvent) {
    if (!chart) return;
    const svg = e.currentTarget as SVGSVGElement;
    const rect = svg.getBoundingClientRect();
    const frac = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    hoverIdx = Math.round(frac * (chart.pts.length - 1));
  }
</script>

{#if chart}
  <div class="spark-wrap">
    <svg
      viewBox="0 0 {chart.w} {chart.h}"
      preserveAspectRatio="none"
      class="spark"
      style="height: {height}px;"
      role="img"
      aria-label="24h history chart"
      onpointermove={onPointerMove}
      onpointerleave={() => (hoverIdx = null)}
    >
      <path d={chart.area} fill={color} opacity="0.10" />
      <path d={chart.band} fill={color} opacity="0.16" />
      {#if chart.warnY !== null}
        <line x1="0" x2={chart.w} y1={chart.warnY} y2={chart.warnY} stroke="var(--warn)" stroke-dasharray="3 3" stroke-width="1" opacity="0.7" />
      {/if}
      {#if chart.critY !== null}
        <line x1="0" x2={chart.w} y1={chart.critY} y2={chart.critY} stroke="var(--alert)" stroke-dasharray="3 3" stroke-width="1" opacity="0.8" />
      {/if}
      <path d={chart.line} fill="none" stroke={color} stroke-width="1.6" stroke-linejoin="round" />
      {#if hovered}
        <line x1={hovered.x} x2={hovered.x} y1="0" y2={chart.h} stroke="var(--dim)" stroke-width="0.8" opacity="0.5" />
        <circle cx={hovered.x} cy={hovered.y} r="3" fill={color} />
      {/if}
    </svg>
    {#if hovered}
      <div class="spark-tip mono">
        {hovered.val}{unit ? ` ${unit}` : ''} · {hovered.time}
      </div>
    {/if}
  </div>
{/if}

<style>
  .spark-wrap {
    position: relative;
    width: 100%;
  }
  .spark {
    display: block;
    width: 100%;
    overflow: visible;
    cursor: crosshair;
  }
  .spark-tip {
    position: absolute;
    top: 2px;
    right: 4px;
    font-size: 11px;
    padding: 2px 6px;
    border-radius: var(--r-xs);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    color: var(--text);
    pointer-events: none;
  }
</style>
