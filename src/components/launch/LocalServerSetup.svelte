<script lang="ts">
  // Set up a local server for the active game install: MHServerEmu (an exe the player has, or for 1.52
  // the GitHub release on a click), the game data copied from the game, and a local profile with a new
  // account or one from an `!account download` backup. Step 1 is the server, step 2 the account.
  // Nothing downloads or changes until step 2's button.
  import { onDestroy, tick } from 'svelte'
  import { invoke } from '@tauri-apps/api/core'
  import { listen } from '@tauri-apps/api/event'
  import { open } from '@tauri-apps/plugin-dialog'
  import { appConfig, setServerExe, upsertServer, refreshPersistence, serverRunning, type Server, type UpdateProgress } from '../../lib/store'
  import { syncAccount, importAccount, validateEmail, validateNewAccount, validatePlayerName } from '../../lib/accountCommands'
  import { pickExe } from '../../lib/browseExe'
  import { tip } from '../../lib/tooltip'

  export let onClose: () => void

  // JSON storage has one built-in account that accepts any login, as in Add server.
  const JSON_ACCOUNT_EMAIL = 'default@mhserveremu'
  const JSON_PLACEHOLDER_PASSWORD = 'local'

  const install = $appConfig.linked.find(l => l.id === $appConfig.active_linked_id) ?? null
  const gameExe = $appConfig.game_exe
  let version = install?.version ?? ''
  let step: 1 | 2 = 1
  let bodyEl: HTMLElement
  let endEl: HTMLElement

  // MHServerEmu releases are built for 1.52 only (checked on 1.0.3). Nightlies are left out: they have
  // no Apache, so a first server from one would be missing the Store. install_server checks the build
  // again after the download.
  const RELEASE_BUILD = '1.52'
  let source: 'release' | 'pick' = 'pick'
  // Only asked for a fresh release install. A picked MHServerEmu keeps the storage it has.
  let storage: 'accounts' | 'json' = 'accounts'
  let dir = ''
  let pickedExe = ''
  let pickedJson = false
  let profileName = version ? `Local ${version}` : 'Local'
  let email = ''
  let playerName = ''
  let password = ''
  let makeAdmin = true

  type Backup = { player_name: string, email: string, avatar_count: number, team_up_count: number, item_count: number, version: string | null }
  let from: 'new' | 'backup' = 'new'
  let backupPath = ''
  let backup: Backup | null = null
  let backupError = ''
  // The account a backup went into, so a retry after the profile fails to save doesn't import it again.
  let imported: { email: string, password: string } | null = null

  type Release = { tag: string, size: number, html_url: string }
  let release: Release | null = null
  let releaseError = ''
  let checkingRelease = false

  let busy = false
  let status = ''
  let error = ''
  // Kept after the server is in place, so a retry after an account error doesn't download again.
  let installedExe = ''
  // The release, once downloaded, so a retry after a later step fails doesn't download into the now-full folder.
  let downloadedExe = ''

  async function init() {
    if (!version && gameExe) version = await invoke<string | null>('detect_client_version', { gameExe }).catch(() => null) ?? ''
    if (!version) return
    if (profileName === 'Local') profileName = `Local ${version}`
    if (version === RELEASE_BUILD) checkRelease()
  }

  // Only asks GitHub for the latest release and its size. Nothing downloads until Set up.
  async function checkRelease() {
    checkingRelease = true
    releaseError = ''
    try {
      release = await invoke<Release>('check_server_release')
    } catch (e) {
      releaseError = String(e)
    }
    checkingRelease = false
  }
  init()

  const mb = (n: number) => `${(n / 1e6).toFixed(0)} MB`

  async function browseDir() {
    const picked = await open({ directory: true, multiple: false })
    if (typeof picked === 'string') dir = picked
  }

  async function browseExe() {
    const exe = await pickExe()
    if (!exe) return
    pickedExe = exe
    pickedJson = await invoke<boolean>('uses_json_persistence', { serverExe: exe }).catch(() => false)
  }

  // Opens on the newest backup in the game's Download folder, when there is one.
  async function browseBackup() {
    const found = await invoke<{ path: string }[]>('scan_download_backups', { gameExe }).catch(() => [])
    const path = await open({ multiple: false, defaultPath: found[0]?.path, filters: [{ name: 'JSON Account Export', extensions: ['json'] }] })
    if (typeof path !== 'string') return
    backupError = ''
    try {
      // No server yet, so its version is checked here instead of by the command.
      const b = await invoke<Backup>('parse_import_json', { jsonPath: path, serverExe: '' })
      if (b.version !== version) throw b.version
        ? `This backup is from ${b.version} and this game is ${version}. Saves can't move between game versions.`
        : "This backup's save data has no readable game version."
      clearBackupFields()
      backup = b
      backupPath = path
      fillFromBackup()
    } catch (e) {
      backupError = String(e)
    }
  }

  // Values the server would refuse for a new account are left out, like a JSON server's built-in email.
  const backupEmail = (b: Backup) => validateEmail(b.email) ? '' : b.email
  const backupPlayer = (b: Backup) => validatePlayerName(b.player_name) ? '' : b.player_name
  function fillFromBackup() {
    if (!backup) return
    email = backupEmail(backup)
    playerName = backupPlayer(backup)
  }
  function clearBackupFields() {
    if (!backup) return
    if (email === backupEmail(backup)) email = ''
    if (playerName === backupPlayer(backup)) playerName = ''
  }
  function setFrom(v: typeof from) {
    if (v === from) return
    from = v
    if (v === 'backup') fillFromBackup()
    else clearBackupFields()
  }

  // Account.db storage needs an account made for the player. JSON storage has its built-in one.
  $: needsAccount = source === 'pick' ? !(pickedExe && pickedJson) : storage === 'accounts'
  // A picked JSON server may hold progress, and its one save is what the backup goes into.
  $: replacesSave = from === 'backup' && source === 'pick' && !!pickedExe && pickedJson
  $: canNext = !busy && !!version && !!gameExe && (source === 'pick' ? !!pickedExe : !!dir.trim() && !!release)
  $: canSubmit = !busy && !!profileName.trim() && (from === 'new' || !!backup)
  // Progress and errors end the body, so a window short enough to scroll moves down to them.
  $: if (busy || error) tick().then(() => endEl?.scrollIntoView({ block: 'nearest' }))

  async function goTo(n: typeof step) {
    error = ''
    step = n
    await tick()
    bodyEl.scrollTop = 0
    bodyEl.querySelector<HTMLElement>('input:checked')?.focus()
  }

  async function next() {
    error = ''
    if (source === 'pick') {
      busy = true
      const serverVersion = await invoke<string | null>('detect_server_version', { serverExe: pickedExe }).catch(() => null)
      busy = false
      if (serverVersion && serverVersion !== version) {
        error = `That MHServerEmu is for ${serverVersion}, and this game is ${version}.`
        return
      }
    }
    await goTo(2)
  }

  let progress: UpdateProgress | null = null
  let unlisten: (() => void) | null = null
  onDestroy(() => unlisten?.())

  async function setUp() {
    error = ''
    const name = profileName.trim()
    const account = { email: email.trim(), playerName: playerName.trim(), password: password.trim() }
    if (needsAccount && !installedExe) {
      const bad = validateNewAccount(account)
      if (bad) { error = bad; return }
    } else if (from === 'new' && account.playerName && !installedExe) {
      const bad = validatePlayerName(account.playerName)
      if (bad) { error = bad; return }
    }
    // Switching servers refuses while one runs, so ask before anything downloads.
    if (!installedExe && $serverRunning) { error = 'Stop the server on the Server tab first.'; return }
    busy = true
    try {
      if (!installedExe) {
        let exe = pickedExe
        if (source === 'release' && downloadedExe) {
          exe = downloadedExe
        } else if (source === 'release' && release) {
          status = 'Downloading MHServerEmu...'
          unlisten = await listen<UpdateProgress>('update-progress', e => { progress = e.payload })
          try {
            exe = await invoke<string>('install_server', { version, dir: dir.trim(), releaseTag: release.tag })
            downloadedExe = exe
          } finally {
            unlisten?.()
            unlisten = null
            progress = null
          }
        }
        if (source === 'release' && storage === 'json') {
          // An empty name keeps the server's default, Player. The server reads it on every start.
          const updates: Record<string, Record<string, string>> = { PlayerManager: { UseJsonDBManager: 'true' } }
          if (from === 'new' && account.playerName) updates.JsonDBManager = { PlayerName: account.playerName }
          await invoke('write_config', { serverExe: exe, updates })
        }
        const saveError = await setServerExe(exe)
        if (saveError) throw saveError
        status = 'Copying game data...'
        await invoke('copy_game_data', { gameExe, serverExe: exe })
        installedExe = exe
        await refreshPersistence(exe)
      }

      const json = await invoke<boolean>('uses_json_persistence', { serverExe: installedExe }).catch(() => false)
      let entryEmail = JSON_ACCOUNT_EMAIL
      let entryPassword = JSON_PLACEHOLDER_PASSWORD
      if (from === 'backup') {
        if (json) {
          status = 'Restoring the backup...'
          await invoke('restore_json_account', { serverExe: installedExe, jsonPath: backupPath })
        } else {
          if (!imported) {
            const failed = await importAccount({ ...account, makeAdmin }, backupPath, { onStatus: m => { status = m } })
            if (failed) throw failed.error
            imported = { email: account.email, password: account.password }
          }
          entryEmail = imported.email
          entryPassword = imported.password
        }
      } else if (!json) {
        status = 'Creating the account...'
        const r = await syncAccount({ ...account, makeAdmin }, { onStatus: m => { status = m } })
        if (!r.ok) throw r.error
        entryEmail = account.email
        entryPassword = account.password
      }
      const entry: Server = {
        id: crypto.randomUUID(), name, host: '', email: entryEmail, is_local: true, use_https: false,
        linked_id: $appConfig.active_linked_id, start_server: true, patch_paks: [],
      }
      await upsertServer(entry, entryPassword)
      onClose()
    } catch (e) {
      error = installedExe
        ? `MHServerEmu is set up, but the profile couldn't be made: ${e}`
        : String(e)
    }
    status = ''
    busy = false
  }

  function cancel() {
    if (busy && progress) invoke('cancel_update').catch(() => {})
    else if (!busy) onClose()
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && !busy) onClose()
  }
