<script lang="ts">
  import { onMount } from 'svelte';
  import {
    exportSqliteDb,
    importSqliteDb,
    onNativeMenuAction,
    parseApiError,
    pickSaveSqliteFile,
    pickSqliteFile,
    syncNativeMenu,
  } from './lib/api';
  import Flash from './lib/components/Flash.svelte';
  import Modal from './lib/components/Modal.svelte';
  import Navbar from './lib/components/Navbar.svelte';
  import UpdateModal from './lib/components/UpdateModal.svelte';
  import { appState } from './lib/state.svelte';
  import BankAccounts from './lib/views/BankAccounts.svelte';
  import BankDeposits from './lib/views/BankDeposits.svelte';
  import Home from './lib/views/Home.svelte';
  import OfficeEdit from './lib/views/OfficeEdit.svelte';
  import PatientForm from './lib/views/PatientForm.svelte';
  import PatientImport from './lib/views/PatientImport.svelte';
  import PatientShow from './lib/views/PatientShow.svelte';
  import PatientsList from './lib/views/PatientsList.svelte';
  import PaymentListing from './lib/views/PaymentListing.svelte';
  import Payments from './lib/views/Payments.svelte';
  import Practitioners from './lib/views/Practitioners.svelte';
  import SetupDb from './lib/views/SetupDb.svelte';
  import TreatmentShow from './lib/views/TreatmentShow.svelte';
  import TreatmentTypes from './lib/views/TreatmentTypes.svelte';
  import Treatments from './lib/views/Treatments.svelte';

  let pendingImportPath = $state<string | null>(null);
  let importBusy = $state(false);

  async function handleStartImport() {
    if (!appState.isInitialized || importBusy) return;
    try {
      const selected = await pickSqliteFile();
      if (!selected) return;
      pendingImportPath = selected;
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    }
  }

  async function confirmImport() {
    if (!pendingImportPath) return;
    importBusy = true;
    try {
      const status = await importSqliteDb(pendingImportPath);
      await appState.applyDbStatus(status);
      pendingImportPath = null;
      appState.addFlash('success', appState.tr('setupImportedSuccess'));
      if (status.needs_office_setup) {
        appState.navigate('/office/edit');
      } else {
        appState.navigate('/');
      }
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      importBusy = false;
    }
  }

  async function handleExportDb() {
    if (!appState.isInitialized) return;
    try {
      const dest = await pickSaveSqliteFile();
      if (!dest) return;
      await exportSqliteDb(dest);
      appState.addFlash('success', appState.tr('setupExportSuccess', { path: dest }));
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    }
  }

  $effect(() => {
    void syncNativeMenu(appState.locale, appState.isInitialized).catch(() => {});
  });

  onMount(() => {
    const onHashChange = () => {
      appState.hash = window.location.hash || '#/';
    };
    window.addEventListener('hashchange', onHashChange);

    let destroyed = false;
    let unlistenMenu: (() => void) | null = null;
    void onNativeMenuAction((action) => {
      if (action === 'check-updates') {
        void appState.checkUpdatesManually();
      } else if (action === 'import-db') {
        void handleStartImport();
      } else if (action === 'export-db') {
        void handleExportDb();
      }
    }).then((unlisten) => {
      if (destroyed) {
        unlisten();
      } else {
        unlistenMenu = unlisten;
      }
    });

    appState.init();
    void appState.checkUpdatesSilently();
    return () => {
      destroyed = true;
      window.removeEventListener('hashchange', onHashChange);
      unlistenMenu?.();
    };
  });
</script>

<div class="bg-base-200 flex min-h-screen flex-col">
  <Navbar />
  <Flash />
  <UpdateModal />
  <Modal
    open={pendingImportPath !== null}
    title={appState.tr('setupImportConfirmTitle')}
    confirmLabel={appState.tr('confirm')}
    loading={importBusy}
    onConfirm={confirmImport}
    onCancel={() => {
      if (!importBusy) pendingImportPath = null;
    }}
  >
    <p>{appState.tr('setupImportConfirmBody')}</p>
    {#if pendingImportPath}
      <p class="bg-base-200 mt-2 rounded p-2 font-mono text-xs break-all">{pendingImportPath}</p>
    {/if}
  </Modal>

  <main class="flex-1">
    {#if appState.initializing}
      <div class="flex items-center justify-center py-20">
        <span class="loading loading-spinner loading-lg text-primary"></span>
      </div>
    {:else if !appState.isInitialized || appState.route.view === 'setup'}
      <SetupDb />
    {:else if appState.route.view === 'home'}
      <Home />
    {:else if appState.route.view === 'office-edit'}
      <OfficeEdit />
    {:else if appState.route.view === 'patients'}
      {#if appState.route.mode === 'index'}
        <PatientsList />
      {:else if appState.route.mode === 'import'}
        <PatientImport />
      {:else if appState.route.mode === 'show' && appState.route.id}
        <PatientShow id={appState.route.id} />
      {:else if appState.route.mode === 'new' || appState.route.mode === 'edit'}
        <PatientForm mode={appState.route.mode} id={appState.route.id} />
      {/if}
    {:else if appState.route.view === 'practitioners'}
      <Practitioners mode={appState.route.mode} id={appState.route.id} />
    {:else if appState.route.view === 'medical-treatments'}
      {#if appState.route.mode === 'show' && appState.route.id}
        <TreatmentShow id={appState.route.id} />
      {:else if appState.route.mode !== 'show'}
        <Treatments
          mode={appState.route.mode}
          id={appState.route.id}
          query={appState.route.query}
        />
      {/if}
    {:else if appState.route.view === 'treatment-types'}
      <TreatmentTypes mode={appState.route.mode} id={appState.route.id} />
    {:else if appState.route.view === 'bank-accounts'}
      <BankAccounts mode={appState.route.mode} id={appState.route.id} />
    {:else if appState.route.view === 'payments'}
      {#if appState.route.mode === 'listing'}
        <PaymentListing />
      {:else}
        <Payments mode={appState.route.mode} id={appState.route.id} query={appState.route.query} />
      {/if}
    {:else if appState.route.view === 'bank-deposits'}
      <BankDeposits mode={appState.route.mode} id={appState.route.id} />
    {/if}
  </main>
</div>
