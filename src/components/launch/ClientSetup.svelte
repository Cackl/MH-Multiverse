<script context="module" lang="ts">
  import type { JarvisStatus as Status } from '../../lib/jarvis'
  // The last read per game exe. The card is rebuilt on every server switch, so this keeps its rows
  // from popping in again while they are read once more.
  const lastRead = new Map<string, { jarvis: Status | null, client: string | null, paks: string[] }>()
</script>

<script lang="ts">
  // The Launch page's Profile card: the account, which game install the profile plays on, Jarvis in
  // that install, and the patch pak Jarvis loads for it.
  import { invoke } from '@tauri-apps/api/core'
  import { open } from '@tauri-apps/plugin-dialog'
  import { openUrl } from '@tauri-apps/plugin-opener'
  import { appConfig, upsertServer, askConfirm, gameRunning, type Server } from '../../lib/store'
  import { tip } from '../../lib/tooltip'
  import { ADD_PAK, changedDataPrompt, downloadOnce, formatSize, jarvisLabel, manifestState, pakDownloads, pakOptions, serverFilesLabel, serverFilesPrompt, withFirstPak, type JarvisStatus, type PakCheck, type ServerFiles } from '../../lib/jarvis'
  import Dropdown from '../Dropdown.svelte'

  export let server: Server
  /** The last Launch error, shown here where it has room to wrap. */
  export let launchError = ''
  /** Why Launch is off, set here for the Launch button. */
  export let launchBlock = ''

  let error = ''

  $: installId = server.linked_id || $appConfig.active_linked_id
  $: install = $appConfig.linked.find(l => l.id === installId) ?? null
  $: gameExe = install?.game_exe || $appConfig.game_exe
  $: gameOptions = $appConfig.linked.map(l => ({ value: l.id, label: l.name || l.version || 'Unnamed' }))

  let jarvis: JarvisStatus | null = null
  let client: string | null = null
  let paks: string[] = []
  async function read(exe: string) {
    const last = lastRead.get(exe)
    jarvis = last?.jarvis ?? null
    client = last?.client ?? null
    paks = last?.paks ?? []
    if (!exe) return
    const [s, c, p] = await Promise.all([
      invoke<JarvisStatus>('jarvis_status', { gameExe: exe }).catch(() => null),
      invoke<string | null>('detect_client_version', { gameExe: exe }).catch(() => null),
      invoke<string[]>('list_patch_paks', { gameExe: exe }).catch(() => []),
    ])
    lastRead.set(exe, { jarvis: s, client: c, paks: p })
    if (exe !== gameExe) return
    jarvis = s
    client = c
    paks = p
  }
  $: read(gameExe)

  $: pak = server.patch_paks?.[0] ?? ''

  // ── Manifest link: the server's patch pak comes from its owner's pak manifest ──
  let check: PakCheck | null = null
  let checking = false
  $: manifestOn = !server.is_local && !!server.manifest_url
  $: hasJarvis = jarvis?.kind === 'jarvis'
  $: pakKey = `${server.manifest_url ?? ''}|${gameExe}`
  $: downloading = pakKey in $pakDownloads

  let checkSeq = 0
  async function checkManifest(..._deps: unknown[]) {
    if (!manifestOn) { check = null; return }
    const seq = ++checkSeq
    checking = true
    await $pakDownloads[pakKey]?.catch(() => {})
    if (seq !== checkSeq) return
    try {
      const c = await invoke<PakCheck>('check_pak_manifest', { link: server.manifest_url, gameExe })
      if (seq === checkSeq) check = c
    } catch (e) {
      if (seq === checkSeq) { check = null; error = String(e) }
    }
    if (seq === checkSeq) checking = false
  }
  // Again when the link or the game install changes. Reads the manifest only, downloads nothing.
  $: if (hasJarvis) checkManifest(pakKey)
  $: launchBlock = downloading ? 'Downloading the patch pak' : manifestOn && hasJarvis && check && check.have === null ? `Download ${check.file || 'the patch pak'} first` : ''

  // ── Server files: compares Jarvis and plugins with the server's list. Never downloads them. ──
  let serverFiles: ServerFiles | null = null
  let filesError = ''
  $: filesOn = !server.is_local && !!server.files_url && !!gameExe
  $: filesKey = `${server.files_url ?? ''}|${gameExe}`
  async function checkServerFiles(key: string) {
    if (!filesOn) return
    let found: ServerFiles | null = null, problem = ''
    try {
      found = await invoke<ServerFiles>('check_server_files', { link: server.files_url, gameExe })
    } catch (e) {
      problem = String(e)
    }
    if (key !== filesKey) return
    serverFiles = found
    filesError = problem
  }
  function startFilesCheck(key: string) {
    serverFiles = null
    filesError = ''
    checkServerFiles(key)
  }
  $: startFilesCheck(filesKey)

  async function downloadPak(): Promise<boolean> {
    if (!check) return false
    error = ''
    // Drops a check still running, which compared the old copy.
    checkSeq++
    checking = false
    const key = pakKey
    const { site, size, crc32 } = check
    try {
      const done = await downloadOnce(key, () => invoke<PakCheck>('download_manifest_pak', { link: server.manifest_url, gameExe, site, size, crc32 }))
      if (key !== pakKey) return false
      check = done
      return done.current
    } catch (e) {
      error = String(e)
      return false
    }
  }

  /** Run by Launch. Checks the server's links again, asks about changed game data and files that don't match, then asks to download a
   *  different pak. Returns false to stop the launch. A link that can't be read doesn't stop it, unless there is
   *  no pak to launch with. */
  export async function beforeLaunch(): Promise<boolean> {
    // launch_game refuses this one and says what's wrong with Jarvis.
    if (manifestOn && !hasJarvis) return true
    const [changed] = await Promise.all([
      // Only for a server with a link, since others may not mind edited game data.
      manifestOn || filesOn ? invoke<string[]>('changed_game_data', { gameExe }).catch(() => []) : [],
      checkServerFiles(filesKey),
      checkManifest(),
    ])
    if (changed.length && !await askConfirm(changedDataPrompt(changed, server.name))) return false
    if (filesOn && serverFiles?.outdated.length && !await askConfirm(serverFilesPrompt(serverFiles, server.name))) return false
    if (!manifestOn) return true
    if (!check) return false
    // The card already says Launch uses the copy you have.
    if (check.error) return check.have !== null
    if (check.current) return true
    const sizes = check.have === null ? `It's ${formatSize(check.size)}.` : `Your copy is ${formatSize(check.have)}. The new one is ${formatSize(check.size)}.`
    const ok = await askConfirm({
      title: `Download ${check.file}?`,
      message: `${check.site} has a new ${check.file} for ${server.name}. ${sizes}`,
      okLabel: 'Download and launch',
      cancelLabel: 'Cancel',
    })
    return ok && await downloadPak()
  }

  async function save(changes: Partial<Server>) {
    error = ''
    try {
      // A blank password keeps the saved one.
      await upsertServer({ ...server, ...changes }, '')
    } catch (e) {
      error = String(e)
    }
  }

  async function pickPak(value: string) {
    if (value !== ADD_PAK) return save({ patch_paks: withFirstPak(server.patch_paks, value) })
    const file = await open({ filters: [{ name: 'Patch pak', extensions: ['sip'] }], multiple: false })
    if (typeof file !== 'string') return
    const name = file.split(/[\\/]/).pop() ?? ''
    if (paks.some(p => p.toLowerCase() === name.toLowerCase()) && !await askConfirm({
      title: `Replace ${name}?`,
      message: `This game's Data/Game folder already has a ${name}. Other servers that use it get the new file too.`,
      okLabel: 'Replace', cancelLabel: 'Keep it',
    })) return
    error = ''
    try {
      const added = await invoke<string>('add_patch_pak', { gameExe, file })
      paks = await invoke<string[]>('list_patch_paks', { gameExe })
      await save({ patch_paks: withFirstPak(server.patch_paks, added) })
    } catch (e) {
      error = String(e)
    }
  }