</script>

<svelte:window on:keydown={onKeydown} />

<div class="modal-backdrop" role="dialog" aria-modal="true" aria-label="Set up a local server">
  <div class="modal">
    <div class="modal-header">
      <div class="modal-title">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="4" width="18" height="7" rx="1"/><rect x="3" y="13" width="18" height="7" rx="1"/></svg>
        <span class="modal-display-name">Set up a local server</span>
      </div>
      {#if gameExe && version}<span class="step-no" role="status">Step {step} of 2</span>{/if}
      <button class="close-btn" aria-label="Close" on:click={onClose} disabled={busy}>
        <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5"><line x1="3.5" y1="3.5" x2="10.5" y2="10.5"/><line x1="10.5" y1="3.5" x2="3.5" y2="10.5"/></svg>
      </button>
    </div>

    <div class="modal-body" bind:this={bodyEl}>
      {#if !gameExe}
        <div class="error">Set the game in Get Started first.</div>
      {:else if !version}
        <div class="error">Couldn't tell which build this game is. Set its version in Settings > Game installs.</div>
      {:else if step === 1}
        <fieldset class="group" disabled={busy}>
          <legend class="field-label">MHServerEmu</legend>
          <label class="opt" class:selected={source === 'pick'}>
            <input type="radio" name="ls-source" bind:group={source} value="pick">
            <span class="opt-text">
              <span class="opt-name">Select existing MHServerEmu</span>
              {#if pickedExe}<span class="opt-desc" use:tip={pickedExe}>{pickedExe}</span>{/if}
            </span>
            <button type="button" class="btn btn-sm btn-outline" on:click|preventDefault={() => { source = 'pick'; browseExe() }}>Browse</button>
          </label>
          {#if version === RELEASE_BUILD}
            <label class="opt" class:selected={source === 'release'}>
              <input type="radio" name="ls-source" bind:group={source} value="release">
              <span class="opt-text">
                <span class="opt-name">Download the latest release{release ? `, ${release.tag}` : ''}</span>
                <span class="opt-desc">
                  {#if checkingRelease}Checking github.com
                  {:else if release}From github.com/Crypto137/MHServerEmu ({mb(release.size)})
                  {:else}{releaseError}{/if}
                </span>
              </span>
              {#if releaseError && !checkingRelease}<button type="button" class="btn btn-sm btn-outline" on:click|preventDefault={checkRelease}>Check again</button>{/if}
            </label>
          {:else}
            <div class="hint">MHServerEmu releases are for 1.52. For {version}, build MHServerEmu yourself and select it.</div>
          {/if}
        </fieldset>

        {#if source === 'release'}
          <div class="form-group">
            <label class="field-label" for="ls-dir">Install to</label>
            <div class="with-btn">
              <input id="ls-dir" type="text" bind:value={dir}>
              <button type="button" class="btn btn-sm btn-outline" on:click={browseDir}>Browse</button>
            </div>
            <div class="hint">An empty or new folder. MHServerEmu and Apache24 go inside it.</div>
          </div>

          <fieldset class="group">
            <legend class="field-label">Storage</legend>
            <label class="opt" class:selected={storage === 'accounts'}>
              <input type="radio" name="ls-storage" bind:group={storage} value="accounts">
              <span class="opt-text">
                <span class="opt-name">Account Database</span>
                <span class="opt-desc">Stores accounts in Account.db. Allows for multiple accounts on the one server</span>
              </span>
            </label>
            <label class="opt" class:selected={storage === 'json'}>
              <input type="radio" name="ls-storage" bind:group={storage} value="json">
              <span class="opt-text">
                <span class="opt-name">Single Player JSON</span>
                <span class="opt-desc">Stores a built-in account in a JSON file. No specific email and password required</span>
              </span>
            </label>
          </fieldset>
        {/if}
      {:else}
        {#if installedExe}
          <div class="done" use:tip={installedExe}>MHServerEmu is set up in {installedExe}</div>
        {/if}

        <fieldset class="group" disabled={busy || !!imported}>
          <legend class="field-label">Account</legend>
          <label class="opt" class:selected={from === 'new'}>
            <input type="radio" name="ls-from" checked={from === 'new'} on:change={() => setFrom('new')}>
            <span class="opt-text"><span class="opt-name">New</span></span>
          </label>
          <label class="opt" class:selected={from === 'backup'}>
            <input type="radio" name="ls-from" checked={from === 'backup'} on:change={() => setFrom('backup')}>
            <span class="opt-text">
              <span class="opt-name">From backup</span>
              {#if backup}
                <span class="opt-desc" use:tip={backupPath}>{backupPath.split(/[\\/]/).pop()}</span>
                <span class="opt-desc">{backup.player_name}, {backup.avatar_count} heroes, {backup.team_up_count} team-ups, {backup.item_count} items</span>
              {:else}
                <span class="opt-desc">The file that !account download saves in the game's Download folder.</span>
              {/if}
            </span>
            <button type="button" class="btn btn-sm btn-outline" on:click|preventDefault={() => { setFrom('backup'); browseBackup() }}>Browse</button>
          </label>
          {#if from === 'backup' && backupError}<div class="error" role="alert">{backupError}</div>{/if}
        </fieldset>

        {#if replacesSave}
          <div class="import-note note-warning">
            <i class="note-icon">!</i>
            <span>This server's saved progress is replaced with the backup. A copy of the current save is kept in its Data folder.</span>
          </div>
        {/if}

        <div class="grid">
          <div class="form-group">
            <label class="field-label" for="ls-name">Profile name</label>
            <input id="ls-name" type="text" bind:value={profileName} disabled={busy}>
          </div>
          {#if needsAccount}
            <div class="form-group">
              <label class="field-label" for="ls-email">Email</label>
              <input id="ls-email" type="text" bind:value={email} disabled={busy || !!imported} placeholder="player1@local.host">
            </div>
            <div class="form-group">
              <label class="field-label" for="ls-player">Player name</label>
              <input id="ls-player" type="text" bind:value={playerName} disabled={busy || !!imported} placeholder="Your in-game name">
            </div>
            <div class="form-group">
              <label class="field-label" for="ls-pass">Password</label>
              <input id="ls-pass" type="password" bind:value={password} disabled={busy || !!imported} placeholder="Required">
            </div>
          {:else if from === 'new' && source === 'release' && !installedExe}
            <div class="form-group">
              <label class="field-label" for="ls-json-player">Player name</label>
              <input id="ls-json-player" type="text" bind:value={playerName} disabled={busy} placeholder="Player">
            </div>
          {/if}
        </div>

        {#if needsAccount}
          <label class="check-row">
            <input type="checkbox" bind:checked={makeAdmin} disabled={busy || !!imported}>
            <span class="check-label">Make it an admin account</span>
          </label>
          <div class="import-note">
            <i class="note-icon">i</i>
            <span>The email doesn't need to be real. Setup starts the server, and on the first run Windows may ask about the firewall. Playing on this PC works either way, but allow it if others on your network will join.</span>
          </div>
        {/if}
      {/if}

      <!-- Always here, so screen readers announce what appears in it. -->
      <div class="end" class:empty={!status && !error} bind:this={endEl}>
        <div class="progress" role="status">
          {#if status}
            <span class="spinner" aria-hidden="true"></span>
            <span>{status}{progress && progress.stage === 'downloading' && progress.pct > 0 ? ` ${progress.pct.toFixed(0)}%` : ''}</span>
          {/if}
        </div>
        {#if error}<div class="error" role="alert">{error}</div>{/if}
      </div>
    </div>

    <div class="modal-footer">
      {#if step === 2}
        <!-- Once the server is downloaded or set up, step 1's choices are already in use. -->
        <button type="button" class="btn btn-outline back" on:click={() => goTo(1)} disabled={busy || !!downloadedExe || !!installedExe}>Back</button>
      {/if}
      <button type="button" class="btn btn-outline" on:click={cancel} disabled={busy && !progress}>Cancel</button>
      {#if step === 1}
        <button type="button" class="btn btn-accent" on:click={next} disabled={!canNext}>Next</button>
      {:else}
        <button type="button" class="btn btn-accent" on:click={setUp} disabled={!canSubmit}>
          {busy ? 'Setting up...' : !installedExe && !downloadedExe && source === 'release' ? 'Download and set up' : 'Set up'}
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .modal { width: 540px; max-height: calc(100vh - 80px); }
  .modal-body {
    flex: 1 1 auto;
    min-height: 0;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow-y: auto;
  }
  /* A short window scrolls the body instead of squeezing its rows. Without this, rows with
     overflow: hidden (the hints) shrink to nothing. */
  .modal-body > * { flex-shrink: 0; }
  .done, .hint {
    font-size: 12px;
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .done { color: var(--text-1); }
  .error {
    font-size: 12px;
    color: var(--text-error);
    padding: 8px 10px;
    border: 1px solid color-mix(in srgb, var(--red) 40%, transparent);
    background: var(--red-dim);
    border-radius: var(--radius-sm);
    overflow-wrap: anywhere;
  }
  .group {
    border: 0;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-2);
    cursor: pointer;
  }
  .opt.selected { border-color: var(--accent); }
  .opt input { accent-color: var(--accent); margin: 0; }
  .opt-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .opt-name {
    font-family: var(--font-head);
    font-size: 13px;
    font-weight: 600;
    color: var(--text-0);
  }
  .opt-desc {
    font-size: 12px;
    color: var(--text-2);
    overflow-wrap: anywhere;
  }
  .form-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .form-group .field-label { margin-bottom: 0; }
  .with-btn {
    display: flex;
    gap: 8px;
  }
  .with-btn input { flex: 1; min-width: 0; }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }
  .grid > :only-child { grid-column: 1 / -1; }
  .step-no {
    margin-left: auto;
    font-size: 12px;
    color: var(--text-2);
  }
  .end { scroll-margin-bottom: 16px; }
  /* Takes back the body's gap while there is nothing to show. */
  .end.empty { margin-top: -14px; }
  .progress {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-1);
  }
  .back { margin-right: auto; }
</style>
