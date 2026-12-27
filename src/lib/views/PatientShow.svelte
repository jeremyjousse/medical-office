<script lang="ts">
  import { untrack } from 'svelte';
  import {
    ArrowLeft,
    Pencil,
    Plus,
    FileUp,
    Eye,
    Search,
    RotateCcw,
    ExternalLink,
    FileText,
    AlertTriangle,
    Mail,
    MessageSquare,
  } from '@lucide/svelte';
  import {
    canAddTreatmentPayment,
    createDocumentScan,
    formatTreatmentSummary,
    getDocumentScan,
    getPatient,
    getTreatment,
    listDocumentScans,
    listPrescriptions,
    listTreatmentTypeOptions,
    listTreatments,
    openDocumentScanInViewer,
    parseApiError,
    pickDocumentScanFile,
    prepareTreatmentInvoiceMessage,
    scanAssetUrl,
    sendTreatmentInvoiceMail,
    sendTreatmentInvoiceMessage,
    treatmentRemainingAmount,
    type DocumentScanView,
    type MedicalTreatmentDetail,
    type MedicalTreatmentType,
    type MedicalTreatmentView,
    type PaginatedResult,
    type PatientView,
    type PreparedMessagePreview,
    type Prescription,
  } from '../api';
  import MessageConfirmModal from '../components/MessageConfirmModal.svelte';
  import Modal from '../components/Modal.svelte';
  import Pagination from '../components/Pagination.svelte';
  import PatientPrescriptions from '../components/PatientPrescriptions.svelte';
  import PaymentForm from '../components/PaymentForm.svelte';
  import TreatmentForm from '../components/TreatmentForm.svelte';
  import {
    locationLabel,
    locationOptions,
    treatmentStatusLabel,
    treatmentStatusOptions,
  } from '../i18n';
  import { appState } from '../state.svelte';

  interface Props {
    id: number;
  }

  let { id }: Props = $props();

  let patient = $state<PatientView | null>(null);
  let treatmentTypes = $state<MedicalTreatmentType[]>([]);
  let loading = $state(false);

  // Patient-scoped treatments listing (8/page)
  let tPage = $state(1);
  let filterTypeId = $state<number | null>(null);
  let filterDateGteq = $state('');
  let filterDateLteq = $state('');
  let filterLocationId = $state<number | null>(null);
  let filterStatus = $state<number | null>(null);
  let treatmentsListing = $state<PaginatedResult<MedicalTreatmentView> | null>(null);
  let treatmentsLoading = $state(false);

  // Document scans
  let documentScans = $state<DocumentScanView[]>([]);
  // Prescriptions
  let prescriptions = $state<Prescription[]>([]);
  let prescriptionsSection = $state<PatientPrescriptions | null>(null);
  let scanAddModalOpen = $state(false);
  let scanTitle = $state('');
  let scanSourcePath = $state<string | null>(null);
  let scanSaving = $state(false);
  let scanFieldError = $state<string | null>(null);

  let scanDetailModalOpen = $state(false);
  let scanDetailLoading = $state(false);
  let scanDetail = $state<DocumentScanView | null>(null);
  let scanPdfBlobUrl = $state<string | null>(null);
  let scanOpeningViewer = $state(false);
  let scanDetailRequestToken = 0;

  // Modals
  let addModalOpen = $state(false);
  let detailModalOpen = $state(false);
  let detailLoading = $state(false);
  let detailData = $state<MedicalTreatmentDetail | null>(null);
  let paymentModalOpen = $state(false);
  let sendingInvoice = $state(false);
  let preparingMessage = $state(false);
  let sendingMessage = $state(false);
  let messagePreview = $state<PreparedMessagePreview | null>(null);
  let messageBody = $state('');
  let messageError = $state<string | null>(null);
  let detailMailFeedback = $state<{ type: 'success' | 'error'; message: string } | null>(null);
  let detailRequestToken = 0;

  let locOptions = $derived(locationOptions(appState.locale));
  let statusOptions = $derived(treatmentStatusOptions(appState.locale));
  let patientDisplayName = $derived(
    patient
      ? [patient.first_name, patient.last_name].filter(Boolean).join(' ').trim() || `#${patient.id}`
      : '',
  );

  async function loadPatientTreatments(patientId: number, targetPage = tPage) {
    treatmentsLoading = true;
    try {
      treatmentsListing = await listTreatments({
        page: targetPage,
        per_page: 8,
        patient_id: patientId,
        medical_treatment_type_id: filterTypeId,
        date_gteq: filterDateGteq || undefined,
        date_lteq: filterDateLteq || undefined,
        location_id: filterLocationId,
        status: filterStatus,
      });
      tPage = treatmentsListing.page;
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      treatmentsLoading = false;
    }
  }

  $effect(() => {
    const activeUserId = appState.currentUser?.id;
    const currentId = id;
    if (!appState.isInitialized || !activeUserId || !currentId) return;

    let cancelled = false;
    loading = true;
    untrack(() => {
      tPage = 1;
      filterTypeId = null;
      filterDateGteq = '';
      filterDateLteq = '';
      filterLocationId = null;
      filterStatus = null;
      addModalOpen = false;
      detailModalOpen = false;
      paymentModalOpen = false;
      detailRequestToken += 1;
      sendingInvoice = false;
      preparingMessage = false;
      sendingMessage = false;
      messagePreview = null;
      messageBody = '';
      messageError = null;
      detailMailFeedback = null;
      scanAddModalOpen = false;
      scanDetailModalOpen = false;
      scanDetailRequestToken += 1;
      scanTitle = '';
      scanSourcePath = null;
      scanFieldError = null;
      revokePdfBlobUrl();
    });

    Promise.all([
      getPatient(currentId),
      listTreatmentTypeOptions(),
      listTreatments({ page: 1, per_page: 8, patient_id: currentId }),
      listDocumentScans(currentId),
      listPrescriptions(currentId),
    ])
      .then(([p, types, list, scans, rxs]) => {
        if (cancelled) return;
        patient = p;
        treatmentTypes = types;
        treatmentsListing = list;
        documentScans = scans;
        prescriptions = rxs;
      })
      .catch((err) => {
        if (cancelled) return;
        appState.addFlash('error', parseApiError(err, appState.locale).message);
        appState.navigate('/patients');
      })
      .finally(() => {
        if (!cancelled) loading = false;
      });

    return () => {
      cancelled = true;
    };
  });

  function handleTreatmentFilterSubmit(e: SubmitEvent) {
    e.preventDefault();
    if (!patient) return;
    tPage = 1;
    loadPatientTreatments(patient.id, 1);
  }

  function handleTreatmentFilterReset() {
    if (!patient) return;
    filterTypeId = null;
    filterDateGteq = '';
    filterDateLteq = '';
    filterLocationId = null;
    filterStatus = null;
    tPage = 1;
    loadPatientTreatments(patient.id, 1);
  }

  async function openTreatmentDetail(treatmentId: number) {
    const token = ++detailRequestToken;
    paymentModalOpen = false;
    detailModalOpen = true;
    detailLoading = true;
    detailData = null;
    sendingInvoice = false;
    preparingMessage = false;
    sendingMessage = false;
    messagePreview = null;
    messageBody = '';
    messageError = null;
    detailMailFeedback = null;
    try {
      const detail = await getTreatment(treatmentId);
      if (token !== detailRequestToken) return;
      detailData = detail;
    } catch (err) {
      if (token !== detailRequestToken) return;
      detailModalOpen = false;
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      if (token === detailRequestToken) {
        detailLoading = false;
      }
    }
  }

  function closeTreatmentDetailModal() {
    detailRequestToken += 1;
    detailModalOpen = false;
    paymentModalOpen = false;
    messagePreview = null;
    messageBody = '';
    messageError = null;
  }

  function openAddPaymentModal() {
    if (!detailData || !canAddTreatmentPayment(detailData.treatment)) return;
    paymentModalOpen = true;
  }

  async function handlePaymentSaved() {
    const treatmentId = detailData?.treatment.id;
    const token = detailRequestToken;
    paymentModalOpen = false;
    appState.addFlash('success', appState.tr('paymentCreatedSuccess'));
    if (!treatmentId) return;

    try {
      const [refreshedDetail] = await Promise.all([
        getTreatment(treatmentId),
        patient ? loadPatientTreatments(patient.id, tPage) : Promise.resolve(),
      ]);
      if (token === detailRequestToken) {
        detailData = refreshedDetail;
      }
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    }
  }

  async function handleSendInvoiceMail() {
    if (!detailData) return;
    sendingInvoice = true;
    detailMailFeedback = null;
    try {
      await sendTreatmentInvoiceMail(detailData.treatment.id, appState.locale);
      detailMailFeedback = {
        type: 'success',
        message: appState.tr('treatmentInvoiceMailPrepared'),
      };
    } catch (err) {
      detailMailFeedback = {
        type: 'error',
        message: parseApiError(err, appState.locale).message,
      };
    } finally {
      sendingInvoice = false;
    }
  }

  async function handlePrepareInvoiceMessage() {
    if (!detailData) return;
    const token = detailRequestToken;
    preparingMessage = true;
    messageError = null;
    detailMailFeedback = null;
    try {
      const preview = await prepareTreatmentInvoiceMessage(
        detailData.treatment.id,
        appState.locale,
      );
      if (token === detailRequestToken) {
        messagePreview = preview;
        messageBody = preview.message_body;
      }
    } catch (err) {
      if (token === detailRequestToken) {
        detailMailFeedback = {
          type: 'error',
          message: parseApiError(err, appState.locale).message,
        };
      }
    } finally {
      if (token === detailRequestToken) {
        preparingMessage = false;
      }
    }
  }

  async function handleConfirmInvoiceMessage() {
    if (!detailData || !messagePreview) return;
    const token = detailRequestToken;
    sendingMessage = true;
    messageError = null;
    try {
      await sendTreatmentInvoiceMessage(detailData.treatment.id, appState.locale, messageBody);
      if (token === detailRequestToken) {
        messagePreview = null;
        messageBody = '';
        detailMailFeedback = {
          type: 'success',
          message: appState.tr('treatmentInvoiceMessageSent'),
        };
      }
    } catch (err) {
      if (token === detailRequestToken) {
        messageError = parseApiError(err, appState.locale).message;
      }
    } finally {
      sendingMessage = false;
    }
  }

  async function handleTreatmentSaved(saved: MedicalTreatmentView) {
    addModalOpen = false;
    appState.addFlash('success', appState.tr('treatmentCreatedSuccess'));
    const refreshPatientPromise = patient
      ? (() => {
          tPage = 1;
          return Promise.all([
            loadPatientTreatments(patient.id, 1),
            getPatient(patient.id).then((p) => (patient = p)),
          ]);
        })()
      : Promise.resolve();
    await Promise.all([refreshPatientPromise, openTreatmentDetail(saved.id)]);
  }

  function revokePdfBlobUrl() {
    if (scanPdfBlobUrl) {
      URL.revokeObjectURL(scanPdfBlobUrl);
      scanPdfBlobUrl = null;
    }
  }

  function openScanAddModal() {
    scanTitle = '';
    scanSourcePath = null;
    scanFieldError = null;
    scanAddModalOpen = true;
  }

  async function handlePickScanFile() {
    try {
      const selected = await pickDocumentScanFile();
      if (selected) {
        scanSourcePath = selected;
        scanFieldError = null;
      }
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    }
  }

  async function handleCreateScan(e: SubmitEvent) {
    e.preventDefault();
    if (!patient) return;
    if (!scanSourcePath) {
      scanFieldError = appState.tr('documentScanFileRequired');
      return;
    }

    scanSaving = true;
    scanFieldError = null;
    try {
      await createDocumentScan({
        patient_id: patient.id,
        title: scanTitle.trim() ? scanTitle.trim() : null,
        source_path: scanSourcePath,
      });
      scanAddModalOpen = false;
      appState.addFlash('success', appState.tr('documentScanCreatedSuccess'));
      documentScans = await listDocumentScans(patient.id);
    } catch (err) {
      const parsed = parseApiError(err, appState.locale);
      scanFieldError = parsed.message;
    } finally {
      scanSaving = false;
    }
  }

  async function openScanDetail(scanId: number) {
    const token = ++scanDetailRequestToken;
    revokePdfBlobUrl();
    scanDetailModalOpen = true;
    scanDetailLoading = true;
    scanDetail = null;
    try {
      const detail = await getDocumentScan(scanId);
      if (token !== scanDetailRequestToken) return;
      scanDetail = detail;
      if (detail.is_pdf && detail.file_exists && detail.file_path) {
        try {
          const resp = await fetch(scanAssetUrl(detail.file_path));
          if (token !== scanDetailRequestToken) return;
          if (resp.ok) {
            const buf = await resp.arrayBuffer();
            if (token !== scanDetailRequestToken) return;
            const blob = new Blob([buf], { type: 'application/pdf' });
            scanPdfBlobUrl = URL.createObjectURL(blob);
          }
        } catch {
          // Fall back to direct asset URL in iframe if fetch fails
        }
      }
    } catch (err) {
      if (token !== scanDetailRequestToken) return;
      scanDetailModalOpen = false;
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      if (token === scanDetailRequestToken) {
        scanDetailLoading = false;
      }
    }
  }

  function closeScanDetailModal() {
    scanDetailRequestToken += 1;
    scanDetailModalOpen = false;
    revokePdfBlobUrl();
  }

  async function handleOpenInViewer() {
    if (!scanDetail) return;
    scanOpeningViewer = true;
    try {
      await openDocumentScanInViewer(scanDetail.id);
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      scanOpeningViewer = false;
    }
  }
  async function refreshPrescriptions() {
    if (!patient) return;
    prescriptions = await listPrescriptions(patient.id);
  }
