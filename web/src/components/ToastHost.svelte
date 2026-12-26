<script lang="ts">
  import { store } from '../lib/store.svelte';
</script>

{#if store.toasts.length > 0}
  <div class="toasts" aria-live="polite">
    {#each store.toasts as toast (toast.id)}
      <div class="toast tone-{toast.tone}">
        <span class="dot dot-{toast.tone === 'info' ? 'dim' : toast.tone}"></span>
        <span>{toast.text}</span>
      </div>
    {/each}
  </div>
{/if}

<style>
  .toasts {
    position: fixed;
    left: 50%;
    bottom: calc(20px + var(--safe-bottom));
    transform: translateX(-50%);
    display: flex;
    flex-direction: column;
    gap: 6px;
    z-index: 120;
    pointer-events: none;
    max-width: min(420px, calc(100vw - 24px));
  }
  @media (max-width: 760px) {
    .toasts {
      bottom: calc(var(--tabbar-h) + 16px + var(--safe-bottom));
    }
  }
  .toast {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 14px;
    border-radius: var(--r-pill);
    background: var(--panel);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-md);
    font-size: 13px;
    color: var(--text);
  }
</style>
