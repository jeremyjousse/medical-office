<script lang="ts">
  import { ArrowLeft, ImageUp, Save, Trash2 } from '@lucide/svelte';
  import {
    getOffice,
    getOfficeSignature,
    listCountries,
    parseApiError,
    pickSignatureImageFile,
    removeOfficeSignature,
    scanAssetUrl,
    updateOffice,
    uploadOfficeSignature,
    type Country,
    type OfficeSignatureView,
  } from '../api';
  import SearchSelect from '../components/SearchSelect.svelte';
  import { appState } from '../state.svelte';

  let loading = $state(true);
  let saving = $state(false);
  let signatureBusy = $state(false);
  let signatureRevision = $state(0);
  let countries = $state<Country[]>([]);
  let fieldErrors = $state<Record<string, string>>({});

  let name = $state('');
  let address = $state('');
  let postalCode = $state('');
  let city = $state('');
  let countryId = $state<number | null>(null);
  let phone = $state('');
  let website = $state('');
  let email = $state('');
  let practitionerLastName = $state('');
  let practitionerFirstName = $state('');
  let practitionerTitle = $state('');
  let adeliNumber = $state('');
  let rppsNumber = $state('');
  let signature = $state<OfficeSignatureView | null>(null);

  let countryOptions = $derived(
    countries.map((c) => ({
      value: c.id,
      label: c.iso ? `${c.name ?? ''} (${c.iso})` : (c.name ?? String(c.id)),
    })),
  );

  $effect(() => {
    const activeUserId = appState.currentUser?.id;
    if (!appState.isInitialized || !activeUserId) return;

    let cancelled = false;
    loading = true;
    fieldErrors = {};

    Promise.all([getOffice(), listCountries(), getOfficeSignature()])
      .then(([office, allCountries, sig]) => {
        if (cancelled) return;
        countries = allCountries;
        name = office.name ?? '';
        address = office.address ?? '';
        postalCode = office.postal_code ?? '';
        city = office.city ?? '';
        countryId = office.country_id ?? null;
        phone = office.phone ?? '';
        website = office.website ?? '';
        email = office.email ?? '';
        practitionerLastName = office.practitioner_last_name ?? '';
        practitionerFirstName = office.practitioner_first_name ?? '';
        practitionerTitle = office.practitioner_title ?? '';
        adeliNumber = office.adeli_number ?? '';
        rppsNumber = office.rpps_number ?? '';
        signature = sig;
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

  async function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    fieldErrors = {};
    try {
      await updateOffice({
        name,
        address,
        postal_code: postalCode,
        city,
        country_id: countryId,
        phone,
        website: website.trim() ? website : null,
        email,
        practitioner_last_name: practitionerLastName.trim() ? practitionerLastName : null,
        practitioner_first_name: practitionerFirstName.trim() ? practitionerFirstName : null,
        practitioner_title: practitionerTitle.trim() ? practitionerTitle : null,
        adeli_number: adeliNumber.trim() ? adeliNumber : null,
        rpps_number: rppsNumber.trim() ? rppsNumber : null,
      });
      await appState.refreshDbStatus();
      appState.addFlash('success', appState.tr('officeUpdatedSuccess'));
      appState.navigate('/');
    } catch (err) {
      const parsed = parseApiError(err, appState.locale);
      fieldErrors = parsed.fieldErrors;
      if (Object.keys(parsed.fieldErrors).length === 0) {
        appState.addFlash('error', parsed.message);
      }
    } finally {
      saving = false;
    }
  }

  async function handleUploadSignature() {
    try {
      const selected = await pickSignatureImageFile();
      if (!selected) return;
      signatureBusy = true;
      signature = await uploadOfficeSignature(selected);
      signatureRevision += 1;
      await appState.refreshDbStatus();
      appState.addFlash('success', appState.tr('officeSignatureUploadedSuccess'));
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      signatureBusy = false;
    }
  }

  async function handleRemoveSignature() {
    signatureBusy = true;
    try {
      signature = await removeOfficeSignature();
      signatureRevision += 1;
      await appState.refreshDbStatus();
      appState.addFlash('success', appState.tr('officeSignatureRemovedSuccess'));
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      signatureBusy = false;
    }
  }
</script>

<div class="mx-auto max-w-3xl px-4 py-6">
  <div class="card bg-base-100 border-base-300 border shadow-xs">
    <div class="card-body">
      <div class="border-base-200 mb-4 flex items-center justify-between border-b pb-3">
        <h1 class="text-xl font-bold">{appState.tr('officeTitle')}</h1>
        {#if !appState.needsOfficeSetup}
          <button type="button" class="btn btn-ghost btn-sm" onclick={() => appState.navigate('/')}>
            <ArrowLeft class="h-4 w-4" />
            {appState.tr('back')}
          </button>
        {/if}
      </div>

      {#if loading}
        <div class="flex justify-center py-8">
          <span class="loading loading-spinner loading-md text-primary"></span>
        </div>
      {:else}
        <form onsubmit={handleSubmit} class="space-y-4">
          <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
            <div class="md:col-span-2">
              <label class="label" for="office-name">
                <span class="label-text font-medium">{appState.tr('officeName')} *</span>
              </label>
              <input
                id="office-name"
                type="text"
                class={`input input-bordered w-full ${fieldErrors.name ? 'input-error' : ''}`}
                bind:value={name}
              />
              {#if fieldErrors.name}
                <p class="text-error mt-1 text-xs">{fieldErrors.name}</p>
              {/if}
            </div>

            <div class="md:col-span-2">
              <label class="label" for="office-address">
                <span class="label-text font-medium">{appState.tr('officeAddress')} *</span>
              </label>
              <input
                id="office-address"
                type="text"
                class={`input input-bordered w-full ${fieldErrors.address ? 'input-error' : ''}`}
                bind:value={address}
              />
              {#if fieldErrors.address}
                <p class="text-error mt-1 text-xs">{fieldErrors.address}</p>
              {/if}
            </div>

            <div>
              <label class="label" for="office-postal">
                <span class="label-text font-medium">{appState.tr('officePostalCode')} *</span>
              </label>
              <input
                id="office-postal"
                type="text"
                class={`input input-bordered w-full ${fieldErrors.postal_code ? 'input-error' : ''}`}
                bind:value={postalCode}
              />
              {#if fieldErrors.postal_code}
                <p class="text-error mt-1 text-xs">{fieldErrors.postal_code}</p>
              {/if}
            </div>

            <div>
              <label class="label" for="office-city">
                <span class="label-text font-medium">{appState.tr('officeCity')} *</span>
              </label>
              <input
                id="office-city"
                type="text"
                class={`input input-bordered w-full ${fieldErrors.city ? 'input-error' : ''}`}
                bind:value={city}
              />
              {#if fieldErrors.city}
                <p class="text-error mt-1 text-xs">{fieldErrors.city}</p>
              {/if}
            </div>

            <div class="md:col-span-2">
              <label class="label" for="office-country">
                <span class="label-text font-medium">{appState.tr('officeCountry')} *</span>
              </label>
              <SearchSelect
                id="office-country"
                options={countryOptions}
                bind:value={countryId}
                error={fieldErrors.country_id}
              />
              {#if fieldErrors.country_id}
                <p class="text-error mt-1 text-xs">{fieldErrors.country_id}</p>
              {/if}
            </div>

            <div>
              <label class="label" for="office-phone">
                <span class="label-text font-medium">{appState.tr('officePhone')} *</span>
              </label>
              <input
                id="office-phone"
                type="text"
                class={`input input-bordered w-full ${fieldErrors.phone ? 'input-error' : ''}`}
                bind:value={phone}
              />
              {#if fieldErrors.phone}
                <p class="text-error mt-1 text-xs">{fieldErrors.phone}</p>
              {/if}
            </div>

            <div>
              <label class="label" for="office-email">
                <span class="label-text font-medium">{appState.tr('officeEmail')} *</span>
              </label>
              <input
                id="office-email"
                type="email"
                class={`input input-bordered w-full ${fieldErrors.email ? 'input-error' : ''}`}
                bind:value={email}
              />
              {#if fieldErrors.email}
                <p class="text-error mt-1 text-xs">{fieldErrors.email}</p>
              {/if}
            </div>

            <div class="md:col-span-2">
              <label class="label" for="office-website">
                <span class="label-text font-medium">{appState.tr('officeWebsite')}</span>
              </label>
              <input
                id="office-website"
                type="url"
                placeholder="https://..."
                class={`input input-bordered w-full ${fieldErrors.website ? 'input-error' : ''}`}
                bind:value={website}
              />
              {#if fieldErrors.website}
                <p class="text-error mt-1 text-xs">{fieldErrors.website}</p>
              {/if}
            </div>
          </div>

          <div class="border-base-200 space-y-4 border-t pt-4">
            <h2 class="text-base font-semibold">{appState.tr('officePractitionerSection')}</h2>
            <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
              <div>
                <label class="label" for="office-prac-last-name">
                  <span class="label-text font-medium">
                    {appState.tr('officePractitionerLastName')}
                  </span>
                </label>
                <input
                  id="office-prac-last-name"
                  type="text"
                  class={[
                    'input input-bordered w-full',
                    fieldErrors.practitioner_last_name && 'input-error',
                  ]}
                  bind:value={practitionerLastName}
                />
                {#if fieldErrors.practitioner_last_name}
                  <p class="text-error mt-1 text-xs">{fieldErrors.practitioner_last_name}</p>
                {/if}
              </div>

              <div>
                <label class="label" for="office-prac-first-name">
                  <span class="label-text font-medium">
                    {appState.tr('officePractitionerFirstName')}
                  </span>
                </label>
                <input
                  id="office-prac-first-name"
                  type="text"
                  class={[
                    'input input-bordered w-full',
                    fieldErrors.practitioner_first_name && 'input-error',
                  ]}
                  bind:value={practitionerFirstName}
                />
                {#if fieldErrors.practitioner_first_name}
                  <p class="text-error mt-1 text-xs">{fieldErrors.practitioner_first_name}</p>
                {/if}
              </div>

              <div class="md:col-span-2">
                <label class="label" for="office-prac-title">
                  <span class="label-text font-medium">
                    {appState.tr('officePractitionerTitle')}
                  </span>
                </label>
                <input
                  id="office-prac-title"
                  type="text"
                  placeholder="Pédicure-Podologue DE"
                  class={[
                    'input input-bordered w-full',
                    fieldErrors.practitioner_title && 'input-error',
                  ]}
                  bind:value={practitionerTitle}
                />
                {#if fieldErrors.practitioner_title}
                  <p class="text-error mt-1 text-xs">{fieldErrors.practitioner_title}</p>
                {/if}
              </div>

              <div>
                <label class="label" for="office-adeli">
                  <span class="label-text font-medium">{appState.tr('officeAdeliNumber')}</span>
                </label>
                <input
                  id="office-adeli"
                  type="text"
                  inputmode="numeric"
                  placeholder={appState.tr('officeElevenDigitsPlaceholder')}
                  class={['input input-bordered w-full', fieldErrors.adeli_number && 'input-error']}
                  bind:value={adeliNumber}
                />
                {#if fieldErrors.adeli_number}
                  <p class="text-error mt-1 text-xs">{fieldErrors.adeli_number}</p>
                {/if}
              </div>

              <div>
                <label class="label" for="office-rpps">
                  <span class="label-text font-medium">{appState.tr('officeRppsNumber')}</span>
                </label>
                <input
                  id="office-rpps"
                  type="text"
                  inputmode="numeric"
                  placeholder={appState.tr('officeElevenDigitsPlaceholder')}
                  class={['input input-bordered w-full', fieldErrors.rpps_number && 'input-error']}
                  bind:value={rppsNumber}
                />
                {#if fieldErrors.rpps_number}
                  <p class="text-error mt-1 text-xs">{fieldErrors.rpps_number}</p>
                {/if}
              </div>
            </div>
          </div>

          <div class="border-base-200 space-y-3 border-t pt-4">
            <div>
              <h2 class="text-base font-semibold">{appState.tr('officeSignatureSection')}</h2>
              <p class="text-base-content/70 text-xs">{appState.tr('officeSignatureHint')}</p>
            </div>

            <div class="flex flex-wrap items-center gap-4">
              {#if signature?.signature_exists && signature.signature_path}
                <div class="border-base-300 rounded-lg border bg-white p-2">
                  <img
                    src={`${scanAssetUrl(signature.signature_path)}?v=${signatureRevision}`}
                    alt={appState.tr('officeSignatureSection')}
                    class="max-h-20 max-w-52 object-contain"
                  />
                </div>
              {:else}
                <span class="text-base-content/60 text-sm">
                  {appState.tr('officeSignatureNone')}
                </span>
              {/if}

              <div class="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  class="btn btn-outline btn-sm"
                  disabled={signatureBusy}
                  onclick={handleUploadSignature}
                >
                  {#if signatureBusy}
                    <span class="loading loading-spinner loading-xs"></span>
                  {:else}
                    <ImageUp class="h-4 w-4" />
                  {/if}
                  {appState.tr('officeSignatureUpload')}
                </button>
                {#if signature?.signature_exists}
                  <button
                    type="button"
                    class="btn btn-ghost btn-sm text-error"
                    disabled={signatureBusy}
                    onclick={handleRemoveSignature}
                  >
                    <Trash2 class="h-4 w-4" />
                    {appState.tr('officeSignatureRemove')}
                  </button>
                {/if}
              </div>
            </div>
          </div>

          <div class="flex justify-end pt-2">
            <button type="submit" class="btn btn-primary" disabled={saving}>
              {#if saving}
                <span class="loading loading-spinner loading-xs"></span>
                {appState.tr('saving')}
              {:else}
                <Save class="h-4 w-4" />
                {appState.tr('save')}
              {/if}
            </button>
          </div>
        </form>
      {/if}
    </div>
  </div>
</div>
