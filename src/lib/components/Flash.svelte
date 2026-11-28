<script lang="ts">
  import { X, CheckCircle2, AlertCircle, Info, AlertTriangle } from '@lucide/svelte';
  import { appState, type FlashType } from '../state.svelte';

  function alertClass(type: FlashType): string {
    switch (type) {
      case 'success':
        return 'alert-success';
      case 'error':
        return 'alert-error';
      case 'warning':
        return 'alert-warning';
      case 'info':
      default:
        return 'alert-info';
    }
  }
</script>

{#if appState.flashes.length > 0}
  <div class="mx-auto max-w-7xl space-y-2 px-4 pt-4" role="status" aria-live="polite">
    {#each appState.flashes as flash (flash.id)}
      <div class={`alert ${alertClass(flash.type)} flex items-center justify-between shadow-sm`}>
        <div class="flex items-center gap-2">
          {#if flash.type === 'success'}
            <CheckCircle2 class="h-5 w-5 shrink-0" />
          {:else if flash.type === 'error'}
            <AlertCircle class="h-5 w-5 shrink-0" />
          {:else if flash.type === 'warning'}
            <AlertTriangle class="h-5 w-5 shrink-0" />
          {:else}
            <Info class="h-5 w-5 shrink-0" />
          {/if}
          <span>{flash.message}</span>
        </div>
        <button
          type="button"
          class="btn btn-ghost btn-xs btn-square"
          aria-label={appState.tr('close')}
          onclick={() => appState.dismissFlash(flash.id)}
        >
          <X class="h-4 w-4" />
        </button>
      </div>
    {/each}
  </div>
{/if}
