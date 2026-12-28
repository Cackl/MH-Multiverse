<script lang="ts">
  import { appConfig, activeTab, settingsSection, gameRunning } from '../../lib/store'
  import { invoke } from '@tauri-apps/api/core'
  import { browseGameExe } from '../../lib/browseExe'
  import { tip } from '../../lib/tooltip'
  import { openUrl } from '@tauri-apps/plugin-opener'
  import { JARVIS_RELEASES, jarvisAction, jarvisLabel, releaseNote, type JarvisRelease, type JarvisStatus } from '../../lib/jarvis'
  import { releases, releaseErrors, checkRelease, confirmInstall, installRelease } from '../../lib/jarvisRelease'
  import LocalServerSetup from './LocalServerSetup.svelte'

  export let onAddServer: (tab: 'remote' | 'local') => void

  $: hasLocalProfile = $appConfig.servers.some(s => s.is_local)
  let showSetup = false

  let clientVersion: string | null = null
  // A result for a path that has since changed is dropped.
  async function detectClient(gameExe: string) {
    const v = gameExe ? await invoke<string | null>('detect_client_version', { gameExe }).catch(() => null) : null
    if (gameExe === $appConfig.game_exe) clientVersion = v
  }
  $: detectClient($appConfig.game_exe)

  let gameExeError = ''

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
    if (!await confirmInstall(gameExe, r, jarvis?.kind === 'jarvis')) return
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
<div class="page-head"><h3 class="page-title">Get Started</h3></div>
<div class="gs-body">
<div class="content-col stack">
  <section class="card">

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

    <div class="row">
      <span class="mark" class:done={hasLocalProfile}></span>
      <div class="row-text">
        <span class="row-name">Host your own server</span>
        {#if $appConfig.server_exe}
          <span class="row-desc" use:tip={$appConfig.server_exe}>{$appConfig.server_exe}</span>
        {:else}
          <span class="row-desc wraps">Download MHServerEmu or use one you have. Game data and a local profile are set up with it.</span>
        {/if}
      </div>
      <button class="btn btn-sm btn-outline" disabled={!$appConfig.game_exe} on:click={() => showSetup = true}>Set up</button>
    </div>
  </section>

  <p class="footnote">The default launch options work for most players. They are in <button class="link" on:click={openLaunchOptions}>Settings</button>.</p>
</div>
</div>
</div>

{#if showSetup}<LocalServerSetup onClose={() => showSetup = false} />{/if}

<style>
  .get-started {
    grid-column: 2;
    grid-row: 1 / -1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    /* Solid like Settings and the Data pages. The glow and grid show through the sidebar only. */
    background: var(--bg-1);
  }
  /* The page head stays put, as on Settings. The body scrolls under it. */
  .gs-body {
    flex: 1;
    min-height: 0;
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
  .card > .row:first-child { border-top: none; }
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
