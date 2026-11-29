<script lang="ts">
  import {
    Stethoscope,
    Settings,
    Building2,
    Landmark,
    ClipboardList,
    Upload,
    Download,
    Users,
    Globe,
    RefreshCw,
  } from '@lucide/svelte';
  import {
    exportSqliteDb,
    importSqliteDb,
    parseApiError,
    pickSaveSqliteFile,
    pickSqliteFile,
    switchUser,
  } from '../api';
  import { appState } from '../state.svelte';
  import Modal from './Modal.svelte';

  let pendingImportPath = $state<string | null>(null);
  let busy = $state(false);
  let mobileMenuOpen = $state(false);
  let settingsMenuOpen = $state(false);
  let mobileDropdownEl = $state<HTMLDivElement | null>(null);
  let settingsDropdownEl = $state<HTMLDivElement | null>(null);

  function closeMenus() {
    mobileMenuOpen = false;
    settingsMenuOpen = false;
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
  }

  function handleWindowClick(e: MouseEvent) {
    const target = e.target;
    if (!(target instanceof Node)) return;
    if (mobileMenuOpen && mobileDropdownEl && !mobileDropdownEl.contains(target)) {
      mobileMenuOpen = false;
    }
    if (settingsMenuOpen && settingsDropdownEl && !settingsDropdownEl.contains(target)) {
      settingsMenuOpen = false;
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && (mobileMenuOpen || settingsMenuOpen)) {
      closeMenus();
    }
  }

  function navLinkClass(active: boolean): string {
    return active ? 'btn btn-sm btn-primary' : 'btn btn-sm btn-ghost';
  }

  async function handleStartImport() {
    closeMenus();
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
    busy = true;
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
      busy = false;
    }
  }

  async function handleExportDb() {
    closeMenus();
    try {
      const dest = await pickSaveSqliteFile();
      if (!dest) return;
      await exportSqliteDb(dest);
      appState.addFlash('success', appState.tr('setupExportSuccess', { path: dest }));
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    }
  }

  async function handleSwitchUser(userId: number) {
    closeMenus();
    try {
      const status = await switchUser(userId);
      await appState.applyDbStatus(status);
      if (status.active_user) {
        appState.addFlash(
          'info',
          appState.tr('setupUserSwitched', { email: status.active_user.email }),
        );
      }
      if (status.needs_office_setup) {
        appState.navigate('/office/edit');
      } else {
        appState.navigate('/');
      }
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    }
  }

  function handleCheckUpdates() {
    closeMenus();
    void appState.checkUpdatesManually();
  }
</script>

<svelte:window onclick={handleWindowClick} onkeydown={handleWindowKeydown} />

