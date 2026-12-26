<script lang="ts">
  import { store } from '../lib/store.svelte';

  let dialogEl = $state<HTMLDialogElement | null>(null);

  $effect(() => {
    if (!dialogEl) return;
    if (store.confirmDialog) {
      if (!dialogEl.open) dialogEl.showModal();
    } else if (dialogEl.open) {
      dialogEl.close();
    }
  });

  function cancel() {
    store.confirmDialog = null;
  }

  function ok() {
    const fn = store.confirmDialog?.onConfirm;
    store.confirmDialog = null;
    fn?.();
  }
</script>

<dialog
  bind:this={dialogEl}
  class="fl-dialog confirm-dialog"
  onclose={cancel}
  onclick={(e) => {
    if (e.target === dialogEl) cancel();
  }}
>
  {#if store.confirmDialog}
    <div class="confirm-body">
      <h3>{store.confirmDialog.title}</h3>
      <p>{store.confirmDialog.message}</p>
      <div class="confirm-actions">
        <button class="btn" onclick={cancel}>{store.t('common.cancel')}</button>
        <button
          class="btn"
          class:btn-danger={store.confirmDialog.danger}
          class:btn-primary={!store.confirmDialog.danger}
          onclick={ok}
        >
          {store.confirmDialog.confirmLabel || store.t('common.confirm')}
        </button>
      </div>
    </div>
  {/if}
</dialog>

<style>
  .confirm-dialog {
    max-width: 400px;
  }
  .confirm-body {
    padding: 20px;
  }
  h3 {
    margin: 0 0 8px 0;
    font-size: 16px;
    font-weight: 600;
  }
  p {
    margin: 0 0 18px 0;
    font-size: 13.5px;
    color: var(--dim);
    line-height: 1.5;
  }
  .confirm-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
