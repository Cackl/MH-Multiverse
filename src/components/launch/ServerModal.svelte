<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { open } from '@tauri-apps/plugin-dialog'
  import { appConfig, activeTab as appTab, serverRunning, serverStopping, stopServerNow, upsertServer, jsonPersistence, refreshPersistence, type Server } from '../../lib/store'
  import { syncAccount, validateEmail, validatePassword, validatePlayerName } from '../../lib/accountCommands'
  import { tip } from '../../lib/tooltip'
  import Dropdown from '../Dropdown.svelte'
  import BackupPicker from './BackupPicker.svelte'
  import { parsePastedHost } from '../../lib/pastedHost'
  import { patchPakError, withFirstPak, withSip, type JarvisStatus } from '../../lib/jarvis'

  export let server: Server | null = null
  export let initialTab: 'remote' | 'local' | null = null
  export let onClose: () => void

  const isEdit = server !== null

  // ── Manual tab fields ────────────────────────────────────────────────────

  let name = server?.name ?? ''
  let host = server?.host ?? ''
  let email = server?.email ?? ''
  let password = ''
  let showPassword = false
  let saving = false
  let error = ''
  // A new profile starts on Local once there is a server to run it on, otherwise on Remote.
  let isLocal  = server?.is_local  ?? (initialTab ? initialTab === 'local' : !!$appConfig.server_exe)
  let useHttps = server?.use_https ?? false

  // ── Pasting into Host: a URL or server link fills Host, Use HTTPS and an empty Name ──
  let pasteError = ''
  let versionNote = ''
  function applyPastedHost(text: string): boolean {
    const p = parsePastedHost(text)
    if (!p) return false
    host = p.host
    if (p.https !== undefined) useHttps = p.https
    if (p.name && !name.trim()) name = p.name
    pasteError = versionNote = ''
    if (p.version) {
      const match = $appConfig.linked.find(l => l.version === p.version)
      if (match) linkedId = match.id
      else versionNote = `This server uses client ${p.version}, which isn't linked in Settings.`
    }
    return true
  }
  function onHostPaste(e: ClipboardEvent) {
    if (applyPastedHost(e.clipboardData?.getData('text') ?? '')) e.preventDefault()
  }
  // The clipboard icon. Reads the clipboard only on click, then behaves like Ctrl+V into an empty field.
  async function pasteHost() {
    let text: string
    try { text = await invoke<string>('read_clipboard_text') } catch (e) { pasteError = String(e); return }
    if (applyPastedHost(text)) return
    if (!text.trim()) { pasteError = 'The clipboard has no text.'; return }
    host = text.trim()
    pasteError = ''
  }
  // A new profile plays on the version that is active while it's made. Empty follows the active version.
  let linkedId = server?.linked_id ?? $appConfig.active_linked_id
  let startServer = server?.start_server ?? true
  $: activeId = $appConfig.active_linked_id
  $: versionOptions = [{ value: '', label: 'Active version' }, ...$appConfig.linked.map(l => ({ value: l.id, label: l.name }))]
  // Account checks, commands and backups go to the active version's server.
  $: pairedName = (linkedId && linkedId !== activeId && $appConfig.linked.find(l => l.id === linkedId)?.name) || ''

  // Patch pak: remote profiles only, shown when Jarvis is installed in the client this profile plays on.
  let patchPak = server?.patch_paks?.[0] ?? ''
  let jarvisInstalled = false
  $: profileGameExe = (linkedId && $appConfig.linked.find(l => l.id === linkedId)?.game_exe) || $appConfig.game_exe
  $: invoke<JarvisStatus>('jarvis_status', { gameExe: profileGameExe })
    .then(s => { jarvisInstalled = s.kind === 'jarvis' }, () => { jarvisInstalled = false })

  // `account`: 'sync' makes the server account match first (Local, Account.db servers only),
  // 'overwrite' also sets the password on an existing account, 'skip' saves the profile as is.
  async function save(account: 'sync' | 'overwrite' | 'skip' = 'sync') {
    name = name.trim()
    host = host.trim()
    email = email.trim()
    password = password.trim()
    checkEmail()

    if (!name) { error = 'Name is required.'; return }
    if (!isLocal && !host) { error = 'Host is required for remote servers.'; return }
    patchPak = withSip(patchPak)
    if (!isLocal && patchPakError(patchPak)) { error = patchPakError(patchPak); return }
    if (!isEdit && !password) { error = 'Password is required for a new server.'; return }
    const dup = sameAccountAs(email, isLocal, host, linkedId, $appConfig.servers)
    if (dup) { error = sameAccountText(dup); return }

    saving = true
    error = ''
    acctError = ''
    acctMismatch = false
    acctTimedOut = false
    acctWarning = ''

    try {
      // Only while the field shows, so a profile can still be saved after Jarvis is removed.
      if (!isLocal && jarvisInstalled && patchPak) {
        await invoke('check_patch_pak', { gameExe: profileGameExe, name: patchPak })
      }
      // A blank password in edit mode keeps the saved one, so there is nothing to sync.
      if (canManageAccount && password && account !== 'skip') {
        acctMsg = 'Checking the account...'
        const r = await syncAccount(
          { email, playerName: playerName.trim(), password, makeAdmin, overwritePassword: ownAccount || account === 'overwrite' },
          { onStatus: m => { acctMsg = m } },
        )
        acctMsg = ''
        if (!r.ok) {
          acctError = r.error
          acctMismatch = !!r.mismatch
          acctTimedOut = !!r.timedOut
          return
        }
        // Shown only if the profile save below fails; otherwise the modal closes.
        if (r.created) acctMsg = 'The account was created on the server.'
        if (r.warning) acctWarning = r.warning
      }
      const entry: Server = {
        id: server?.id ?? crypto.randomUUID(),
        name,
        host: isLocal ? '' : host,
        email,
        is_local: isLocal,
        use_https: useHttps,
        linked_id: linkedId,
        start_server: isLocal && startServer,
        patch_paks: isLocal ? server?.patch_paks ?? [] : withFirstPak(server?.patch_paks, patchPak),
      }
      await upsertServer(entry, password)
      if (acctWarning) { acctMsg = ''; return }
      onClose()
    } catch (e) {
      error = String(e)
    } finally {
      saving = false
    }
  }

  // ── Tabs ─────────────────────────────────────────────────────────────────
  // Remote and Local are the same 'manual' form with isLocal switched, so the entered
  // fields carry across. From Backup imports into a new local profile when adding, and
  // restores into the existing account when editing a profile that was saved as local.

  type TabId = 'manual' | 'import' | 'restore'
  let activeTab: TabId = 'manual'

  // JSON storage has one built-in account and accepts any login, so a new local profile can
  // start filled in. Tracked so switching to Remote does not leave those values behind.
  const JSON_ACCOUNT_EMAIL = 'default@mhserveremu'
  const JSON_PLACEHOLDER_PASSWORD = 'local'
  let jsonPrefilled = false
  $: refreshPersistence($appConfig.server_exe)
  $: if (!isEdit && isLocal && $jsonPersistence && !jsonPrefilled) {
    jsonPrefilled = true
    if (!email) email = JSON_ACCOUNT_EMAIL
    checkEmail()
    if (!password) password = JSON_PLACEHOLDER_PASSWORD
  }

  function selectKind(local: boolean) {
    if (!local && jsonPrefilled) {
      if (email === JSON_ACCOUNT_EMAIL) email = ''
      if (password === JSON_PLACEHOLDER_PASSWORD) password = ''
      jsonPrefilled = false
      checkEmail()
    }
    isLocal = local
    activeTab = 'manual'
  }

  // Another Multiverse profile that logs into the same account: the same email on the same
  // version's local server, or on the same remote host.
  // A profile edited without changing its account is let through, so duplicates saved before
  // this check existed can still be renamed or edited.
  const lower = (s: string) => s.trim().toLowerCase()
  const onVersion = (id: string | undefined) => id || $appConfig.active_linked_id
  const sameAccount = (s: Server, e: string, local: boolean, h: string, l: string) =>
    s.is_local === local && (local ? onVersion(s.linked_id) === onVersion(l) : lower(s.host) === lower(h)) && lower(s.email) === lower(e)
  const sameAccountAs = (e: string, local: boolean, h: string, l: string, servers: Server[]) =>
    !e.trim() || (server && sameAccount(server, e, local, h, l)) ? null :
    servers.find(s => s.id !== server?.id && sameAccount(s, e, local, h, l)) ?? null
  const sameAccountText = (s: Server) =>
    `Your profile "${s.name}" already signs in with this email ${s.is_local ? 'on the local server' : 'on this host'}.`

  // ── Import tab types ─────────────────────────────────────────────────────

  interface ImportSummary {
    player_name: string
    email: string
    avatar_count: number
    team_up_count: number
    item_count: number
    controlled_entity_count: number
    user_level: number
    flags: number
  }

  interface AccountEntry {
    id: string
    player_name: string
    email: string
  }

  interface BackupFileEntry {
    path: string
    file_name: string
    player_name: string
    account_id_hex: string
    modified: string | null
  }

  // ── Import tab state ─────────────────────────────────────────────────────

  let downloadBackups: BackupFileEntry[] = []
  let loadingDownloads = false
  let downloadsLoaded = false

  let existingAccounts: AccountEntry[] = []

  let importFilePath = ''
  let importSummary: ImportSummary | null = null
  let importParseError = ''

  let importServerName = ''
  let importPlayerName = ''
  let importEmail = ''
  let importPassword = ''
  let showImportPassword = false

  let importSaving = false
  let importError = ''
  let importEmailError = ''
  let importNameError = ''

  // ── Restore tab state (Edit mode, local only) ────────────────────────────
  // Never touches Email/PlayerName/Password — see do_replace in accounts.rs.
  // Target account is resolved automatically from server.email; there is
  // no picker, since editing a profile already implies which account it is.

  let restoreFilePath = ''
  let restoreSummary: ImportSummary | null = null
  let restoreParseError = ''
  let restoreSaving = false
  let restoreError = ''

  // ── Derived ──────────────────────────────────────────────────────────────

  $: hasGameExe = !!$appConfig.game_exe
  $: hasServerExe = !!$appConfig.server_exe

  $: importConflictMsg = (() => {
    if (!importSummary) return ''
    const checkEmail = (importEmail.trim() || importSummary.email).toLowerCase()
    const checkName = (importPlayerName.trim() || importSummary.player_name).toLowerCase()
    if (existingAccounts.some(a => a.email.toLowerCase() === checkEmail)) {
      const profile = $appConfig.servers.find(s => s.is_local && onVersion(s.linked_id) === activeId && lower(s.email) === checkEmail)
      return profile
        ? `Email '${checkEmail}' is already on this server. To restore into it, edit your profile "${profile.name}" and use From Backup there.`
        : `Email '${checkEmail}' is already on this server. Change the email to add the backup as a new account.`
    }
    if (existingAccounts.some(a => a.player_name.toLowerCase() === checkName)) {
      return `Player name '${checkName}' is already in use.`
    }
    return ''
  })()

  // A blank Server Name uses the player name, as its placeholder shows.
  $: importDefaultName = importSummary ? ($jsonPersistence ? importSummary.player_name : importPlayerName.trim() || importSummary.player_name) : ''
  $: canImport =
    !!importSummary &&
    !$serverRunning &&
    hasServerExe &&
    ($jsonPersistence || (!!importPassword.trim() && !importConflictMsg && !accountsError))

  $: restoreTargetAccount = existingAccounts.find(
    a => a.email.toLowerCase() === (server?.email ?? '').toLowerCase()
  ) ?? null

  $: restoreMismatchMsg = (() => {
    if (!restoreSummary || !restoreTargetAccount) return ''
    const sameEmail = restoreSummary.email.toLowerCase() === restoreTargetAccount.email.toLowerCase()
    const sameName = restoreSummary.player_name.toLowerCase() === restoreTargetAccount.player_name.toLowerCase()
    if (sameEmail && sameName) return ''
    return `This backup is for ${restoreSummary.player_name} (${restoreSummary.email}) and this profile is for ${restoreTargetAccount.player_name} (${restoreTargetAccount.email}). Restoring keeps ${restoreTargetAccount.player_name}'s name, email and password.`
  })()

  $: canRestore =
    !!restoreSummary &&
    !$serverRunning &&
    hasServerExe &&
    ($jsonPersistence || !!restoreTargetAccount)

  // ── From Backup on JSON-storage servers ──────────────────────────────────
  // restore_json_account replaces the server's one save. Every local profile on this version signs
  // in to that single account, so Add only offers From Backup when there is no such profile yet.
  // With one, restoring is done from that profile's Edit.

  const JSON_RESTORE_WARNING = "Restoring replaces all of this server's saved progress with the backup and makes it an admin account. A copy of the current save is kept in the server's Data folder."
  $: localProfile = $appConfig.servers.find(s => s.is_local && onVersion(s.linked_id) === activeId) ?? null
  $: if (activeTab === 'import' && $jsonPersistence && localProfile) activeTab = 'manual'
  let restoreDone = ''

  async function runJsonRestore(path: string, profileName: string | null) {
    const copy = await invoke<string | null>('restore_json_account', { serverExe: $appConfig.server_exe, jsonPath: path })
    restoreDone = copy
      ? `Backup restored. The previous save was copied to Data/${copy}.`
      : 'Backup restored. There was no previous save to copy.'
    if (profileName) {
      const entry: Server = { id: crypto.randomUUID(), name: profileName, host: '', email: JSON_ACCOUNT_EMAIL, is_local: true, use_https: false, linked_id: activeId, start_server: true }
      await upsertServer(entry, JSON_PLACEHOLDER_PASSWORD)
    }
  }

  $: if (activeTab === 'restore' && !isLocal) activeTab = 'manual'

  // A first start creates Account.db, so look again once the server stops.
  $: if (downloadsLoaded && !$serverRunning) loadExistingAccounts()

  // ── Tab switching ────────────────────────────────────────────────────────

  async function selectTab(tab: TabId) {
    activeTab = tab
    if ((tab === 'import' || tab === 'restore') && !downloadsLoaded) {
      downloadsLoaded = true
      await Promise.all([loadDownloadBackups(), loadExistingAccounts()])
    }
  }

  // ── Download folder scanning ─────────────────────────────────────────────

  let downloadScanError = ''

  async function loadDownloadBackups() {
    if (!hasGameExe) { downloadBackups = []; downloadScanError = ''; return }
    loadingDownloads = true
    downloadScanError = ''
    try {
      downloadBackups = await invoke<BackupFileEntry[]>('scan_download_backups', {
        gameExe: $appConfig.game_exe,
      })
    } catch (e) {
      downloadBackups = []
      downloadScanError = String(e)
    } finally {
      loadingDownloads = false
    }
  }

  // Shown on From Backup for Account.db servers, such as before the server's first start.
  let accountsError = ''

  async function loadExistingAccounts() {
    if (!hasServerExe) { existingAccounts = []; return }
    try {
      existingAccounts = await invoke<AccountEntry[]>('list_accounts_for_import', {
        serverExe: $appConfig.server_exe,
      })
      accountsError = ''
    } catch (e) {
      existingAccounts = []
      accountsError = String(e)
    }
  }

  // ── File selection ───────────────────────────────────────────────────────

  async function pickImportFile() {
    const selected = await open({
      multiple: false,
      filters: [{ name: 'JSON Account Export', extensions: ['json'] }],
    })
    if (typeof selected === 'string') await loadImportFile(selected)
  }

  async function loadImportFile(path: string) {
    importParseError = ''
    importEmailError = ''
    importNameError = ''
    importError = ''
    try {
      const result = await invoke<ImportSummary>('parse_import_json', { jsonPath: path, serverExe: $appConfig.server_exe })
      importFilePath = path
      importSummary = result
      importServerName = ''
      importPlayerName = result.player_name
      importEmail = result.email
      importPassword = ''
      if (existingAccounts.length === 0) await loadExistingAccounts()
    } catch (e) {
      importSummary = null
      importParseError = String(e)
    }
  }

  // ── Import + create profile ──────────────────────────────────────────────

  async function runImport() {
    if (!canImport || !importSummary) return
    importEmailError = ''
    importNameError = ''
    importError = ''
    importSaving = true

    const finalEmail = importEmail.trim() || importSummary.email

    try {
      if ($jsonPersistence) {
        await runJsonRestore(importFilePath, importServerName.trim() || importDefaultName)
        return
      }
      // The server's own rules for a new account, as console create checks them.
      const finalName = importPlayerName.trim() || importSummary.player_name
      importEmailError = validateEmail(finalEmail)
      importNameError = validatePlayerName(finalName)
      importError = validatePassword(importPassword.trim())
      if (!importNameError) {
        const blocked = await invoke<string[]>('blocked_player_names', { serverExe: $appConfig.server_exe }).catch((): string[] => [])
        if (blocked.includes(finalName.toLowerCase())) importNameError = "That player name isn't allowed on this server."
      }
      if (importEmailError || importNameError || importError) return
      await invoke('import_account', {
        serverExe: $appConfig.server_exe,
        jsonPath: importFilePath,
        mode: 'add',
        targetId: null,
        overrides: {
          email: importEmail.trim() || null,
          player_name: importPlayerName.trim() || null,
          new_password: importPassword.trim(),
        },
      })

      const entry: Server = {
        id: crypto.randomUUID(),
        name: importServerName.trim() || importDefaultName,
        host: '',
        email: finalEmail,
        is_local: true,
        use_https: false,
        linked_id: activeId,
        start_server: true,
      }
      // The account is in by now, so a retry would only hit EMAIL_CONFLICT.
      try {
        await upsertServer(entry, importPassword.trim())
      } catch (e) {
        importError = `Account imported. Profile not saved: ${e}`
        return
      }
      onClose()
    } catch (e) {
      const msg = String(e)
      if (msg.startsWith('EMAIL_CONFLICT:')) {
        importEmailError = msg.slice('EMAIL_CONFLICT:'.length)
      } else if (msg.startsWith('NAME_CONFLICT:')) {
        importNameError = msg.slice('NAME_CONFLICT:'.length)
      } else {
        importError = msg
      }
    } finally {
      importSaving = false
    }
  }

  // ── Restore: file selection ──────────────────────────────────────────────

  async function pickRestoreFile() {
    const selected = await open({
      multiple: false,
      filters: [{ name: 'JSON Account Export', extensions: ['json'] }],
    })
    if (typeof selected === 'string') await loadRestoreFile(selected)
  }

  async function loadRestoreFile(path: string) {
    restoreParseError = ''
    restoreError = ''
    try {
      const result = await invoke<ImportSummary>('parse_import_json', { jsonPath: path, serverExe: $appConfig.server_exe })
      restoreFilePath = path
      restoreSummary = result
    } catch (e) {
      restoreSummary = null
      restoreParseError = String(e)
    }
  }

  // ── Restore: run ─────────────────────────────────────────────────────────

  async function runRestore() {
    if (!canRestore) return
    restoreError = ''
    restoreSaving = true
    try {
      if ($jsonPersistence) {
        await runJsonRestore(restoreFilePath, null)
        return
      }
      if (!restoreTargetAccount) return
      const copy = await invoke<string>('import_account', {
        serverExe: $appConfig.server_exe,
        jsonPath: restoreFilePath,
        mode: 'replace',
        targetId: restoreTargetAccount.id,
        overrides: null,
      })
      restoreDone = `Backup restored. The previous account database was copied to Data/${copy}.`
    } catch (e) {
      restoreError = String(e)
    } finally {
      restoreSaving = false
    }
  }

  $: busy = saving || importSaving || restoreSaving

  // ── Server account (Local, Account.db servers only) ───────────────────
  // Saving keeps the server account in step with the profile, see save().
  let playerName = ''
  let makeAdmin = true
  let acctMsg = ''
  let acctError = ''
  let acctMismatch = false
  let acctTimedOut = false
  let acctWarning = ''
  $: canManageAccount = isLocal && hasServerExe && !$jsonPersistence && !pairedName
  $: if (canManageAccount) loadExistingAccounts()
  // Empty until the server's first start creates Account.db, so a fresh install asks for a player name.
  // The email is checked after a pause in typing, on leaving the field and on save, not per
  // keystroke: every partial email is "not on the server", which would flash the extra fields.
  let checkedEmail = email.trim()
  let emailTimer: ReturnType<typeof setTimeout> | undefined
  function checkEmail() {
    clearTimeout(emailTimer)
    checkedEmail = email.trim()
  }
  function checkEmailSoon() {
    clearTimeout(emailTimer)
    emailTimer = setTimeout(checkEmail, 600)
  }
  $: sameAccountProfile = sameAccountAs(checkedEmail, isLocal, host, linkedId, $appConfig.servers)
  $: knownAccount = existingAccounts.find(a => a.email.toLowerCase() === checkedEmail.toLowerCase()) ?? null
  $: newAccount = canManageAccount && !!checkedEmail && !knownAccount && (!isEdit || !!password.trim())
  // Editing a profile's own password changes it on the server; pointing a profile at some
  // other existing account never resets that account's password without asking.
  $: ownAccount = isEdit && lower(email) === lower(server?.email ?? '')
  // Says up front whether saving writes to MHServerEmu, since the modal just closes afterwards.
  $: serverEffect = !canManageAccount || !knownAccount ? '' : `Existing account: ${knownAccount.player_name}. ` + (
    ownAccount && password.trim() ? "If this password differs from the server's, saving changes it there too."
    : isEdit ? 'Saving changes this profile only. Nothing on the server changes.'
    : 'Saving adds a Multiverse profile only. Nothing on the server changes.')
  $: saveLabel = saving ? 'Saving...' : newAccount ? 'Create Account & Save' : isEdit ? 'Save Changes' : 'Add Server'

  function openConsole() {
    onClose()
    appTab.set('server')
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && !busy) onClose()
  }

  function submit() {
    if (restoreDone) {
      onClose()
    } else if (activeTab === 'manual') {
      if (acctWarning) onClose()
      else save()
    } else if (activeTab === 'import') {
      runImport()
    } else if (activeTab === 'restore') {
      runRestore()
    }
  }
