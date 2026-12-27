<script lang="ts">
  import {
    appConfig, serverRunning, apacheRunning, startingServer, startingApache,
    startServer, startApache, activeTab, settingsSection,
    jsonPersistence, refreshPersistence, gameDataCopying, gameRunning,
  } from '../../lib/store'
  import { invoke } from '@tauri-apps/api/core'
  import { browseGameExe, browseServerExe } from '../../lib/browseExe'
  import { versionMatch } from '../../lib/versionCaps'
  import { tip } from '../../lib/tooltip'
  import { openUrl } from '@tauri-apps/plugin-opener'
  import { JARVIS_RELEASES, jarvisAction, jarvisLabel, releaseNote, type JarvisRelease, type JarvisStatus } from '../../lib/jarvis'
  import { releases, releaseErrors, checkRelease, installRelease } from '../../lib/jarvisRelease'

  export let onAddServer: (tab: 'remote' | 'local') => void

  const NEEDS_SERVER_EXE = 'Set the MHServerEmu executable first'

  $: hasServerExe = !!$appConfig.server_exe
  $: refreshPersistence($appConfig.server_exe)
  $: hasLocalProfile = $appConfig.servers.some(s => s.is_local)

  let clientVersion: string | null = null
  let serverVersion: string | null = null
  // A result for a path that has since changed is dropped.
  async function detectClient(gameExe: string) {
    const v = gameExe ? await invoke<string | null>('detect_client_version', { gameExe }).catch(() => null) : null
    if (gameExe === $appConfig.game_exe) clientVersion = v
  }
  async function detectServer(serverExe: string) {
    const v = serverExe ? await invoke<string | null>('detect_server_version', { serverExe }).catch(() => null) : null
    if (serverExe === $appConfig.server_exe) serverVersion = v
  }
  $: detectClient($appConfig.game_exe)
  $: detectServer($appConfig.server_exe)
  $: match = versionMatch(clientVersion, serverVersion)

  let gameExeError = ''
  let serverExeError = ''

  let missingData: string[] = []
  let copyError = ''
  async function checkGameData(serverExe: string) {
    const missing = serverExe ? await invoke<string[]>('missing_game_data', { serverExe }).catch(() => []) : []
    if (serverExe === $appConfig.server_exe) missingData = missing
  }
  // Rechecked when a copy ends, which may be one started before this guide was reopened.
  $: if (!$gameDataCopying) checkGameData($appConfig.server_exe)

  async function copyGameData() {
    gameDataCopying.set(true)
    copyError = ''
    try {
      await invoke('copy_game_data', { gameExe: $appConfig.game_exe, serverExe: $appConfig.server_exe })
    } catch (e) {
      copyError = String(e)
    }
    gameDataCopying.set(false)
  }

  // Jarvis in the active game install. Downloads only from the Install button.
  let jarvis: JarvisStatus | null = null
  let jarvisError = ''
  let installing = false
  async function readJarvis(gameExe: string) {
    const s = gameExe ? await invoke<JarvisStatus>('jarvis_status', { gameExe }).catch(() => null) : null
    if (gameExe === $appConfig.game_exe) jarvis = s
  }
  $: readJarvis($appConfig.game_exe)
  $: if (jarvis && jarvis.kind !== 'other') checkRelease($appConfig.game_exe)
  $: release = $releases[$appConfig.game_exe] ?? null
  $: act = jarvis ? jarvisAction(jarvis, release, clientVersion) : null

  async function installJarvis(r: JarvisRelease) {
    const gameExe = $appConfig.game_exe
    const version = $appConfig.linked.find(l => l.id === $appConfig.active_linked_id)?.version ?? ''
    jarvisError = ''
    installing = true
    try {
      jarvis = await installRelease(gameExe, version, r)
    } catch (e) {
      jarvisError = String(e)
    }
    installing = false
  }

  function openLaunchOptions() {
    settingsSection.set('client')
    activeTab.set('settings')
  }
</script>

