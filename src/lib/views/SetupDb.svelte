<script lang="ts">
  import { Database, FolderOpen, PlusCircle } from '@lucide/svelte';
  import { createEmptyDb, importSqliteDb, parseApiError, pickSqliteFile } from '../api';
  import { appState } from '../state.svelte';

  let busyAction = $state<'import' | 'create' | null>(null);

  async function handleImport() {
    busyAction = 'import';
    try {
      const sourcePath = await pickSqliteFile();
      if (!sourcePath) {
        busyAction = null;
        return;
      }
      const status = await importSqliteDb(sourcePath);
      await appState.applyDbStatus(status);
      appState.addFlash('success', appState.tr('setupImportedSuccess'));
      if (status.needs_office_setup) {
        appState.navigate('/office/edit');
      } else {
        appState.navigate('/');
      }
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      busyAction = null;
    }
  }

  async function handleCreateEmpty() {
    busyAction = 'create';
    try {
      const status = await createEmptyDb();
      await appState.applyDbStatus(status);
      appState.addFlash('success', appState.tr('setupCreatedSuccess'));
      appState.navigate('/office/edit');
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      busyAction = null;
    }
  }
</script>

<div class="mx-auto max-w-3xl px-4 py-10">
  <div class="mb-8 text-center">
    <div class="bg-primary/10 mb-3 inline-flex h-14 w-14 items-center justify-center rounded-2xl">
      <Database class="text-primary h-7 w-7" />
    </div>
    <h1 class="text-2xl font-bold">{appState.tr('setupTitle')}</h1>
    <p class="text-base-content/70 mx-auto mt-2 max-w-xl">{appState.tr('setupSubtitle')}</p>
  </div>

  <div class="grid grid-cols-1 gap-6 md:grid-cols-2">
    <div class="card bg-base-100 border-base-300 border shadow-xs">
      <div class="card-body">
        <div class="text-primary flex items-center gap-2 font-semibold">
          <FolderOpen class="h-5 w-5" />
          <h2 class="card-title text-lg">{appState.tr('setupImportTitle')}</h2>
        </div>
        <p class="text-base-content/75 flex-1 text-sm">{appState.tr('setupImportDesc')}</p>
        <div class="card-actions mt-4 justify-end">
          <button
            type="button"
            class="btn btn-primary w-full"
            disabled={busyAction !== null}
            onclick={handleImport}
          >
            {#if busyAction === 'import'}
              <span class="loading loading-spinner loading-xs"></span>
            {/if}
            {appState.tr('setupImportBtn')}
          </button>
        </div>
      </div>
    </div>

    <div class="card bg-base-100 border-base-300 border shadow-xs">
      <div class="card-body">
        <div class="text-secondary flex items-center gap-2 font-semibold">
          <PlusCircle class="h-5 w-5" />
          <h2 class="card-title text-lg">{appState.tr('setupCreateTitle')}</h2>
        </div>
        <p class="text-base-content/75 flex-1 text-sm">{appState.tr('setupCreateDesc')}</p>
        <div class="card-actions mt-4 justify-end">
          <button
            type="button"
            class="btn btn-outline btn-secondary w-full"
            disabled={busyAction !== null}
            onclick={handleCreateEmpty}
          >
            {#if busyAction === 'create'}
              <span class="loading loading-spinner loading-xs"></span>
            {/if}
            {appState.tr('setupCreateBtn')}
          </button>
        </div>
      </div>
    </div>
  </div>
</div>