</script>

<svelte:window on:keydown={onKeydown} />

<div class="modal-backdrop" role="dialog" aria-modal="true">
  <div class="modal">

    <div class="modal-header">
      <div class="modal-title">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <rect x="2" y="3" width="20" height="18" rx="2"/>
          <line x1="2" y1="9" x2="22" y2="9"/>
          <circle cx="7" cy="6" r="1" fill="currentColor" stroke="none"/>
          <circle cx="11" cy="6" r="1" fill="currentColor" stroke="none"/>
        </svg>
        <span class="modal-display-name">{isEdit ? 'Edit Server' : 'Add Server'}</span>
      </div>
      <button class="close-btn" aria-label="Close" on:click={onClose} disabled={busy}>
        <svg viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.5">
          <line x1="3.5" y1="3.5" x2="10.5" y2="10.5"/>
          <line x1="10.5" y1="3.5" x2="3.5" y2="10.5"/>
        </svg>
      </button>
    </div>

    <div class="tab-bar">
      <button
        type="button"
        class="tab-btn"
        class:active={activeTab === 'manual' && !isLocal}
        on:click={() => selectKind(false)}
      >
        Remote
      </button>
      <button
        type="button"
        class="tab-btn"
        class:active={activeTab === 'manual' && isLocal}
        on:click={() => selectKind(true)}
      >
        Local
      </button>
      {#if !isEdit && !($jsonPersistence && localProfile)}
        <button
          type="button"
          class="tab-btn"
          class:active={activeTab === 'import'}
          on:click={() => selectTab('import')}
        >
          From Backup
        </button>
      {:else if server?.is_local && !pairedName}
        <button
          type="button"
          class="tab-btn"
          class:active={activeTab === 'restore'}
          on:click={() => { isLocal = true; selectTab('restore') }}
        >
          From Backup
        </button>
      {/if}
    </div>

    <div class="modal-body">

      {#if restoreDone}
        <div class="import-note" role="status">
          <i class="note-icon">i</i>
          {restoreDone}
        </div>
        {#if importError}
          <div class="error">The backup was restored, but the profile could not be saved: {importError}</div>
        {/if}

      {:else if activeTab === 'manual'}
        <div class="form-group">
          <label class="field-label" for="modal-name">Name</label>
          <input id="modal-name" type="text" bind:value={name} placeholder={isLocal ? 'Local Server' : 'Server name'}>
        </div>

        {#if !isLocal}
          <div class="form-group">
            <div class="label-row">
              <label class="field-label" for="modal-host">Host / IP</label>
              <button
                class="info-btn"
                type="button"
                use:tip={'Hostname or IP address. Include a port as hostname:port if not on standard 80/443. Pasting a website URL or server link fills in the host and Use HTTPS.'}
                tabindex="-1"
              >?</button>
            </div>
            <div class="icon-field">
              <input id="modal-host" type="text" bind:value={host} on:paste={onHostPaste} placeholder="e.g. 192.168.xxx, mhphoenix.net, &lt;hostname&gt;:&lt;port&gt;">
              <button type="button" class="field-icon" aria-label="Paste from clipboard" use:tip={'Paste from clipboard'} on:click={pasteHost}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="8" y="2" width="8" height="4" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/></svg>
              </button>
            </div>
            {#if pasteError}<div class="error" role="alert">{pasteError}</div>{/if}
            {#if versionNote}<div class="hint-block" role="status">{versionNote}</div>{/if}
          </div>
          <label class="check-row">
            <input type="checkbox" bind:checked={useHttps}>
            <span class="check-label">Use HTTPS</span>
            <button
              class="info-btn"
              type="button"
              use:tip={'Use HTTPS for the dashboard link. Requires SSL on the remote server.'}
              tabindex="-1"
            >?</button>
          </label>
        {/if}

        {#if $appConfig.linked.length > 1}
          <div class="form-group">
            <div class="label-row">
              <label class="field-label" for="modal-version">Version</label>
              <button
                class="info-btn"
                type="button"
                use:tip={'Launch switches to this version first. Active version follows the title bar.'}
                tabindex="-1"
              >?</button>
            </div>
            <Dropdown id="modal-version" label="Version" value={linkedId} options={versionOptions} onChange={v => linkedId = v} --dd-width="100%" />
          </div>
        {/if}
        {#if !isLocal && jarvisInstalled}
          <div class="form-group">
            <div class="label-row">
              <label class="field-label" for="modal-patch-pak">Patch pak</label>
              <button
                class="info-btn"
                type="button"
                use:tip={"A .sip file in the client's Data/Game folder, for servers that ask for one. Jarvis loads it over the game's own data. Leave empty for none."}
                tabindex="-1"
              >?</button>
            </div>
            <input id="modal-patch-pak" type="text" bind:value={patchPak} placeholder="e.g. server.sip" spellcheck="false">
          </div>
        {/if}
        {#if isLocal && hasServerExe}
          <label class="check-row">
            <input type="checkbox" bind:checked={startServer}>
            <span class="check-label">Start the server on Launch</span>
            <button
              class="info-btn"
              type="button"
              use:tip={"When the server isn't running, Launch starts it and waits until it is ready before opening the game."}
              tabindex="-1"
            >?</button>
          </label>
        {/if}
        {#if isLocal && pairedName}
          <div class="hint-block">Switch to {pairedName} to check this account on its server.</div>
        {/if}

        {#if !isEdit && isLocal && $jsonPersistence}
          <div class="import-note">
            <i class="note-icon">i</i>
            This server stores data in a JSON file with one built-in account, and any email and password logs in. Set the player name in the Config tab.
            {#if localProfile && !sameAccountProfile}To restore a backup, edit your profile "{localProfile.name}".{/if}
          </div>
        {/if}

        <div class="form-group">
          <label class="field-label" for="modal-email">Email</label>
          <input id="modal-email" type="text" bind:value={email} on:input={checkEmailSoon} on:blur={checkEmail} placeholder="player1@local.host">
          {#if sameAccountProfile}
            <div class="hint-block">{sameAccountText(sameAccountProfile)}</div>
          {:else if serverEffect}
            <div class="hint-block">{serverEffect}</div>
          {/if}
        </div>

        {#if newAccount}
          <div class="form-group">
            <label class="field-label" for="modal-player-name">Player name</label>
            <input id="modal-player-name" type="text" bind:value={playerName} placeholder="Your in-game name">
          </div>
        {/if}

        <div class="form-group">
          <label class="field-label" for="modal-password">
            Password
            {#if isEdit}<span class="hint">(leave blank to keep existing)</span>{/if}
          </label>
          <div class="icon-field">
            <input id="modal-password" type={showPassword ? 'text' : 'password'} bind:value={password} placeholder={isEdit ? '............' : 'Required'}>
            {#if password}
              <button type="button" class="field-icon" aria-pressed={showPassword} aria-label={showPassword ? 'Hide password' : 'Show password'}
                use:tip={showPassword ? 'Hide password' : 'Show password'} on:click={() => (showPassword = !showPassword)}>
                {#if showPassword}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19m-6.72-1.07a3 3 0 1 1-4.24-4.24"/><line x1="1" y1="1" x2="23" y2="23"/></svg>{:else}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/><circle cx="12" cy="12" r="3"/></svg>{/if}
              </button>
            {/if}
          </div>
        </div>

        {#if newAccount}
          <label class="check-row">
            <input type="checkbox" bind:checked={makeAdmin}>
            <span class="check-label">Make it an admin account</span>
            <button
              class="info-btn"
              type="button"
              use:tip={'Admins can use server commands in game. Fine for a server only you play on.'}
              tabindex="-1"
            >?</button>
          </label>
          <div class="hint-block">Saving creates this account on your server, starting the server if it isn't running.</div>
        {/if}

        {#if acctMsg}
          <div class="account-status" role="status">
            {#if saving}<span class="spinner" aria-hidden="true"></span>{/if}{acctMsg}
          </div>
        {/if}
        {#if acctWarning}<div class="warning-notice">{acctWarning} The profile was saved.</div>{/if}
        {#if acctError}
          <div class="error">
            {acctError}
            {#if acctMismatch}<button type="button" class="link-btn" on:click={() => save('overwrite')}>Set this password on the server</button>{/if}
            {#if acctTimedOut}<button type="button" class="link-btn" on:click={openConsole}>Open Server console</button>{/if}
            <button type="button" class="link-btn" on:click={() => save('skip')}>Save profile anyway</button>
          </div>
        {/if}

        {#if error}
          <div class="error">{error}</div>
        {/if}

      {:else if activeTab === 'import'}
        <!-- ── Import tab ── -->

        <div class="import-note">
          <i class="note-icon">i</i>
          {#if !$jsonPersistence}
            Creates a local server profile from an account export file.
          {:else}
            Restores into the server's built-in account and adds a local profile for it.
          {/if}
        </div>

        {#if $jsonPersistence}
          <div class="import-note note-warning">
            <i class="note-icon">!</i>
            {JSON_RESTORE_WARNING}
          </div>
        {:else if accountsError}
          <div class="warning-notice">{accountsError}</div>
        {/if}

        <BackupPicker
          backups={downloadBackups} {hasGameExe} loading={loadingDownloads} scanError={downloadScanError}
          path={importFilePath} parseError={importParseError} summary={importSummary}
          onPick={loadImportFile} onUpload={pickImportFile}
        />

        {#if importSummary}
          <div class="form-group">
            <label class="field-label" for="modal-import-server-name">Server Name</label>
            <input id="modal-import-server-name" type="text" bind:value={importServerName} placeholder={importDefaultName}>
          </div>

          {#if $jsonPersistence}
          <div class="hint-block">The player name becomes {importSummary.player_name} ([JsonDBManager] PlayerName in Config).</div>
          {:else}
          <div class="form-group">
            <label class="field-label" for="modal-import-player-name">Player Name</label>
            <input
              id="modal-import-player-name"
              type="text"
              bind:value={importPlayerName}
              class:field-error={!!importNameError}
              on:input={() => (importNameError = '')}
            >
            {#if importNameError}<span class="field-error-msg">{importNameError}</span>{/if}
          </div>

          <div class="form-group">
            <label class="field-label" for="modal-import-email">Email</label>
            <input
              id="modal-import-email"
              type="text"
              bind:value={importEmail}
              class:field-error={!!importEmailError}
              on:input={() => (importEmailError = '')}
            >
            {#if importEmailError}<span class="field-error-msg">{importEmailError}</span>{/if}
          </div>

          <div class="form-group">
            <label class="field-label" for="modal-import-password">Password</label>
            <div class="icon-field">
              <input id="modal-import-password" type={showImportPassword ? 'text' : 'password'} bind:value={importPassword} placeholder="Required">
              {#if importPassword}
                <button type="button" class="field-icon" aria-pressed={showImportPassword} aria-label={showImportPassword ? 'Hide password' : 'Show password'}
                  use:tip={showImportPassword ? 'Hide password' : 'Show password'} on:click={() => (showImportPassword = !showImportPassword)}>
                  {#if showImportPassword}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19m-6.72-1.07a3 3 0 1 1-4.24-4.24"/><line x1="1" y1="1" x2="23" y2="23"/></svg>{:else}<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/><circle cx="12" cy="12" r="3"/></svg>{/if}
                </button>
              {/if}
            </div>
          </div>
          {/if}

          {#if importConflictMsg}
            <div class="error">{importConflictMsg}</div>
          {/if}

          {#if $serverRunning}
            <div class="warning-notice">
              Stop the server before importing.
              <button type="button" class="link-btn" on:click={stopServerNow} disabled={$serverStopping}>{$serverStopping ? 'Stopping...' : 'Stop Server'}</button>
            </div>
          {/if}

          {#if importError}
            <div class="error">{importError}</div>
          {/if}
        {/if}

      {:else if activeTab === 'restore'}
        <!-- ── Restore tab ── -->

        <div class="import-note note-warning">
          <i class="note-icon">!</i>
          {$jsonPersistence ? JSON_RESTORE_WARNING : "Restoring overwrites this account's current heroes, items and progress. A copy of the account database is kept in the server's Data folder."}
        </div>

        {#if !restoreTargetAccount && !$jsonPersistence}
          <div class="hint-block">{accountsError || `No account in Account.db matches ${server?.email ?? "this profile's email"}.`}</div>
        {:else}
          <BackupPicker
            backups={downloadBackups} {hasGameExe} loading={loadingDownloads} scanError={downloadScanError}
            path={restoreFilePath} parseError={restoreParseError} summary={restoreSummary}
            onPick={loadRestoreFile} onUpload={pickRestoreFile}
          />

          {#if restoreSummary}
            {#if $jsonPersistence}
              <div class="hint-block">The player name becomes {restoreSummary.player_name} ([JsonDBManager] PlayerName in Config).</div>
            {/if}

            {#if restoreMismatchMsg}
              <div class="warning-notice">{restoreMismatchMsg}</div>
            {/if}

            {#if $serverRunning}
              <div class="warning-notice">
                Stop the server before restoring.
                <button type="button" class="link-btn" on:click={stopServerNow} disabled={$serverStopping}>{$serverStopping ? 'Stopping...' : 'Stop Server'}</button>
              </div>
            {/if}

            {#if restoreError}
              <div class="error">{restoreError}</div>
            {/if}
          {/if}
        {/if}
      {/if}
    </div>

    <div class="modal-footer">
      <button
        type="button"
        class="btn btn-outline"
        on:click={onClose}
        disabled={busy}
      >Cancel</button>
      {#if restoreDone}
        <button type="button" class="btn btn-accent" on:click={submit}>Done</button>
      {:else if activeTab === 'manual'}
        <button type="button" class="btn btn-accent" on:click={submit} disabled={saving}>
          {acctWarning ? 'Done' : saveLabel}
        </button>
      {:else if activeTab === 'import'}
        <button type="button" class="btn btn-accent" on:click={submit} disabled={!canImport || importSaving}>
          {importSaving ? ($jsonPersistence ? 'Restoring...' : 'Importing...') : $jsonPersistence ? 'Restore Backup' : 'Add Account'}
        </button>
      {:else if activeTab === 'restore'}
        <button type="button" class="btn btn-accent" on:click={submit} disabled={!canRestore || restoreSaving}>
          {restoreSaving ? 'Restoring...' : restoreMismatchMsg ? 'Restore Anyway' : 'Restore Backup'}
        </button>
      {/if}
    </div>

  </div>
</div>

<style>
  .modal {
    width: 500px;
    max-height: 85vh;
  }

  /* ── Tabs ── */
  .tab-bar {
    display: flex;
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .tab-btn {
    flex: 1;
    background: transparent;
    border: none;
    border-bottom: 2px solid transparent;
    border-radius: 0;
    padding: 10px;
    font-family: var(--font-head);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-3);
    cursor: pointer;
    transition: color 0.12s, border-color 0.12s;
  }
  .tab-btn:hover { color: var(--text-1); }
  .tab-btn.active {
    color: var(--accent-bright);
    border-bottom-color: var(--accent);
  }

  .modal-body {
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    overflow-y: auto;
    min-height: 0;
  }

  .form-group {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .label-row {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .label-row .field-label {
    margin-bottom: 0;
  }

  .icon-field { position: relative; }
  .icon-field input { padding-right: 32px; }
  .field-icon {
    position: absolute; right: 1px; top: 1px; bottom: 1px; width: 30px;
    display: flex; align-items: center; justify-content: center;
    background: none; border: none; color: var(--text-3); cursor: pointer;
  }
  .field-icon:hover, .field-icon[aria-pressed="true"] { color: var(--text-1); }
  .field-icon:focus-visible { outline: 1px solid var(--accent-dim); }
  .field-icon svg { width: 14px; height: 14px; }

  .hint {
    font-family: var(--font-body);
    font-size: var(--fs-min);
    color: var(--text-3);
    text-transform: none;
    letter-spacing: 0;
    margin-left: 6px;
  }

  .error {
    font-size: 12px;
    color: var(--text-error);
    padding: 8px 10px;
    border: 1px solid color-mix(in srgb, var(--red) 40%, transparent);
    background: var(--red-dim);
    border-radius: var(--radius-sm);
  }

  .account-status {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--text-2);
  }
  .spinner {
    width: 12px;
    height: 12px;
    flex-shrink: 0;
    border: 2px solid var(--border-lit);
    border-top-color: var(--text-1);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) {
    .spinner { animation-duration: 3s; }
  }
  .link-btn {
    margin-left: 6px;
    padding: 0;
    background: none;
    border: none;
    color: inherit;
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }

  .field-error {
    border-color: color-mix(in srgb, var(--red) 60%, transparent);
  }

  .field-error-msg {
    font-size: 11px;
    color: var(--text-error);
  }


  /* ── Checkbox rows ── */
  .check-row {
    display: flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    user-select: none;
  }
  .check-row input[type="checkbox"] {
    width: 12px;
    height: 12px;
    cursor: pointer;
    accent-color: var(--accent);
    flex-shrink: 0;
  }
  .check-label {
    font-family: var(--font-head);
    font-size: var(--fs-min);
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--text-1);
  }

  /* ── Info button ── */
  .info-btn { width: 12px; height: 12px; }

  /* ── Import tab ── */
  .import-note {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: var(--bg-3);
    border-radius: var(--radius-sm);
    font-size: 12px;
    color: var(--text-2);
  }
  .import-note.note-warning {
    background: var(--amber-dim);
    color: var(--amber-bright);
  }
  .import-note.note-warning .note-icon {
    border-color: color-mix(in srgb, var(--amber) 40%, transparent);
    color: var(--amber-bright);
  }
  .note-icon {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
    border-radius: 50%;
    border: 1px solid var(--border-lit);
    display: flex;
    align-items: center;
    justify-content: center;
    font-style: normal;
    font-size: var(--fs-min);
    color: var(--text-3);
  }

  .hint-block {
    font-size: 12px;
    color: var(--text-3);
    padding: 6px 0;
  }

  .warning-notice {
    padding: 8px 12px;
    background: var(--amber-dim);
    border: 1px solid color-mix(in srgb, var(--amber) 30%, transparent);
    border-radius: var(--radius-sm);
    font-size: 12px;
    color: var(--amber-bright);
  }
</style>