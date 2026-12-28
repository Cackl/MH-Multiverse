<script lang="ts">
  import { openUrl } from '@tauri-apps/plugin-opener'
  import { confirmRequest } from '../lib/store'

  let stayBtn: HTMLButtonElement | undefined

  // Focus the safe choice when a question appears.
  $: if ($confirmRequest && stayBtn) stayBtn.focus()

  function answer(ok: boolean) {
    $confirmRequest?.resolve(ok)
  }

  function onKeydown(e: KeyboardEvent) {
    if ($confirmRequest && e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); answer(false) }
  }
</script>

<svelte:window on:keydown|capture={onKeydown} />

{#if $confirmRequest}
  <!-- svelte-ignore a11y-click-events-have-key-events a11y-no-static-element-interactions -->
  <div class="modal-backdrop" on:click={e => { if (e.target === e.currentTarget) answer(false) }}>
    <div class="confirm-modal" role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" aria-describedby="confirm-message">
      <div class="confirm-header">
        <span id="confirm-title" class="confirm-title">{$confirmRequest.title}</span>
      </div>
      <div class="confirm-body">
        <!-- Odd parts were between backticks: a link when it starts with https://, else code. -->
        <p id="confirm-message" class="confirm-message">{#each $confirmRequest.message.split('`') as part, i}{#if i % 2 && part.startsWith('https://')}<button type="button" class="link" on:click={() => openUrl(part)}>{part.slice(8)}</button>{:else if i % 2}<code>{part}</code>{:else}{part}{/if}{/each}</p>
        {#if $confirmRequest.note}
          <div class="import-note"><i class="note-icon">i</i>{$confirmRequest.note}</div>
        {/if}
      </div>
      <div class="confirm-footer">
        <button class="btn btn-sm btn-outline" bind:this={stayBtn} on:click={() => answer(false)}>
          {$confirmRequest.cancelLabel}
        </button>
        {#if $confirmRequest.okLabel}
          <button class="btn btn-sm {$confirmRequest.okClass ?? 'btn-red'}" on:click={() => answer(true)}>
            {$confirmRequest.okLabel}
          </button>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .confirm-modal {
    width: min(420px, calc(100vw - 32px));
    background: var(--bg-1);
    border: 1px solid var(--border-lit);
    border-radius: var(--radius-md);
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.6);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .confirm-header {
    padding: 12px 16px;
    border-bottom: 1px solid var(--border);
  }

  .confirm-title {
    font-family: var(--font-head);
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-0);
  }

  .confirm-body {
    padding: 18px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .confirm-message .link {
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    color: var(--accent);
    cursor: pointer;
  }
  .confirm-message .link:hover { text-decoration: underline; }

  .confirm-message code {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 1px 4px;
    background: var(--bg-3);
    border-radius: var(--radius-sm);
    color: var(--text-0);
    overflow-wrap: anywhere;
  }

  .confirm-message {
    margin: 0;
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-1);
    white-space: pre-line;
  }

  .confirm-footer {
    padding: 12px 16px;
    border-top: 1px solid var(--border);
    background: var(--chrome-footer-bg);
    display: flex;
    justify-content: flex-end;
    gap: 10px;
  }
</style>