</script>

<!-- The player may be back from installing the files. -->
<svelte:window on:focus={() => { read(gameExe); if (filesError || serverFiles?.outdated.length) checkServerFiles(filesKey) }} />

<div>
<div class="subsection-title">Profile</div>
<section class="setup">

  <div class="row">
    <div class="row-text">
      <span class="name-line">
        <span class="row-name">Account</span>
        <button class="info-btn" aria-label="About Account" use:tip={'Your login for this server. The password is saved encrypted (AES-256). Change either in Edit.'}>?</button>
      </span>
      {#if !server.password_enc}<span class="row-desc warn">No password saved</span>{/if}
    </div>
    {#if server.email}
      <span class="row-value username-value">{server.email}</span>
    {:else}
      <span class="row-value warn">Not set</span>
    {/if}
  </div>

  <div class="row">
    <div class="row-text">
      <span class="row-name">Game</span>
      {#if !install}<span class="row-desc">Add a game folder in Settings</span>{/if}
    </div>
    {#if gameOptions.length > 1}
      <div class="row-control">
        <Dropdown label="Game" value={installId} options={gameOptions} onChange={id => save({ linked_id: id })} --dd-width="100%" />
      </div>
    {:else if install}
      <span class="row-value">{install.name || install.version}</span>
    {/if}
  </div>

  {#if gameExe}
    <!-- Shown before jarvis_status answers, so the row doesn't pop in. -->
    {@const jl = jarvis ? jarvisLabel(jarvis, client) : null}
    <div class="row">
      <div class="row-text">
        <span class="name-line">
          <span class="row-name">Jarvis</span>
          <button class="info-btn" aria-label="About Jarvis" use:tip={'A client mod by Crypto137 that some servers require for loading custom content. Install or update it in Settings under Game installs.'}>?</button>
        </span>
      </div>
      <!-- Status only. Install, update and uninstall live in Get Started and Settings > Game installs. -->
      {#if jl}<span class="row-value" class:warn={jl.warn}>{jl.text}</span>{/if}
    </div>
  {/if}

  {#if filesOn}
    {@const sf = serverFiles ? serverFilesLabel(serverFiles) : null}
    {@const page = serverFiles?.page}
    <div class="row">
      <div class="row-text">
        <span class="name-line">
          <span class="row-name">Server files</span>
          <button class="info-btn" aria-label="About Server files" use:tip={"Jarvis, plugins and screens this server lists. Multiverse only compares them with yours and never downloads them. Check that the server announced an update before you install one."}>?</button>
        </span>
        {#if filesError}<span class="row-desc warn">{filesError}</span>
        {:else if sf?.warn}<span class="row-desc warn">{sf.text}</span>{/if}
      </div>
      {#if filesError}
        <button class="btn btn-sm btn-outline" on:click={() => startFilesCheck(filesKey)}>Check again</button>
      {:else if !sf}
        <span class="row-value">Checking</span>
      {:else if !sf.warn}
        <span class="row-value">{sf.text}</span>
      {:else if page}
        <button class="btn btn-sm btn-outline" use:tip={page} on:click={() => openUrl(page)}>Open {serverFiles?.site}</button>
      {/if}
    </div>
  {/if}

  {#if hasJarvis || (!server.is_local && (pak || manifestOn))}
    <div class="row">
      <div class="row-text">
        <span class="name-line">
          <span class="row-name">Patch pak</span>
          <button class="info-btn" aria-label="About Patch pak" use:tip={server.is_local
            ? 'Extra game data from the local server\'s patch.sip, loaded by Jarvis. Launch copies it to the client when the server\'s copy changes.'
            : manifestOn
            ? 'Extra game data from the server, loaded by Jarvis. This one comes from the manifest link.'
            : 'Extra game data from the server, loaded by Jarvis. Servers that check paks turn away a client without the right one.'}>?</button>
        </span>
        {#if !server.is_local && !hasJarvis}
          <span class="row-desc warn">Needs Jarvis</span>
        {:else if manifestOn && check && !check.current && !check.error}
          {@const st = manifestState(check)}
          <span class="row-desc" class:warn={st.warn}>{st.text}</span>
        {/if}
      </div>
      {#if server.is_local}
        <span class="row-value">From the local server</span>
      {:else if manifestOn}
        {#if !hasJarvis}
          <!-- Nothing loads the pak without Jarvis. -->
        {:else if downloading}
          <span class="row-value">Downloading</span>
        {:else if check && manifestState(check).download}
          <button class="btn btn-sm btn-outline" disabled={$gameRunning} on:click={downloadPak}>Download {formatSize(check.size)} from {check.site}</button>
        {:else if check?.error}
          <button class="btn btn-sm btn-outline" disabled={checking} on:click={checkManifest}>Check again</button>
        {:else if check?.current}
          <!-- Up to date needs no button, so the status takes the control's place. -->
          <span class="row-value">{manifestState(check).text}</span>
        {:else if checking}
          <span class="row-value">Checking the manifest</span>
        {/if}
      {:else if !server.is_local}
        <div class="row-control">
          <Dropdown label="Patch pak" value={pak} options={pakOptions(paks, pak)} onChange={pickPak} --dd-width="100%" />
        </div>
      {/if}
    </div>
  {/if}

  {#if error}<div class="setup-error">{error}</div>{/if}
  <!-- A failed manifest check shows here, not in its row: amber while there is a copy to launch with. -->
  {#if manifestOn && hasJarvis && check?.error}
    <div class="setup-error" class:notice={check.have !== null}>{manifestState(check).text}</div>
  {/if}
  {#if launchError}<div class="setup-error">{launchError}</div>{/if}
</section>
</div>

<style>
  /* The heading sits above the card, as in Settings > Game installs. */
  .setup {
    margin-top: 10px;
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .row:first-child { border-top: none; }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-top: 1px solid var(--border);
    /* As tall as a row with a text field, so rows without one don't come out shorter. */
    min-height: 52px;
  }
  .row-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .row-name {
    font-family: var(--font-head);
    font-size: 13px;
    font-weight: 600;
    color: var(--text-1);
  }
  .row-desc, .row-value {
    font-size: 12px;
    color: var(--text-2);
    user-select: text;
  }
  .row-value { color: var(--text-1); }
  .name-line { display: flex; flex-direction: row; align-items: center; gap: 6px; }
  .name-line .info-btn { display: inline-flex; }
  .row-control { width: 220px; flex-shrink: 0; }
  .warn { color: var(--amber); }
  .setup-error {
    margin: 0 14px 12px;
    font-size: 12px;
    color: var(--text-error);
    padding: 6px 10px;
    border: 1px solid color-mix(in srgb, var(--red) 40%, transparent);
    background: var(--red-dim);
    border-radius: var(--radius-sm);
    user-select: text;
  }
  .setup-error.notice {
    color: var(--amber);
    border-color: color-mix(in srgb, var(--amber) 40%, transparent);
    background: color-mix(in srgb, var(--amber) 10%, transparent);
  }
</style>
