<script lang="ts">
  import { AlertCircle, FileText, MessageSquare } from '@lucide/svelte';
  import type { PreparedMessagePreview } from '../api';
  import Modal from './Modal.svelte';
  import { appState } from '../state.svelte';

  interface Props {
    preview: PreparedMessagePreview | null;
    messageBody: string;
    sending: boolean;
    error?: string | null;
    onConfirm: () => void;
    onCancel: () => void;
  }

  let {
    preview,
    messageBody = $bindable(''),
    sending,
    error = null,
    onConfirm,
    onCancel,
  }: Props = $props();

  let isBodyEmpty = $derived(messageBody.trim().length === 0);
</script>

<Modal
  open={preview !== null}
  title={appState.tr('messageConfirmTitle')}
  confirmLabel={appState.tr('messageConfirmSendBtn')}
  confirmDisabled={isBodyEmpty}
  loading={sending}
  boxClass="max-w-lg"
  {onConfirm}
  {onCancel}
>
  {#if preview}
    <div class="space-y-3">
      <div class="alert alert-info text-xs">
        <MessageSquare class="h-4 w-4 shrink-0" />
        <span>{appState.tr('messageConfirmNotice')}</span>
      </div>

      {#if error}
        <div class="alert alert-error text-xs" role="alert">
          <AlertCircle class="h-4 w-4 shrink-0" />
          <span>{error}</span>
        </div>
      {/if}

      <div class="border-base-200 divide-base-200 divide-y rounded-lg border text-sm">
        <div class="flex items-center justify-between gap-2 px-3 py-2">
          <span class="text-base-content/70 font-medium">
            {appState.tr('messageConfirmRecipient')}
          </span>
          <span class="font-medium">{preview.patient_name || '—'}</span>
        </div>
        <div class="flex items-center justify-between gap-2 px-3 py-2">
          <span class="text-base-content/70 font-medium">
            {appState.tr('messageConfirmMobilePhone')}
          </span>
          <span class="font-mono font-semibold">{preview.recipient_phone}</span>
        </div>
        <div class="flex items-center justify-between gap-2 px-3 py-2">
          <span class="text-base-content/70 font-medium">
            {appState.tr('messageConfirmAttachment')}
          </span>
          <span class="inline-flex items-center gap-1.5 font-mono text-xs">
            <FileText class="h-3.5 w-3.5" />
            {preview.attachment_name}
          </span>
        </div>
      </div>

      <div>
        <label class="label pt-0" for="message-confirm-body">
          <span class="label-text text-xs font-medium">{appState.tr('messageConfirmBody')} *</span>
        </label>
        <textarea
          id="message-confirm-body"
          rows="6"
          maxlength={4000}
          disabled={sending}
          class={['textarea textarea-bordered w-full text-sm', isBodyEmpty && 'textarea-error']}
          bind:value={messageBody}></textarea>
        {#if isBodyEmpty}
          <p class="text-error mt-1 text-xs">{appState.tr('err_required')}</p>
        {/if}
      </div>
    </div>
  {/if}
</Modal>