</script>

<div class="mx-auto max-w-7xl space-y-6 px-4 py-6">
  <div class="card bg-base-100 border-base-300 border shadow-xs">
    <div class="card-body">
      <div
        class="border-base-200 mb-4 flex flex-wrap items-center justify-between gap-3 border-b pb-3"
      >
        <h1 class="text-xl font-bold">{appState.tr('patientDetailTitle')}</h1>
        <div class="flex flex-wrap items-center gap-2">
          <button
            type="button"
            class="btn btn-sm btn-ghost"
            onclick={() => appState.navigate('/patients')}
          >
            <ArrowLeft class="h-4 w-4" />
            {appState.tr('back')}
          </button>
          {#if patient}
            <button
              type="button"
              class="btn btn-sm btn-outline"
              onclick={() => appState.navigate(`/patients/${patient!.id}/edit`)}
            >
              <Pencil class="h-4 w-4" />
              {appState.tr('edit')}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-primary"
              onclick={() => (addModalOpen = true)}
            >
              <Plus class="h-4 w-4" />
              {appState.tr('patientAddTreatment')}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-outline"
              onclick={() => prescriptionsSection?.openCreateModal()}
            >
              <Plus class="h-4 w-4" />
              {appState.tr('patientAddPrescription')}
            </button>
            <button
              type="button"
              class="btn btn-sm btn-outline"
              data-hook="add-document-scan"
              onclick={openScanAddModal}
            >
              <FileUp class="h-4 w-4" />
              {appState.tr('patientAddDocumentScan')}
            </button>
          {/if}
        </div>
      </div>

      {#if loading}
        <div class="flex justify-center py-8">
          <span class="loading loading-spinner loading-md text-primary"></span>
        </div>
      {:else if patient}
        <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <div class="overflow-x-auto">
            <table class="table-bordered table-sm table">
              <tbody>
                <tr>
                  <th class="bg-base-200/50 w-48">{appState.tr('patientFirstName')}</th>
                  <td>{patient.first_name ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientLastName')}</th>
                  <td>{patient.last_name ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientBirthdate')}</th>
                  <td>{patient.birthdate ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientProfession')}</th>
                  <td>{patient.profession ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientPhone')}</th>
                  <td>{patient.phone ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientMobilePhone')}</th>
                  <td>{patient.mobile_phone ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientEmail')}</th>
                  <td>{patient.email ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientAddress')}</th>
                  <td>{patient.address ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientPostalCode')}</th>
                  <td>{patient.postal_code ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientCity')}</th>
                  <td>{patient.city ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientCountry')}</th>
                  <td>{patient.country_name ?? ''}</td>
                </tr>
              </tbody>
            </table>
          </div>

          <div class="overflow-x-auto">
            <table class="table-bordered table-sm table">
              <tbody>
                <tr>
                  <th class="bg-base-200/50 w-56">
                    {appState.tr('patientNationalInsuranceNumber')}
                  </th>
                  <td>{patient.national_insurance_number ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientFamilyDoctor')}</th>
                  <td>{patient.family_doctor_label ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientPhysicalTherapist')}</th>
                  <td>{patient.physical_therapists_label ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientOsteopath')}</th>
                  <td>{patient.osteopath_label ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientLegalGuardian')}</th>
                  <td>{patient.legal_guardian_id ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientNote')}</th>
                  <td class="whitespace-pre-wrap">{patient.note ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientDiabetic')}</th>
                  <td>{patient.diabetic ? appState.tr('yes') : appState.tr('no')}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientUniversalHealthcare')}</th>
                  <td>
                    {patient.universal_healthcare_coverage ? appState.tr('yes') : appState.tr('no')}
                  </td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientLongDurationDisease')}</th>
                  <td>
                    {patient.long_duration_disease ? appState.tr('yes') : appState.tr('no')}
                  </td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientDiabeteNetwork')}</th>
                  <td>{patient.diabete_network_id ?? ''}</td>
                </tr>
                <tr>
                  <th class="bg-base-200/50">{appState.tr('patientPodGrade')}</th>
                  <td>
                    {patient.pod_grade
                      ? appState.tr('patientPodGradeOption', { grade: patient.pod_grade })
                      : '—'}
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>

        <div class="border-base-200 space-y-3 border-t pt-4">
          <h2 class="text-lg font-semibold">{appState.tr('treatmentsTitle')}</h2>

          {#if treatmentsListing}
            <Pagination
              page={treatmentsListing.page}
              perPage={treatmentsListing.per_page}
              filteredTotal={treatmentsListing.filtered_total}
              total={treatmentsListing.total}
              label={appState.tr('treatmentPlural')}
              onPageChange={(nextPage) => {
                tPage = nextPage;
                loadPatientTreatments(patient!.id, nextPage);
              }}
            />
          {/if}

          <form onsubmit={handleTreatmentFilterSubmit} class="overflow-x-auto">
            <table class="table-zebra table-sm border-base-200 table border">
              <thead>
                <tr>
                  <th></th>
                  <th>{appState.tr('treatmentType')}</th>
                  <th>{appState.tr('treatmentDate')}</th>
                  <th>{appState.tr('treatmentLocation')}</th>
                  <th>{appState.tr('treatmentStatus')}</th>
                  <th>{appState.tr('actions')}</th>
                </tr>
                <tr class="bg-base-200/60">
                  <td></td>
                  <td>
                    <select
                      class="select select-bordered select-xs w-full min-w-36"
                      aria-label={appState.tr('treatmentType')}
                      bind:value={filterTypeId}
                    >
                      <option value={null}>{appState.tr('treatmentAllTypes')}</option>
                      {#each treatmentTypes as tt (tt.id)}
                        <option value={tt.id}>{tt.name ?? `#${tt.id}`}</option>
                      {/each}
                    </select>
                  </td>
                  <td>
                    <div class="flex min-w-64 items-center gap-1">
                      <input
                        type="date"
                        class="input input-bordered input-xs w-full"
                        aria-label="Date from"
                        bind:value={filterDateGteq}
                      />
                      <span class="text-base-content/60 text-xs">{appState.tr('toRange')}</span>
                      <input
                        type="date"
                        class="input input-bordered input-xs w-full"
                        aria-label="Date to"
                        bind:value={filterDateLteq}
                      />
                    </div>
                  </td>
                  <td>
                    <select
                      class="select select-bordered select-xs w-full min-w-28"
                      aria-label={appState.tr('treatmentLocation')}
                      bind:value={filterLocationId}
                    >
                      <option value={null}>{appState.tr('treatmentAllLocations')}</option>
                      {#each locOptions as opt (opt.value)}
                        <option value={opt.value}>{opt.label}</option>
                      {/each}
                    </select>
                  </td>
                  <td>
                    <select
                      class="select select-bordered select-xs w-full min-w-28"
                      aria-label={appState.tr('treatmentStatus')}
                      bind:value={filterStatus}
                    >
                      <option value={null}>{appState.tr('treatmentAllStatuses')}</option>
                      {#each statusOptions as opt (opt.value)}
                        <option value={opt.value}>{opt.label}</option>
                      {/each}
                    </select>
                  </td>
                  <td class="whitespace-nowrap">
                    <div class="flex items-center gap-1">
                      <button type="submit" class="btn btn-xs btn-neutral">
                        <Search class="h-3.5 w-3.5" />
                        {appState.tr('filter')}
                      </button>
                      <button
                        type="button"
                        class="btn btn-xs btn-ghost"
                        onclick={handleTreatmentFilterReset}
                      >
                        <RotateCcw class="h-3.5 w-3.5" />
                        {appState.tr('reset')}
                      </button>
                    </div>
                  </td>
                </tr>
              </thead>
              <tbody>
                {#if treatmentsLoading && !treatmentsListing}
                  <tr>
                    <td colspan="6" class="py-6 text-center">
                      <span class="loading loading-spinner loading-md text-primary"></span>
                    </td>
                  </tr>
                {:else if treatmentsListing && treatmentsListing.items.length === 0}
                  <tr>
                    <td colspan="6" class="text-base-content/60 py-6 text-center">
                      {appState.tr('noRecords')}
                    </td>
                  </tr>
                {:else if treatmentsListing}
                  {#each treatmentsListing.items as tr (tr.id)}
                    <tr>
                      <td>
                        <button
                          type="button"
                          class="btn btn-xs btn-outline"
                          onclick={() => openTreatmentDetail(tr.id)}
                        >
                          <Eye class="h-3.5 w-3.5" />
                          {appState.tr('detail')}
                        </button>
                      </td>
                      <td>{tr.treatment_type_name ?? '—'}</td>
                      <td>{tr.date ?? ''}</td>
                      <td>{locationLabel(appState.locale, tr.location_id)}</td>
                      <td>
                        <span
                          class={`badge badge-xs ${
                            tr.status === 1 ? 'badge-success' : 'badge-warning'
                          }`}
                        >
                          {treatmentStatusLabel(appState.locale, tr.status)}
                        </span>
                      </td>
                      <td></td>
                    </tr>
                  {/each}
                {/if}
              </tbody>
            </table>
          </form>
        </div>

        <PatientPrescriptions
          bind:this={prescriptionsSection}
          {patient}
          {prescriptions}
          onChanged={refreshPrescriptions}
        />

        <div class="border-base-200 space-y-3 border-t pt-4">
          <h2 class="text-lg font-semibold">{appState.tr('documentScansTitle')}</h2>

          {#if documentScans.length === 0}
            <p class="text-base-content/60 py-2 text-sm">{appState.tr('documentScanNoRecords')}</p>
          {:else}
            <div class="overflow-x-auto">
              <table class="table-zebra table-sm border-base-200 table border">
                <thead>
                  <tr>
                    <th class="w-28"></th>
                    <th>{appState.tr('documentScanColumn')}</th>
                    <th class="w-52">{appState.tr('documentScanDate')}</th>
                  </tr>
                </thead>
                <tbody>
                  {#each documentScans as scan (scan.id)}
                    <tr>
                      <td>
                        <button
                          type="button"
                          class="btn btn-xs btn-outline"
                          onclick={() => openScanDetail(scan.id)}
                        >
                          <Eye class="h-3.5 w-3.5" />
                          {appState.tr('detail')}
                        </button>
                      </td>
                      <td>
                        <div class="flex items-center gap-3">
                          {#if scan.thumb_exists && scan.thumb_path}
                            <img
                              src={scanAssetUrl(scan.thumb_path)}
                              alt={scan.title ?? scan.file ?? 'Document scan thumbnail'}
                              class="border-base-300 bg-base-100 h-12 w-12 shrink-0 rounded border object-contain"
                            />
                          {:else if scan.is_pdf && scan.file_exists}
                            <div
                              class="border-base-300 bg-base-200/70 flex h-12 w-12 shrink-0 items-center justify-center rounded border"
                            >
                              <FileText class="text-base-content/70 h-5 w-5" />
                            </div>
                          {/if}
                          <div class="min-w-0">
                            <div class="truncate font-medium">
                              {scan.title?.trim() ? scan.title : (scan.file ?? `#${scan.id}`)}
                            </div>
                            {#if scan.file}
                              <div class="text-base-content/60 truncate font-mono text-xs">
                                {scan.file}
                              </div>
                            {/if}
                          </div>
                        </div>
                      </td>
                      <td class="whitespace-nowrap">{scan.created_at ?? ''}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>

<!-- Add Medical Treatment Modal -->
<Modal
  open={addModalOpen}
  title={appState.tr('treatmentNewTitle')}
  boxClass="max-w-2xl"
  hideActions
  onCancel={() => (addModalOpen = false)}
>
  {#if addModalOpen && patient}
    <TreatmentForm
      fixedPatientId={patient.id}
      fixedPatientLabel={patientDisplayName}
      onSaved={handleTreatmentSaved}
      onCancel={() => (addModalOpen = false)}
    />
  {/if}
</Modal>

<!-- Treatment Detail Modal -->
<Modal
  open={detailModalOpen && !paymentModalOpen && messagePreview === null}
  title={appState.tr('treatmentDetailTitle')}
  boxClass="max-w-3xl"
  hideActions={!detailData}
  onCancel={closeTreatmentDetailModal}
>
  {#if detailLoading}
    <div class="flex justify-center py-8">
      <span class="loading loading-spinner loading-md text-primary"></span>
    </div>
  {:else if detailData}
    {@const tr = detailData.treatment}
    <ul class="divide-base-200 border-base-200 divide-y rounded-lg border text-sm">
      <li class="flex justify-between gap-2 px-3 py-2">
        <span class="text-base-content/70 font-medium">{appState.tr('treatmentPatient')}</span>
        <span>
          {[tr.patient_first_name, tr.patient_last_name].filter(Boolean).join(' ')}
        </span>
      </li>
      <li class="flex justify-between gap-2 px-3 py-2">
        <span class="text-base-content/70 font-medium">{appState.tr('treatmentType')}</span>
        <span>
          {tr.treatment_type_name ?? '—'}
          {#if tr.treatment_type_price !== null && tr.treatment_type_price !== undefined}
            ({tr.treatment_type_price.toFixed(2)})
          {/if}
        </span>
      </li>
      <li class="flex justify-between gap-2 px-3 py-2">
        <span class="text-base-content/70 font-medium">{appState.tr('treatmentDate')}</span>
        <span>{tr.date ?? ''}</span>
      </li>
      <li class="flex justify-between gap-2 px-3 py-2">
        <span class="text-base-content/70 font-medium">{appState.tr('treatmentLocation')}</span>
        <span>{locationLabel(appState.locale, tr.location_id)}</span>
      </li>
      <li class="flex justify-between gap-2 px-3 py-2">
        <span class="text-base-content/70 font-medium">{appState.tr('treatmentPrice')}</span>
        <span>{tr.price !== null && tr.price !== undefined ? tr.price.toFixed(2) : '—'}</span>
      </li>
      <li class="flex justify-between gap-2 px-3 py-2">
        <span class="text-base-content/70 font-medium">{appState.tr('treatmentStatus')}</span>
        <span class={`badge badge-xs ${tr.status === 1 ? 'badge-success' : 'badge-warning'}`}>
          {treatmentStatusLabel(appState.locale, tr.status)}
        </span>
      </li>
      <li class="px-3 py-2">
        <div class="text-base-content/70 mb-1 font-medium">{appState.tr('treatmentNote')}</div>
        <div class="whitespace-pre-wrap">{tr.note ?? ''}</div>
      </li>
    </ul>

    {#if detailMailFeedback}
      <div
        class={`alert mt-3 text-sm ${
          detailMailFeedback.type === 'success' ? 'alert-success' : 'alert-error'
        }`}
        role="status"
      >
        <span>{detailMailFeedback.message}</span>
      </div>
    {/if}

    {#if detailData.payments.length > 0}
      <div class="mt-4">
        <h4 class="mb-2 text-sm font-semibold">{appState.tr('treatmentPaymentsHeading')}</h4>
        <table class="table-xs table-bordered table">
          <thead>
            <tr>
              <th>{appState.tr('treatmentPaymentPaidAt')}</th>
              <th>{appState.tr('treatmentPaymentAmount')}</th>
            </tr>
          </thead>
          <tbody>
            {#each detailData.payments as pay (pay.id)}
              <tr>
                <td>{pay.paid_at ?? ''}</td>
                <td
                  >{pay.amount !== null && pay.amount !== undefined
                    ? pay.amount.toFixed(2)
                    : '—'}</td
                >
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  {/if}

  {#snippet footer()}
    {#if detailData}
      {@const tr = detailData.treatment}
      {#if canAddTreatmentPayment(tr)}
        <button type="button" class="btn btn-primary btn-sm" onclick={openAddPaymentModal}>
          <Plus class="h-3.5 w-3.5" />
          {appState.tr('treatmentAddPayment')}
        </button>
      {/if}
      <button
        type="button"
        class="btn btn-outline btn-sm"
        disabled={sendingInvoice}
        onclick={handleSendInvoiceMail}
      >
        {#if sendingInvoice}
          <span class="loading loading-spinner loading-xs"></span>
        {:else}
          <Mail class="h-3.5 w-3.5" />
        {/if}
        {sendingInvoice
          ? appState.tr('treatmentSendingInvoiceMail')
          : appState.tr('treatmentSendInvoiceMail')}
      </button>
      <button
        type="button"
        class="btn btn-outline btn-sm"
        disabled={preparingMessage || sendingMessage}
        onclick={handlePrepareInvoiceMessage}
      >
        {#if preparingMessage}
          <span class="loading loading-spinner loading-xs"></span>
        {:else}
          <MessageSquare class="h-3.5 w-3.5" />
        {/if}
        {preparingMessage
          ? appState.tr('treatmentSendingInvoiceMessage')
          : appState.tr('treatmentSendInvoiceMessage')}
      </button>
      <button
        type="button"
        class="btn btn-outline btn-sm"
        onclick={() => {
          closeTreatmentDetailModal();
          appState.navigate(`/medical-treatments/${tr.id}/edit`);
        }}
      >
        <Pencil class="h-3.5 w-3.5" />
        {appState.tr('edit')}
      </button>
    {/if}
    <button type="button" class="btn btn-ghost btn-sm" onclick={closeTreatmentDetailModal}>
      {appState.tr('close')}
    </button>
  {/snippet}
</Modal>

<!-- Add Payment Modal (stays in patient context) -->
<Modal
  open={paymentModalOpen}
  title={appState.tr('paymentNewTitle')}
  boxClass="max-w-2xl"
  hideActions
  onCancel={() => (paymentModalOpen = false)}
>
  {#if paymentModalOpen && detailData}
    <PaymentForm
      fixedMedicalTreatmentId={detailData.treatment.id}
      fixedTreatmentLabel={formatTreatmentSummary(detailData.treatment)}
      defaultAmount={treatmentRemainingAmount(detailData.treatment)}
      defaultAccountOwner={detailData.treatment.patient_last_name}
      onSaved={handlePaymentSaved}
      onCancel={() => (paymentModalOpen = false)}
    />
  {/if}
</Modal>

<!-- Add Document Scan Modal -->
<Modal
  open={scanAddModalOpen}
  title={appState.tr('documentScanNewTitle')}
  boxClass="max-w-lg"
  loading={scanSaving}
  hideActions
  onCancel={() => {
    if (!scanSaving) scanAddModalOpen = false;
  }}
>
  {#if scanAddModalOpen && patient}
    <form onsubmit={handleCreateScan} class="space-y-4">
      <div class="text-sm">
        <span class="text-base-content/70 font-medium">{appState.tr('documentScanPatient')}:</span>
        <span class="ml-1 font-semibold">{patientDisplayName}</span>
      </div>

      <label class="form-control w-full">
        <div class="label">
          <span class="label-text font-medium">{appState.tr('documentScanTitle')}</span>
        </div>
        <input
          type="text"
          class="input input-bordered input-sm w-full"
          maxlength={255}
          bind:value={scanTitle}
          disabled={scanSaving}
        />
      </label>

      <div class="space-y-2">
        <div class="label-text font-medium">{appState.tr('documentScanFile')}</div>
        <button
          type="button"
          class="btn btn-outline btn-sm"
          disabled={scanSaving}
          onclick={handlePickScanFile}
        >
          <FileUp class="h-4 w-4" />
          {appState.tr('documentScanChooseFile')}
        </button>

        {#if scanSourcePath}
          <div class="bg-base-200/70 rounded-lg p-2.5 text-xs">
            <span class="font-semibold">{appState.tr('documentScanSelectedFile')}:</span>
            <span class="ml-1 font-mono break-all">{scanSourcePath}</span>
          </div>
        {/if}

        {#if scanFieldError}
          <p class="text-error text-xs">{scanFieldError}</p>
        {/if}
      </div>

      <div class="modal-action pt-2">
        <button
          type="button"
          class="btn btn-ghost btn-sm"
          disabled={scanSaving}
          onclick={() => (scanAddModalOpen = false)}
        >
          {appState.tr('close')}
        </button>
        <button type="submit" class="btn btn-primary btn-sm" disabled={scanSaving}>
          {#if scanSaving}
            <span class="loading loading-spinner loading-xs"></span>
          {/if}
          {appState.tr('documentScanAddBtn')}
        </button>
      </div>
    </form>
  {/if}
</Modal>

<!-- Document Scan Preview Modal -->
<Modal
  open={scanDetailModalOpen}
  title={scanDetail?.title?.trim() || scanDetail?.file || appState.tr('documentScanDetailTitle')}
  boxClass="max-w-4xl"
  hideActions={!scanDetail}
  onCancel={closeScanDetailModal}
>
  {#if scanDetailLoading}
    <div class="flex justify-center py-8">
      <span class="loading loading-spinner loading-md text-primary"></span>
    </div>
  {:else if scanDetail}
    <div class="space-y-3">
      <div class="text-base-content/70 flex flex-wrap items-center justify-between gap-2 text-xs">
        <span class="font-mono">{scanDetail.file ?? ''}</span>
        <span>{scanDetail.created_at ?? ''}</span>
      </div>

      {#if !scanDetail.file_exists || !scanDetail.file_path}
        <div class="alert alert-warning text-sm">
          <AlertTriangle class="h-5 w-5 shrink-0" />
          <span>{appState.tr('documentScanMissingFile')}</span>
        </div>
      {:else if scanDetail.is_pdf}
        <iframe
          title={scanDetail.title ?? scanDetail.file ?? 'PDF preview'}
          src={scanPdfBlobUrl ?? scanAssetUrl(scanDetail.file_path)}
          class="border-base-300 bg-base-200 h-[65vh] w-full rounded-lg border"
        ></iframe>
      {:else}
        <div class="bg-base-200/50 border-base-300 flex justify-center rounded-lg border p-2">
          <img
            src={scanAssetUrl(scanDetail.file_path)}
            alt={scanDetail.title ?? scanDetail.file ?? 'Document scan'}
            class="max-h-[65vh] rounded object-contain"
          />
        </div>
      {/if}
    </div>
  {/if}

  {#snippet footer()}
    {#if scanDetail && scanDetail.file_exists}
      <button
        type="button"
        class="btn btn-outline btn-sm"
        disabled={scanOpeningViewer}
        onclick={handleOpenInViewer}
      >
        {#if scanOpeningViewer}
          <span class="loading loading-spinner loading-xs"></span>
        {:else}
          <ExternalLink class="h-3.5 w-3.5" />
        {/if}
        {appState.tr('documentScanOpenViewer')}
      </button>
    {/if}
    <button type="button" class="btn btn-ghost btn-sm" onclick={closeScanDetailModal}>
      {appState.tr('close')}
    </button>
  {/snippet}
</Modal>

<MessageConfirmModal
  preview={messagePreview}
  bind:messageBody
  sending={sendingMessage}
  error={messageError}
  onConfirm={handleConfirmInvoiceMessage}
  onCancel={() => {
    if (!sendingMessage) {
      messagePreview = null;
      messageBody = '';
      messageError = null;
    }
  }}
/>
