<script lang="ts">
  import { Building2, AlertCircle, CheckCircle2 } from '@lucide/svelte';
  import { getHomeSummary, parseApiError, type HomeSummary } from '../api';
  import { appState } from '../state.svelte';

  let summary = $state<HomeSummary | null>(null);
  let loading = $state(true);

  $effect(() => {
    const activeUserId = appState.currentUser?.id;
    if (!appState.isInitialized || !activeUserId) return;

    let cancelled = false;
    loading = true;

    getHomeSummary()
      .then((res) => {
        if (cancelled) return;
        summary = res;
        if (res.needs_office_setup) {
          appState.addFlash('info', appState.tr('homeOfficeRequiredNotice'));
          appState.navigate('/office/edit');
        }
      })
      .catch((err) => {
        if (!cancelled) {
          appState.addFlash('error', parseApiError(err, appState.locale).message);
        }
      })
      .finally(() => {
        if (!cancelled) loading = false;
      });

    return () => {
      cancelled = true;
    };
  });
</script>

<div class="mx-auto max-w-5xl px-4 py-6">
  {#if loading}
    <div class="flex justify-center py-12">
      <span class="loading loading-spinner loading-md text-primary"></span>
    </div>
  {:else if summary}
    <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
      <div class="card bg-base-100 border-base-300 border shadow-xs">
        <div class="card-body">
          <div class="flex items-center gap-3">
            <div class="bg-primary/10 text-primary rounded-lg p-2.5">
              <Building2 class="h-5 w-5" />
            </div>
            <div>
              <h1 class="text-lg font-semibold">
                {summary.office.name
                  ? appState.tr('homeWelcomeOffice', {
                      email: appState.currentUser?.email ?? '',
                      office: summary.office.name,
                    })
                  : appState.tr('homeWelcome', {
                      email: appState.currentUser?.email ?? '',
                    })}
              </h1>
              {#if summary.office.city}
                <p class="text-base-content/70 text-sm">{summary.office.city}</p>
              {/if}
            </div>
          </div>
        </div>
      </div>

      <div class="card bg-base-100 border-base-300 border shadow-xs">
        <div class="card-body flex-row items-center gap-3">
          {#if summary.unpaid_medical_treatments_count > 0}
            <div class="bg-warning/15 text-warning rounded-lg p-2.5">
              <AlertCircle class="h-5 w-5" />
            </div>
            <a
              href="#/medical-treatments?status=0"
              class="link link-primary text-base font-medium"
              onclick={(e) => {
                e.preventDefault();
                appState.navigate('/medical-treatments?status=0');
              }}
            >
              {summary.unpaid_medical_treatments_count === 1
                ? appState.tr('homeUnpaidSingular')
                : appState.tr('homeUnpaidPlural', {
                    count: summary.unpaid_medical_treatments_count,
                  })}
            </a>
          {:else}
            <div class="bg-success/15 text-success rounded-lg p-2.5">
              <CheckCircle2 class="h-5 w-5" />
            </div>
            <span class="text-base-content/80 text-sm font-medium">
              {appState.tr('homeAllPaid')}
            </span>
          {/if}
        </div>
      </div>
    </div>
  {/if}
</div>