<header class="navbar bg-base-100 border-base-300 no-print border-b px-4 shadow-xs">
  <div class="navbar-start gap-2">
    <a
      href="#/"
      class="btn btn-ghost gap-2 text-base font-bold"
      onclick={(e) => {
        e.preventDefault();
        appState.navigate(appState.isInitialized ? '/' : '/setup');
      }}
    >
      <Stethoscope class="text-primary h-5 w-5" />
      <span>{appState.tr('appTitle')}</span>
    </a>

    {#if appState.isInitialized}
      <div
        bind:this={mobileDropdownEl}
        class={`dropdown lg:hidden ${mobileMenuOpen ? 'dropdown-open' : ''}`}
      >
        <button
          type="button"
          tabindex="0"
          class="btn btn-ghost btn-sm"
          aria-label="Menu"
          aria-expanded={mobileMenuOpen}
          onclick={() => {
            settingsMenuOpen = false;
            mobileMenuOpen = !mobileMenuOpen;
          }}
        >
          <svg
            xmlns="http://www.w3.org/2000/svg"
            class="h-5 w-5"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
          >
            <path
              stroke-linecap="round"
              stroke-linejoin="round"
              stroke-width="2"
              d="M4 6h16M4 12h16M4 18h16"
            />
          </svg>
        </button>
        <ul
          class="dropdown-content menu bg-base-100 rounded-box border-base-300 z-50 mt-2 w-56 border p-2 shadow-lg"
        >
          <li>
            <a
              href="#/"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/');
              }}
            >
              {appState.tr('navHome')}
            </a>
          </li>
          <li>
            <a
              href="#/patients"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/patients');
              }}
            >
              {appState.tr('navPatients')}
            </a>
          </li>
          <li>
            <a
              href="#/practitioners"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/practitioners');
              }}
            >
              {appState.tr('navPractitioners')}
            </a>
          </li>
          <li>
            <a
              href="#/medical-treatments"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/medical-treatments');
              }}
            >
              {appState.tr('navMedicalTreatments')}
            </a>
          </li>
          <li>
            <a
              href="#/payments"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/payments');
              }}
            >
              {appState.tr('navPayments')}
            </a>
          </li>
          <li>
            <a
              href="#/bank-deposits"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/bank-deposits');
              }}
            >
              {appState.tr('navBankDeposits')}
            </a>
          </li>
        </ul>
      </div>

      <nav class="ml-2 hidden items-center gap-1 lg:flex">
        <a
          href="#/"
          class={navLinkClass(appState.route.view === 'home')}
          onclick={(e) => {
            e.preventDefault();
            appState.navigate('/');
          }}
        >
          {appState.tr('navHome')}
        </a>
        <a
          href="#/patients"
          class={navLinkClass(appState.route.view === 'patients')}
          onclick={(e) => {
            e.preventDefault();
            appState.navigate('/patients');
          }}
        >
          {appState.tr('navPatients')}
        </a>
        <a
          href="#/practitioners"
          class={navLinkClass(appState.route.view === 'practitioners')}
          onclick={(e) => {
            e.preventDefault();
            appState.navigate('/practitioners');
          }}
        >
          {appState.tr('navPractitioners')}
        </a>
        <a
          href="#/medical-treatments"
          class={navLinkClass(appState.route.view === 'medical-treatments')}
          onclick={(e) => {
            e.preventDefault();
            appState.navigate('/medical-treatments');
          }}
        >
          {appState.tr('navMedicalTreatments')}
        </a>
        <a
          href="#/payments"
          class={navLinkClass(appState.route.view === 'payments')}
          onclick={(e) => {
            e.preventDefault();
            appState.navigate('/payments');
          }}
        >
          {appState.tr('navPayments')}
        </a>
        <a
          href="#/bank-deposits"
          class={navLinkClass(appState.route.view === 'bank-deposits')}
          onclick={(e) => {
            e.preventDefault();
            appState.navigate('/bank-deposits');
          }}
        >
          {appState.tr('navBankDeposits')}
        </a>
      </nav>
    {/if}
  </div>

  <div class="navbar-end gap-2">
    <div class="join" role="group" aria-label={appState.tr('navLanguage')}>
      <button
        type="button"
        class={`join-item btn btn-xs ${appState.locale === 'en' ? 'btn-primary' : 'btn-ghost'}`}
        onclick={() => appState.setLocale('en')}
      >
        EN
      </button>
      <button
        type="button"
        class={`join-item btn btn-xs ${appState.locale === 'fr' ? 'btn-primary' : 'btn-ghost'}`}
        onclick={() => appState.setLocale('fr')}
      >
        FR
      </button>
    </div>

    <div
      bind:this={settingsDropdownEl}
      class={`dropdown dropdown-end ${settingsMenuOpen ? 'dropdown-open' : ''}`}
    >
      <button
        type="button"
        tabindex="0"
        class="btn btn-ghost btn-sm relative gap-1"
        aria-label={appState.tr('navSettings')}
        aria-expanded={settingsMenuOpen}
        onclick={() => {
          mobileMenuOpen = false;
          settingsMenuOpen = !settingsMenuOpen;
        }}
      >
        <Settings class="h-4 w-4" />
        <span class="hidden sm:inline">{appState.tr('navSettings')}</span>
        {#if appState.pendingUpdate}
          <span
            class="badge badge-primary badge-xs absolute top-1 right-1 h-2 w-2 p-0"
            aria-label={appState.tr('updateAvailableBadge')}
          ></span>
        {/if}
      </button>
      <ul
        class="dropdown-content menu bg-base-100 rounded-box border-base-300 z-50 mt-2 w-64 border p-2 shadow-lg"
      >
        {#if appState.isInitialized}
          <li>
            <a
              href="#/office/edit"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/office/edit');
              }}
            >
              <Building2 class="h-4 w-4" />
              {appState.tr('navMyOffice')}
            </a>
          </li>
          <li>
            <a
              href="#/bank-accounts"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/bank-accounts');
              }}
            >
              <Landmark class="h-4 w-4" />
              {appState.tr('navBankAccounts')}
            </a>
          </li>
          <li>
            <a
              href="#/treatment-types"
              onclick={(e) => {
                e.preventDefault();
                closeMenus();
                appState.navigate('/treatment-types');
              }}
            >
              <ClipboardList class="h-4 w-4" />
              {appState.tr('navTreatmentTypes')}
            </a>
          </li>

          <li class="menu-title mt-1"><span>DB</span></li>
          <li>
            <button type="button" onclick={handleStartImport}>
              <Upload class="h-4 w-4" />
              {appState.tr('navImportDb')}
            </button>
          </li>
          <li>
            <button type="button" onclick={handleExportDb}>
              <Download class="h-4 w-4" />
              {appState.tr('navExportDb')}
            </button>
          </li>

          {#if appState.users.length > 1}
            <li class="menu-title mt-1">
              <span class="flex items-center gap-1">
                <Users class="h-3.5 w-3.5" />
                {appState.tr('navProfile')}
              </span>
            </li>
            {#each appState.users as user (user.id)}
              <li>
                <button
                  type="button"
                  class={user.id === appState.currentUser?.id ? 'active font-semibold' : ''}
                  onclick={() => handleSwitchUser(user.id)}
                >
                  <Globe class="h-3.5 w-3.5 opacity-60" />
                  <span class="truncate">{user.email}</span>
                </button>
              </li>
            {/each}
          {/if}
        {/if}

        <li class="menu-title mt-1"><span>{appState.tr('updateTitle')}</span></li>
        <li>
          <button type="button" class="justify-between" onclick={handleCheckUpdates}>
            <span class="flex items-center gap-2">
              <RefreshCw class="h-4 w-4" />
              {appState.tr('navCheckUpdates')}
            </span>
            {#if appState.pendingUpdate}
              <span class="badge badge-primary badge-xs">v{appState.pendingUpdate.version}</span>
            {/if}
          </button>
        </li>
      </ul>
    </div>
  </div>
</header>

<Modal
  open={pendingImportPath !== null}
  title={appState.tr('setupImportConfirmTitle')}
  confirmLabel={appState.tr('confirm')}
  loading={busy}
  onConfirm={confirmImport}
  onCancel={() => (pendingImportPath = null)}
>
  <p>{appState.tr('setupImportConfirmBody')}</p>
  {#if pendingImportPath}
    <p class="bg-base-200 mt-2 rounded p-2 font-mono text-xs break-all">{pendingImportPath}</p>
  {/if}
</Modal>
