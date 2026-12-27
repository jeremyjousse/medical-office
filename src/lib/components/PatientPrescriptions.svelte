<script lang="ts">
  import { ExternalLink, Mail, MessageSquare, Plus, Trash2 } from '@lucide/svelte';
  import {
    createPrescription,
    deletePrescription,
    openPrescriptionPdf,
    parseApiError,
    preparePrescriptionMessage,
    sendPrescriptionMail,
    sendPrescriptionMessage,
    type CareLocation,
    type PatientView,
    type PreparedMessagePreview,
    type Prescription,
    type PrescriptionType,
  } from '../api';
  import MessageConfirmModal from './MessageConfirmModal.svelte';
  import Modal from './Modal.svelte';
  import { appState } from '../state.svelte';

  interface Props {
    patient: PatientView;
    prescriptions: Prescription[];
    onChanged: () => Promise<void>;
  }

  let { patient, prescriptions, onChanged }: Props = $props();

  let addModalOpen = $state(false);
  let rxType = $state<PrescriptionType>('orthopedic_insoles');
  let rxDate = $state('');
  let careLocation = $state<CareLocation>('DOMICILE');
  let annualSessions = $state<number>(5);
  let note = $state('');
  let fieldErrors = $state<Record<string, string>>({});
  let saving = $state(false);

  let openingPdfId = $state<number | null>(null);
  let sendingMailId = $state<number | null>(null);
  let preparingMessageId = $state<number | null>(null);
  let sendingMessage = $state(false);
  let messageConfirm = $state<{ id: number; preview: PreparedMessagePreview } | null>(null);
  let messageBody = $state('');
  let messageError = $state<string | null>(null);
  let deleteTarget = $state<Prescription | null>(null);
  let deleting = $state(false);

  let hasPodGrade = $derived(
    patient.pod_grade !== null &&
      patient.pod_grade !== undefined &&
      [1, 2, 3].includes(patient.pod_grade),
  );

  function todayIsoDate(): string {
    const now = new Date();
    const y = now.getFullYear();
    const m = String(now.getMonth() + 1).padStart(2, '0');
    const d = String(now.getDate()).padStart(2, '0');
    return `${y}-${m}-${d}`;
  }

  function defaultSessionsForGrade(grade: number | null): number {
    if (grade === 3) return 8;
    if (grade === 2) return 5;
    return 4;
  }

  export function openCreateModal() {
    rxType = 'orthopedic_insoles';
    rxDate = todayIsoDate();
    careLocation = 'DOMICILE';
    annualSessions = defaultSessionsForGrade(patient.pod_grade);
    note = '';
    fieldErrors = {};
    addModalOpen = true;
  }

  function typeLabel(ptype: string): string {
    if (ptype === 'pod_gradation') {
      return appState.tr('prescriptionTypePodGradation');
    }
    return appState.tr('prescriptionTypeInsoles');
  }

  function detailsSummary(rx: Prescription): string {
    if (rx.prescription_type !== 'pod_gradation') {
      return appState.tr('prescriptionInsolesSummary');
    }
    const parts: string[] = [];
    if (rx.pod_grade) {
      parts.push(appState.tr('patientPodGradeOption', { grade: rx.pod_grade }));
    }
    if (rx.care_location) {
      parts.push(
        rx.care_location === 'CABINET'
          ? appState.tr('prescriptionCareLocationOffice')
          : appState.tr('prescriptionCareLocationHome'),
      );
    }
    if (rx.annual_sessions) {
      parts.push(appState.tr('prescriptionSessionsPerYear', { count: rx.annual_sessions }));
    }
    return parts.join(' · ') || '—';
  }

  async function handleCreateSubmit(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    fieldErrors = {};
    try {
      await createPrescription({
        patient_id: patient.id,
        prescription_type: rxType,
        date: rxDate,
        care_location: rxType === 'pod_gradation' ? careLocation : null,
        annual_sessions: rxType === 'pod_gradation' ? Number(annualSessions) : null,
        note: note.trim() ? note.trim() : null,
      });
      addModalOpen = false;
      appState.addFlash('success', appState.tr('prescriptionCreatedSuccess'));
      await onChanged();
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

  async function handleOpenPdf(id: number) {
    openingPdfId = id;
    try {
      await openPrescriptionPdf(id, appState.locale);
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      openingPdfId = null;
    }
  }

  async function handleSendMail(id: number) {
    sendingMailId = id;
    try {
      await sendPrescriptionMail(id, appState.locale);
      appState.addFlash('success', appState.tr('prescriptionMailPrepared'));
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      sendingMailId = null;
    }
  }

  async function handlePrepareMessage(id: number) {
    preparingMessageId = id;
    messageError = null;
    try {
      const preview = await preparePrescriptionMessage(id, appState.locale);
      messageConfirm = { id, preview };
      messageBody = preview.message_body;
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      preparingMessageId = null;
    }
  }

  async function handleConfirmMessage() {
    if (!messageConfirm) return;
    sendingMessage = true;
    messageError = null;
    try {
      await sendPrescriptionMessage(messageConfirm.id, appState.locale, messageBody);
      messageConfirm = null;
      messageBody = '';
      appState.addFlash('success', appState.tr('prescriptionMessageSent'));
    } catch (err) {
      messageError = parseApiError(err, appState.locale).message;
    } finally {
      sendingMessage = false;
    }
  }

  async function handleConfirmDelete() {
    if (!deleteTarget) return;
    deleting = true;
    try {
      await deletePrescription(deleteTarget.id);
      deleteTarget = null;
      appState.addFlash('success', appState.tr('prescriptionDeletedSuccess'));
      await onChanged();
    } catch (err) {
      appState.addFlash('error', parseApiError(err, appState.locale).message);
    } finally {
      deleting = false;
    }
  }
</script>

<div class="border-base-200 space-y-3 border-t pt-4">
  <div class="flex flex-wrap items-center justify-between gap-2">
    <h2 class="text-lg font-semibold">{appState.tr('prescriptionsTitle')}</h2>
    <button type="button" class="btn btn-xs btn-primary" onclick={openCreateModal}>
      <Plus class="h-3.5 w-3.5" />
      {appState.tr('patientAddPrescription')}
    </button>
  </div>

  {#if prescriptions.length === 0}
    <p class="text-base-content/60 py-2 text-sm">{appState.tr('prescriptionNoRecords')}</p>
  {:else}
    <div class="overflow-x-auto">
      <table class="table-zebra table-sm border-base-200 table border">
        <thead>
          <tr>
            <th>{appState.tr('prescriptionDate')}</th>
            <th>{appState.tr('prescriptionType')}</th>
            <th>{appState.tr('prescriptionDetails')}</th>
            <th>{appState.tr('prescriptionNote')}</th>
            <th class="text-right">{appState.tr('actions')}</th>
          </tr>
        </thead>
        <tbody>
          {#each prescriptions as rx (rx.id)}
            <tr>
              <td class="whitespace-nowrap">{rx.date}</td>
              <td class="font-medium">{typeLabel(rx.prescription_type)}</td>
              <td>{detailsSummary(rx)}</td>
              <td class="max-w-xs truncate">{rx.note ?? ''}</td>
              <td class="whitespace-nowrap">
                <div class="flex justify-end gap-1">
                  <button
                    type="button"
                    class="btn btn-xs btn-outline"
                    disabled={openingPdfId === rx.id}
                    onclick={() => handleOpenPdf(rx.id)}
                  >
                    {#if openingPdfId === rx.id}
                      <span class="loading loading-spinner loading-xs"></span>
                    {:else}
                      <ExternalLink class="h-3.5 w-3.5" />
                    {/if}
                    {appState.tr('prescriptionOpenPdf')}
                  </button>
                  <button
                    type="button"
                    class="btn btn-xs btn-outline"
                    disabled={sendingMailId === rx.id}
                    onclick={() => handleSendMail(rx.id)}
                  >
                    {#if sendingMailId === rx.id}
                      <span class="loading loading-spinner loading-xs"></span>
                    {:else}
                      <Mail class="h-3.5 w-3.5" />
                    {/if}
                    {sendingMailId === rx.id
                      ? appState.tr('prescriptionSendingMail')
                      : appState.tr('prescriptionSendMail')}
                  </button>
                  <button
                    type="button"
                    class="btn btn-xs btn-outline"
                    disabled={preparingMessageId === rx.id || sendingMessage}
                    onclick={() => handlePrepareMessage(rx.id)}
                  >
                    {#if preparingMessageId === rx.id}
                      <span class="loading loading-spinner loading-xs"></span>
                    {:else}
                      <MessageSquare class="h-3.5 w-3.5" />
                    {/if}
                    {preparingMessageId === rx.id
                      ? appState.tr('prescriptionSendingMessage')
                      : appState.tr('prescriptionSendMessage')}
                  </button>
                  <button
                    type="button"
                    class="btn btn-xs btn-ghost text-error"
                    aria-label={appState.tr('destroy')}
                    onclick={() => (deleteTarget = rx)}
                  >
                    <Trash2 class="h-3.5 w-3.5" />
                  </button>
                </div>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</div>

<Modal
  open={addModalOpen}
  title={appState.tr('prescriptionNewTitle')}
  boxClass="max-w-lg"
  hideActions
  onCancel={() => (addModalOpen = false)}
>
  <form onsubmit={handleCreateSubmit} class="space-y-4">
    <div>
      <label class="label" for="rx-type">
        <span class="label-text font-medium">{appState.tr('prescriptionType')} *</span>
      </label>
      <select
        id="rx-type"
        class={['select select-bordered w-full', fieldErrors.prescription_type && 'select-error']}
        bind:value={rxType}
      >
        <option value="orthopedic_insoles">{appState.tr('prescriptionTypeInsoles')}</option>
        <option value="pod_gradation" disabled={!hasPodGrade}>
          {appState.tr('prescriptionTypePodGradation')}
          {#if hasPodGrade && patient.pod_grade}
            ({appState.tr('patientPodGradeOption', { grade: patient.pod_grade })})
          {/if}
        </option>
      </select>
      {#if !hasPodGrade}
        <p class="text-base-content/70 mt-1 text-xs">
          {appState.tr('prescriptionPodGradeRequiredNotice')}
        </p>
      {/if}
      {#if fieldErrors.prescription_type}
        <p class="text-error mt-1 text-xs">{fieldErrors.prescription_type}</p>
      {/if}
    </div>

    <div>
      <label class="label" for="rx-date">
        <span class="label-text font-medium">{appState.tr('prescriptionDate')} *</span>
      </label>
      <input
        id="rx-date"
        type="date"
        class={['input input-bordered w-full', fieldErrors.date && 'input-error']}
        bind:value={rxDate}
      />
      {#if fieldErrors.date}
        <p class="text-error mt-1 text-xs">{fieldErrors.date}</p>
      {/if}
    </div>

    {#if rxType === 'pod_gradation'}
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <div>
          <label class="label" for="rx-care-location">
            <span class="label-text font-medium">{appState.tr('prescriptionCareLocation')}</span>
          </label>
          <select
            id="rx-care-location"
            class={['select select-bordered w-full', fieldErrors.care_location && 'select-error']}
            bind:value={careLocation}
          >
            <option value="DOMICILE">{appState.tr('prescriptionCareLocationHome')}</option>
            <option value="CABINET">{appState.tr('prescriptionCareLocationOffice')}</option>
          </select>
          {#if fieldErrors.care_location}
            <p class="text-error mt-1 text-xs">{fieldErrors.care_location}</p>
          {/if}
        </div>

        <div>
          <label class="label" for="rx-sessions">
            <span class="label-text font-medium">{appState.tr('prescriptionAnnualSessions')}</span>
          </label>
          <input
            id="rx-sessions"
            type="number"
            min="1"
            max="50"
            step="1"
            class={['input input-bordered w-full', fieldErrors.annual_sessions && 'input-error']}
            bind:value={annualSessions}
          />
          {#if fieldErrors.annual_sessions}
            <p class="text-error mt-1 text-xs">{fieldErrors.annual_sessions}</p>
          {/if}
        </div>
      </div>
    {/if}

    <div>
      <label class="label" for="rx-note">
        <span class="label-text font-medium">{appState.tr('prescriptionNote')}</span>
      </label>
      <textarea
        id="rx-note"
        rows="3"
        class={['textarea textarea-bordered w-full', fieldErrors.note && 'textarea-error']}
        bind:value={note}></textarea>
      {#if fieldErrors.note}
        <p class="text-error mt-1 text-xs">{fieldErrors.note}</p>
      {/if}
    </div>

    <div class="flex justify-end gap-2 pt-2">
      <button
        type="button"
        class="btn btn-ghost btn-sm"
        disabled={saving}
        onclick={() => (addModalOpen = false)}
      >
        {appState.tr('cancel')}
      </button>
      <button type="submit" class="btn btn-primary btn-sm" disabled={saving}>
        {#if saving}
          <span class="loading loading-spinner loading-xs"></span>
          {appState.tr('saving')}
        {:else}
          {appState.tr('prescriptionCreateBtn')}
        {/if}
      </button>
    </div>
  </form>
</Modal>

<Modal
  open={deleteTarget !== null}
  title={appState.tr('prescriptionDeleteConfirmTitle')}
  confirmLabel={appState.tr('destroy')}
  confirmVariant="error"
  loading={deleting}
  onConfirm={handleConfirmDelete}
  onCancel={() => (deleteTarget = null)}
>
  {#if deleteTarget}
    <p>{appState.tr('prescriptionDeleteConfirmBody', { date: deleteTarget.date })}</p>
  {/if}
</Modal>

<MessageConfirmModal
  preview={messageConfirm?.preview ?? null}
  bind:messageBody
  sending={sendingMessage}
  error={messageError}
  onConfirm={handleConfirmMessage}
  onCancel={() => {
    if (!sendingMessage) {
      messageConfirm = null;
      messageBody = '';
      messageError = null;
    }
  }}
/>
