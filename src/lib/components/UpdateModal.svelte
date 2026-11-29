<script lang="ts">
  import { AlertCircle, CheckCircle2, Download, RotateCcw } from '@lucide/svelte';
  import { appState } from '../state.svelte';
  import Modal from './Modal.svelte';

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    const kb = bytes / 1024;
    if (kb < 1024) return `${kb.toFixed(1)} KB`;
    return `${(kb / 1024).toFixed(1)} MB`;
  }

  let downloadPercent = $derived.by(() => {
    if (appState.updateTotalBytes === null || appState.updateTotalBytes <= 0) {
      return null;
    }
    return Math.min(
      100,
      Math.round((appState.updateDownloadedBytes / appState.updateTotalBytes) * 100),
    );
  });
</script>

<Modal
  open={appState.updateModalOpen}
  title={appState.tr('updateTitle')}
  loading={appState.updatePhase === 'downloading'}
  onCancel={() => appState.closeUpdateModal()}
>
  {#if appState.updatePhase === 'checking'}
    <div class="flex items-center gap-3 py-2">
      <span class="loading loading-spinner loading-md text-primary"></span>
      <span>{appState.tr('updateChecking')}</span>
    </div>
  {:else if appState.updatePhase === 'up-to-date'}
    <div class="flex items-center gap-3 py-2">
      <CheckCircle2 class="text-success h-5 w-5 shrink-0" />
      <span>
        {#if appState.updateCurrentVersion}
          {appState.tr('updateUpToDateVersion', { version: appState.updateCurrentVersion })}
        {:else}
          {appState.tr('updateUpToDate')}
        {/if}
      </span>
    </div>
  {:else if appState.updatePhase === 'available' && appState.pendingUpdate}
    <div class="space-y-3">
      <p class="text-base-content font-semibold">{appState.tr('updateAvailableTitle')}</p>
      <p>
        {appState.tr('updateAvailableBody', {
          version: appState.pendingUpdate.version,
          current: appState.pendingUpdate.currentVersion,
        })}
      </p>
      {#if appState.pendingUpdate.body?.trim()}
        <div class="space-y-1">
          <p class="text-xs font-semibold tracking-wide uppercase opacity-70">
            {appState.tr('updateReleaseNotes')}
          </p>
          <pre
            class="bg-base-200 max-h-40 overflow-y-auto rounded p-2.5 font-sans text-xs whitespace-pre-wrap">{appState.pendingUpdate.body.trim()}</pre>
        </div>
      {/if}
    </div>
  {:else if appState.updatePhase === 'downloading'}
    <div class="space-y-3 py-1">
      <p class="font-medium">{appState.tr('updateDownloading')}</p>
      {#if downloadPercent !== null && appState.updateTotalBytes !== null}
        <progress class="progress progress-primary w-full" value={downloadPercent} max="100"
        ></progress>
        <p class="text-xs opacity-75">
          {appState.tr('updateDownloadingProgress', {
            percent: downloadPercent,
            downloaded: formatBytes(appState.updateDownloadedBytes),
            total: formatBytes(appState.updateTotalBytes),
          })}
        </p>
      {:else}
        <progress class="progress progress-primary w-full"></progress>
        <p class="text-xs opacity-75">
          {appState.tr('updateDownloadedBytes', {
            downloaded: formatBytes(appState.updateDownloadedBytes),
          })}
        </p>
      {/if}
    </div>
  {:else if appState.updatePhase === 'ready-to-restart'}
    <div class="flex items-start gap-3 py-2">
      <CheckCircle2 class="text-success mt-0.5 h-5 w-5 shrink-0" />
      <div class="space-y-1">
        <p class="text-base-content font-semibold">{appState.tr('updateReadyTitle')}</p>
        <p>
          {appState.tr('updateReadyBody', {
            version: appState.pendingUpdate?.version ?? '',
          })}
        </p>
      </div>
    </div>
  {:else if appState.updatePhase === 'error'}
    <div class="flex items-start gap-3 py-2">
      <AlertCircle class="text-error mt-0.5 h-5 w-5 shrink-0" />
      <p class="text-error break-words">
        {appState.tr('updateCheckFailed', { error: appState.updateError ?? '' })}
      </p>
    </div>
  {/if}

  {#snippet footer()}
    {#if appState.updatePhase === 'checking' || appState.updatePhase === 'up-to-date'}
      <button type="button" class="btn btn-primary" onclick={() => appState.closeUpdateModal()}>
        {appState.tr('close')}
      </button>
    {:else if appState.updatePhase === 'available'}
      <button type="button" class="btn btn-ghost" onclick={() => appState.closeUpdateModal()}>
        {appState.tr('updateLater')}
      </button>
      <button
        type="button"
        class="btn btn-primary gap-1.5"
        onclick={() => appState.installPendingUpdate()}
      >
        <Download class="h-4 w-4" />
        {appState.tr('updateDownloadInstall')}
      </button>
    {:else if appState.updatePhase === 'downloading'}
      <button type="button" class="btn btn-ghost" disabled>
        <span class="loading loading-spinner loading-xs"></span>
        {appState.tr('updateDownloading')}
      </button>
    {:else if appState.updatePhase === 'ready-to-restart'}
      <button type="button" class="btn btn-ghost" onclick={() => appState.closeUpdateModal()}>
        {appState.tr('updateLater')}
      </button>
      <button
        type="button"
        class="btn btn-primary gap-1.5"
        onclick={() => appState.restartToApplyUpdate()}
      >
        <RotateCcw class="h-4 w-4" />
        {appState.tr('updateRestartNow')}
      </button>
    {:else if appState.updatePhase === 'error'}
      <button type="button" class="btn btn-ghost" onclick={() => appState.closeUpdateModal()}>
        {appState.tr('close')}
      </button>
      <button type="button" class="btn btn-primary" onclick={() => appState.checkUpdatesManually()}>
        {appState.tr('updateRetry')}
      </button>
    {/if}
  {/snippet}
</Modal>
