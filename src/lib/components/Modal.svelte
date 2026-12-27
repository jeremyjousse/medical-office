<script lang="ts">
  import type { Snippet } from 'svelte';
  import { appState } from '../state.svelte';

  interface Props {
    open: boolean;
    title: string;
    confirmLabel?: string;
    cancelLabel?: string;
    confirmVariant?: 'primary' | 'error';
    confirmDisabled?: boolean;
    loading?: boolean;
    boxClass?: string;
    hideActions?: boolean;
    children?: Snippet;
    footer?: Snippet;
    onConfirm?: () => void;
    onCancel: () => void;
  }

  let {
    open,
    title,
    confirmLabel,
    cancelLabel,
    confirmVariant = 'primary',
    confirmDisabled = false,
    loading = false,
    boxClass = '',
    hideActions = false,
    children,
    footer,
    onConfirm,
    onCancel,
  }: Props = $props();

  function handleEscapeKey(e: KeyboardEvent) {
    if (open && e.key === 'Escape' && !loading) {
      e.preventDefault();
      onCancel();
    }
  }
</script>

<svelte:window onkeydown={handleEscapeKey} />

{#if open}
  <div
    class="modal modal-open"
    role="dialog"
    aria-modal="true"
    aria-label={title}
    tabindex="-1"
    onclick={(e) => {
      if (e.target === e.currentTarget && !loading) onCancel();
    }}
    onkeydown={handleEscapeKey}
  >
    <div class={`modal-box ${boxClass}`}>
      <h3 class="text-lg font-bold">{title}</h3>
      <div class="text-base-content/80 py-4 text-sm">
        {@render children?.()}
      </div>
      {#if footer}
        <div class="modal-action flex-wrap gap-2">
          {@render footer()}
        </div>
      {:else if !hideActions}
        <div class="modal-action flex-wrap gap-2">
          <button type="button" class="btn btn-ghost" disabled={loading} onclick={onCancel}>
            {cancelLabel ?? appState.tr('cancel')}
          </button>
          <button
            type="button"
            class={confirmVariant === 'error' ? 'btn btn-error' : 'btn btn-primary'}
            disabled={loading || confirmDisabled}
            onclick={() => onConfirm?.()}
          >
            {#if loading}
              <span class="loading loading-spinner loading-xs"></span>
            {/if}
            {confirmLabel ?? appState.tr('confirm')}
          </button>
        </div>
      {/if}
    </div>
  </div>
{/if}