<div class="get-started">
<div class="content-col stack">
  <section class="card">
    <div class="card-title">Get Started</div>

    <div class="row">
      <span class="mark" class:done={!!$appConfig.game_exe}></span>
      <div class="row-text">
        <span class="row-name">Game</span>
        <span class="row-desc" use:tip={$appConfig.game_exe}>{$appConfig.game_exe || 'Not set. Needed to play on any server.'}</span>
        {#if clientVersion}<span class="row-mono">Client {clientVersion}</span>{/if}
        {#if gameExeError}<span class="row-desc warn">{gameExeError}</span>{/if}
      </div>
      <button class="btn btn-sm btn-outline" on:click={async () => gameExeError = await browseGameExe()}>Browse</button>
    </div>

    {#if jarvis}
      {@const jl = jarvisLabel(jarvis, clientVersion)}
      {@const err = $releaseErrors[$appConfig.game_exe]}
      <div class="row">
        <span class="mark optional" class:done={jarvis.kind === 'jarvis'}></span>
        <div class="row-text">
          <span class="row-name">Jarvis <span class="row-tag">Optional</span></span>
          {#if jarvis.kind === 'none'}
            <span class="row-desc wraps">Jarvis is a code extension mod by Crypto137 for the client, required by some servers. It extends the game's modding capabilities, improves compatibility with modern hardware, and fixes various bugs.</span>
            {#if release}<span class="row-mono">{releaseNote(release)}</span>{:else if err}<span class="row-desc warn">{err}</span>{/if}
          {:else}
            <span class="row-desc" class:warn={jl.warn}>{jl.text}</span>
            {#if release && act === 'update'}<span class="row-mono">{releaseNote(release)}</span>{/if}
          {/if}
          {#if jarvisError}<span class="row-desc warn">{jarvisError}</span>{/if}
        </div>
        {#if installing}
          <span class="row-value">Installing</span>
        {:else if release && (act === 'install' || act === 'update')}
          <button class="btn btn-sm btn-outline" disabled={$gameRunning} on:click={() => installJarvis(release)}>{act === 'install' ? 'Install' : 'Update to'} {release.latest}</button>
        {:else if jarvis.kind === 'none' && err}
          <button class="btn btn-sm btn-outline" on:click={() => checkRelease($appConfig.game_exe, true)}>Check again</button>
        {/if}
        {#if jarvis.kind !== 'other'}
          {@const url = release?.html_url ?? JARVIS_RELEASES}
          <button class="btn btn-sm btn-outline" use:tip={url} on:click={() => openUrl(url)}>Jarvis GitHub</button>
        {/if}
      </div>
    {/if}

    <div class="row">
      <span class="mark"></span>
      <div class="row-text">
        <span class="row-name">Join a server</span>
      </div>
      <button class="btn btn-sm btn-outline" on:click={() => onAddServer('remote')}>Add server</button>
    </div>
  </section>

  <p class="footnote">The default launch options work for most players. They are in <button class="link" on:click={openLaunchOptions}>Settings</button>.</p>

  <section class="card">
    <div class="card-title">Host your own server</div>

    <div class="row">
      <span class="mark" class:done={hasServerExe}></span>
      <div class="row-text">
        <span class="row-name">MHServerEmu executable</span>
        <span class="row-desc" use:tip={$appConfig.server_exe}>{$appConfig.server_exe || 'Not set'}</span>
        {#if serverExeError}<span class="row-desc warn">{serverExeError}</span>{/if}
      </div>
      <button class="btn btn-sm btn-outline" on:click={async () => serverExeError = await browseServerExe()}>Browse</button>
    </div>

    {#if hasServerExe}
      <div class="row">
        <span class="mark" class:done={!missingData.length}></span>
        <div class="row-text">
          <span class="row-name">Game data</span>
          {#if copyError}
            <span class="row-desc warn">{copyError}</span>
          {:else}
            <span class="row-desc wraps" class:warn={missingData.length}>MHServerEmu needs Calligraphy.sip and mu_cdata.sip from the game in its Data\Game folder</span>
          {/if}
        </div>
        {#if missingData.length}
          <button class="btn btn-sm btn-outline" on:click={copyGameData} disabled={!$appConfig.game_exe || $gameDataCopying || match === 'mismatch'}
            use:tip={match === 'mismatch' ? "The client and server versions don't match" : ''}>
            {$gameDataCopying ? 'Copying...' : 'Copy from client'}
          </button>
        {/if}
      </div>
    {/if}

    {#if $appConfig.game_exe && hasServerExe}
      <div class="row">
        <span class="mark" class:done={match === 'match'}></span>
        <div class="row-text">
          <span class="row-name">Client matches server</span>
          <span class="row-desc" class:warn={match === 'mismatch'}>Client {clientVersion ?? 'unknown'}, server {serverVersion ?? 'unknown'}</span>
        </div>
      </div>
    {/if}

    <div class="row">
      <div class="half">
        <span class="mark" class:done={$serverRunning}></span>
        <div class="row-text">
          <span class="row-name">Server</span>
          <span class="row-desc wraps">{!hasServerExe ? NEEDS_SERVER_EXE : $startingServer ? 'Starting...' : $serverRunning ? 'Running' : 'Stopped'}</span>
        </div>
        <button class="btn btn-sm btn-green" on:click={startServer} disabled={!hasServerExe || $startingServer || $serverRunning}>Start</button>
      </div>
      <div class="sep"></div>
      <div class="half">
        <span class="mark" class:done={$apacheRunning}></span>
        <div class="row-text">
          <span class="row-name">Apache</span>
          <span class="row-desc wraps">{!hasServerExe ? NEEDS_SERVER_EXE : $startingApache ? 'Starting...' : $apacheRunning ? 'Running' : 'Stopped'}</span>
        </div>
        <button class="btn btn-sm btn-green" on:click={startApache} disabled={!hasServerExe || $startingApache || $apacheRunning}>Start</button>
      </div>
    </div>

    <div class="row">
      <span class="mark" class:done={hasLocalProfile}></span>
      <div class="row-text">
        <span class="row-name">Local account</span>
        <span class="row-desc wraps">
          {$jsonPersistence ? 'Built in. Any login works, so just add a local profile.' : 'Create an account on your server and a profile to log in with.'}
        </span>
      </div>
      <button class="btn btn-sm btn-outline" on:click={() => onAddServer('local')}>
        {$jsonPersistence ? 'Add local profile' : 'Create local server'}
      </button>
    </div>
  </section>
</div>
</div>

<style>
  .get-started {
    grid-column: 2;
    grid-row: 1 / -1;
    overflow-y: auto;
    padding: 20px 24px;
  }
  .stack {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  /* Same card as ClientSetup on the Launch page. */
  .card {
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .card-title {
    padding: 12px 14px;
    font-family: var(--font-head);
    font-size: 14px;
    font-weight: 600;
    color: var(--text-0);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-top: 1px solid var(--border);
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
    color: var(--text-0);
  }
  .row-tag {
    margin-left: 4px;
    font-family: var(--font-body);
    font-size: 12px;
    font-weight: 400;
    color: var(--text-2);
  }
  .row-desc, .row-value, .row-mono {
    font-size: 12px;
    color: var(--text-2);
    user-select: text;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-mono { font-family: var(--font-mono); font-size: 11px; }
  .row-value { color: var(--text-1); }
  .wraps, .warn { white-space: normal; }
  .warn { color: var(--amber); }

  /* Same dot as the rail's Server/Apache/Game status. */
  .mark {
    width: 8px;
    height: 8px;
    margin: 0 6px 0 2px;
    flex-shrink: 0;
    border-radius: 50%;
    background: var(--text-3);
  }
  .mark.optional {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--text-3);
  }
  .mark.done {
    background: var(--accent-bright);
    box-shadow: 0 0 8px var(--accent-glow);
  }

  .half {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .sep {
    align-self: stretch;
    width: 1px;
    margin: 0 6px;
    background: var(--border);
  }

  .footnote {
    margin: 0;
    font-size: 12px;
    color: var(--text-2);
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    color: var(--accent);
    cursor: pointer;
  }
  .link:hover { text-decoration: underline; }
</style>
