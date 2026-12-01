<script lang="ts">
  // From Backup file list, Upload File and summary, shared by the Add and Edit tabs of ServerModal.
  import { tip } from '../../lib/tooltip'

  export let backups: { path: string; player_name: string; modified: string | null }[]
  export let hasGameExe: boolean
  export let loading: boolean
  export let scanError: string
  export let path: string
  export let parseError: string
  export let summary: { player_name: string; email: string; avatar_count: number; team_up_count: number; item_count: number } | null
  export let onPick: (path: string) => void
  export let onUpload: () => void

  const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p
  const formatDate = (iso: string | null) => !iso ? ''
    : new Date(iso).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })
</script>

<div class="form-group">
  <span class="field-label">From Download folder</span>
  {#if !hasGameExe}
    <div class="hint-block">Set the game executable path in Settings to enable this.</div>
  {:else if loading}
    <div class="hint-block">Scanning...</div>
  {:else if scanError}
    <div class="error">{scanError}</div>
  {:else if backups.length === 0}
    <div class="hint-block">No backups found. Use Upload File below.</div>
  {:else}
    <div class="file-list">
      {#each backups as backup (backup.path)}
        <button
          type="button"
          class="file-row"
          class:selected={path === backup.path}
          on:click={() => onPick(backup.path)}
        >
          <span class="file-name">{backup.player_name}</span>
          <span class="file-date">{formatDate(backup.modified)}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>

<button type="button" class="btn btn-outline btn-sm" on:click={onUpload}>
  Upload File
</button>

{#if parseError}
  <div class="error">{parseError}</div>
{/if}

{#if summary}
  <div class="import-summary">
    <div class="summary-row">
      <span class="summary-label">File</span>
      <span class="summary-value mono" use:tip={path}>{fileName(path)}</span>
    </div>
    <div class="summary-row">
      <span class="summary-label">Player</span>
      <span class="summary-value">{summary.player_name}</span>
    </div>
    <div class="summary-row">
      <span class="summary-label">Email</span>
      <span class="summary-value mono">{summary.email}</span>
    </div>
    <div class="summary-row">
      <span class="summary-label">Contents</span>
      <span class="summary-value">
        {summary.avatar_count} heroes, {summary.team_up_count} team-ups, {summary.item_count} items
      </span>
    </div>
  </div>
{/if}

<style>
  /* form-group, error, hint-block and btn-sm match ServerModal's local rules. */
  .form-group { display: flex; flex-direction: column; gap: 5px; }
  .error {
    font-size: var(--fs-min);
    color: var(--text-3);
    padding: 8px 10px;
    border: 1px solid color-mix(in srgb, var(--red) 40%, transparent);
    background: var(--red-dim);
    border-radius: var(--radius-sm);
  }
  .hint-block { font-size: 12px; color: var(--text-3); padding: 6px 0; }
  .btn-sm { padding: 5px 10px; font-size: 11px; align-self: flex-start; }

  .file-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 140px;
    overflow-y: auto;
  }
  .file-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 10px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    cursor: pointer;
    text-align: left;
    transition: border-color 0.1s, background 0.1s;
  }
  .file-row:hover { background: var(--bg-2); border-color: var(--border-mid); }
  .file-row.selected {
    border-color: var(--accent-dim);
    background: var(--accent-glow);
  }
  .file-name { font-size: 12px; color: var(--text-1); }
  .file-date { font-size: 11px; color: var(--text-3); flex-shrink: 0; }

  .import-summary {
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .summary-row { display: flex; align-items: baseline; gap: 10px; }
  .summary-label {
    font-family: var(--font-head);
    font-size: var(--fs-min);
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--text-3);
    width: 56px;
    flex-shrink: 0;
  }
  .summary-value {
    font-size: 12px;
    color: var(--text-1);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .summary-value.mono { font-family: var(--font-mono); }
</style>
