<script lang="ts">
  // Set up a local server for the active game install: MHServerEmu (on a click, the GitHub release or
  // a nightly from nightly.link, or an exe the player has), the game data copied from the game, and a
  // local profile.
  import { onDestroy } from 'svelte'
  import { invoke } from '@tauri-apps/api/core'
  import { listen } from '@tauri-apps/api/event'
  import { open } from '@tauri-apps/plugin-dialog'
  import { appConfig, setServerExe, upsertServer, refreshPersistence, type Server, type UpdateProgress } from '../../lib/store'
  import { syncAccount, validateNewAccount } from '../../lib/accountCommands'
  import { pickExe } from '../../lib/browseExe'
  import { tip } from '../../lib/tooltip'

  export let onClose: () => void

  // JSON storage has one built-in account that accepts any login, as in Add server.
  const JSON_ACCOUNT_EMAIL = 'default@mhserveremu'
  const JSON_PLACEHOLDER_PASSWORD = 'local'

  const install = $appConfig.linked.find(l => l.id === $appConfig.active_linked_id) ?? null
  const gameExe = $appConfig.game_exe
  let version = install?.version ?? ''

  // MHServerEmu releases are built for 1.52 only (checked on 1.0.3). Other builds get nightlies.
  // install_server checks the build again after the download.
  const RELEASE_BUILD = '1.52'
  let source: 'release' | 'nightly' | 'pick' = 'nightly'
  let dir = ''
  let pickedExe = ''
  let pickedJson = false
  let profileName = version ? `Local ${version}` : 'Local'
  let email = ''
  let playerName = ''
  let password = ''
  let makeAdmin = true

  type Nightly = { build_date: string, size: number | null }
  let nightly: Nightly | null = null
  let nightlyError = ''
  let checking = false

  type Release = { tag: string, size: number, html_url: string }
  let release: Release | null = null
  let releaseError = ''
  let checkingRelease = false

  let busy = false
  let status = ''
  let error = ''
  // Kept after the server is in place, so a retry after an account error doesn't download again.
  let installedExe = ''

  async function init() {
    if (!version && gameExe) version = await invoke<string | null>('detect_client_version', { gameExe }).catch(() => null) ?? ''
    if (!version) return
    if (profileName === 'Local') profileName = `Local ${version}`
    dir = await invoke<string | null>('suggest_server_dir', { gameExe, version }).catch(() => null) ?? ''
    if (version === RELEASE_BUILD) {
      source = 'release'
      checkRelease()
    }
    checkNightly()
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

  // Only asks nightly.link whether a build exists and its size. Nothing downloads until Set up.
  async function checkNightly() {
    checking = true
    nightlyError = ''
    try {
      nightly = await invoke<Nightly | null>('check_server_nightly', { version })
      if (!nightly) nightlyError = 'No nightly build is available yet. Try again later.'
    } catch (e) {
      nightlyError = String(e)
    }
    checking = false
  }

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

  // A fresh nightly stores accounts in Account.db, so it needs one made for the player.
  $: needsAccount = !(source === 'pick' && pickedExe && pickedJson)
  $: canSubmit = !busy && !!version && !!gameExe && !!profileName.trim()
    && (installedExe || (source === 'pick' ? !!pickedExe : !!dir.trim() && (source === 'release' ? !!release : !!nightly)))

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
    }
    busy = true
    try {
      if (!installedExe) {
        let exe = pickedExe
        if (source !== 'pick') {
          status = 'Downloading MHServerEmu...'
          unlisten = await listen<UpdateProgress>('update-progress', e => { progress = e.payload })
          try {
            const releaseTag = source === 'release' ? release?.tag : null
            exe = await invoke<string>('install_server', { version, dir: dir.trim(), releaseTag })
          } finally {
            unlisten?.()
            unlisten = null
            progress = null
          }
        } else {
          const serverVersion = await invoke<string | null>('detect_server_version', { serverExe: exe }).catch(() => null)
          if (serverVersion && serverVersion !== version) throw `That MHServerEmu is for ${serverVersion}, and this game is ${version}.`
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
      if (!json) {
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
      <button class="close-btn" aria-label="Close" on:click={onClose} disabled={busy}>
        <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5"><line x1="3.5" y1="3.5" x2="10.5" y2="10.5"/><line x1="10.5" y1="3.5" x2="3.5" y2="10.5"/></svg>
      </button>
    </div>

    <div class="modal-body">
      {#if !gameExe}
        <div class="error">Set the game in Get Started first.</div>
      {:else if !version}
        <div class="error">Couldn't tell which build this game is. Set its version in Settings > Game installs.</div>
      {:else}
        {#if installedExe}
          <div class="done" use:tip={installedExe}>MHServerEmu is set up in {installedExe}</div>
        {:else}
          <fieldset class="group" disabled={busy}>
            <legend class="field-label">MHServerEmu</legend>
            {#if version === RELEASE_BUILD}
              <label class="opt" class:selected={source === 'release'}>
                <input type="radio" bind:group={source} value="release">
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
            {/if}
            <label class="opt" class:selected={source === 'nightly'}>
              <input type="radio" bind:group={source} value="nightly">
              <span class="opt-text">
                <span class="opt-name">Download the latest nightly for {version}</span>
                <span class="opt-desc">
                  {#if checking}Checking nightly.link
                  {:else if nightly}The {nightly.build_date} build from nightly.link{nightly.size ? ` (${mb(nightly.size)})` : ''}
                  {:else}{nightlyError}{/if}
                </span>
              </span>
              {#if nightlyError && !checking}<button type="button" class="btn btn-sm btn-outline" on:click|preventDefault={checkNightly}>Check again</button>{/if}
            </label>
            <label class="opt" class:selected={source === 'pick'}>
              <input type="radio" bind:group={source} value="pick">
              <span class="opt-text">
                <span class="opt-name">Select existing MHServerEmu</span>
                {#if pickedExe}<span class="opt-desc" use:tip={pickedExe}>{pickedExe}</span>{/if}
              </span>
              <button type="button" class="btn btn-sm btn-outline" on:click|preventDefault={() => { source = 'pick'; browseExe() }}>Browse</button>
            </label>
          </fieldset>

          {#if source !== 'pick'}
            <div class="form-group">
              <label class="field-label" for="ls-dir">Install to</label>
              <div class="with-btn">
                <input id="ls-dir" type="text" bind:value={dir} disabled={busy} placeholder="An empty or new folder">
                <button type="button" class="btn btn-sm btn-outline" on:click={browseDir} disabled={busy}>Browse</button>
              </div>
            </div>
          {/if}
        {/if}

        <div class="form-group">
          <label class="field-label" for="ls-name">Profile name</label>
          <input id="ls-name" type="text" bind:value={profileName} disabled={busy}>
        </div>

        {#if needsAccount}
          <div class="grid">
            <div class="form-group">
              <label class="field-label" for="ls-email">Email</label>
              <input id="ls-email" type="text" bind:value={email} disabled={busy}>
            </div>
            <div class="form-group">
              <label class="field-label" for="ls-player">Player name</label>
              <input id="ls-player" type="text" bind:value={playerName} disabled={busy}>
            </div>
            <div class="form-group">
              <label class="field-label" for="ls-pass">Password</label>
              <input id="ls-pass" type="password" bind:value={password} disabled={busy}>
            </div>
            <label class="check-row">
              <input type="checkbox" bind:checked={makeAdmin} disabled={busy}>
              <span class="check-label">Make it an admin account</span>
            </label>
          </div>
        {/if}

        {#if status}
          <div class="status" role="status">
            {status}{#if progress && progress.stage === 'downloading' && progress.pct > 0} {progress.pct.toFixed(0)}%{/if}
          </div>
        {/if}
        {#if error}<div class="error" role="alert">{error}</div>{/if}
      {/if}
    </div>

    <div class="modal-footer">
      <button type="button" class="btn btn-outline" on:click={cancel} disabled={busy && !progress}>Cancel</button>
      <button type="button" class="btn btn-accent" on:click={setUp} disabled={!canSubmit}>
        {busy ? 'Setting up...' : !installedExe && source !== 'pick' ? 'Download and set up' : 'Set up'}
      </button>
    </div>
  </div>
</div>

<style>
  .modal { width: 540px; max-height: calc(100vh - 80px); }
  .modal-body {
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow-y: auto;
  }
  .done, .status {
    font-size: 12px;
    color: var(--text-2);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .done { color: var(--text-1); }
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
  .with-btn {
    display: flex;
    gap: 8px;
  }
  .with-btn input { flex: 1; min-width: 0; }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
    align-items: end;
  }
  .check-row { padding-bottom: 8px; }
</style>
