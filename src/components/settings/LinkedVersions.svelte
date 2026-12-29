<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { openPath, openUrl } from '@tauri-apps/plugin-opener'
  import { appConfig, upsertLinked, deleteLinked, activateLinked, askConfirm, switchBlocked, gameRunning, type LinkedInstall } from '../../lib/store'
  import { pickExe } from '../../lib/browseExe'
  import { fullVersion, versionMatch } from '../../lib/versionCaps'
  import { newLinked, usedBy, withExes } from '../../lib/linkedVersions'
  import { tip } from '../../lib/tooltip'
  import { JARVIS_ABOUT, JARVIS_RELEASES, formatSize, jarvisAction, type JarvisRelease, type JarvisStatus } from '../../lib/jarvis'
  import { releases, releaseErrors, checkRelease, confirmInstall, installRelease, markUninstalled } from '../../lib/jarvisRelease'
  import IntegrationCard, { openCard } from './integrations/IntegrationCard.svelte'
  import Dropdown from '../Dropdown.svelte'

  const VERSIONS = ['1.48', '1.52', '1.53']

  // Shown in the card it is about, or above the list for Add.
  let error = ''
  let errorId = ''

  // Detected versions by exe path. null is not detected.
  let detected: Record<string, string | null> = {}
  async function detect(command: string, key: string, path: string): Promise<string | null> {
    if (!path) return null
    if (!(path in detected)) {
      const v = await invoke<string | null>(command, { [key]: path }).catch(() => null)
      detected = { ...detected, [path]: v }
    }
    return detected[path]
  }
  const client = (l: LinkedInstall) => detect('detect_client_version', 'gameExe', l.game_exe)
  const server = (l: LinkedInstall) => detect('detect_server_version', 'serverExe', l.server_exe)
  $: for (const l of $appConfig.linked) { client(l); server(l) }

  $: info = (l: LinkedInstall) => {
    const c = detected[l.game_exe] ?? null
    const s = detected[l.server_exe] ?? null
    const known = (!l.game_exe || l.game_exe in detected) && (!l.server_exe || l.server_exe in detected)
    return { client: c, server: s, match: versionMatch(c, s), found: c ?? s, known }
  }

  // Jarvis by client exe path.
  let jarvis: Record<string, JarvisStatus> = {}
  async function readJarvis(gameExe: string) {
    if (!gameExe) return
    const s = await invoke<JarvisStatus>('jarvis_status', { gameExe }).catch(() => null)
    if (s) jarvis = { ...jarvis, [gameExe]: s }
  }
  $: for (const l of $appConfig.linked) if (!(l.game_exe in jarvis)) readJarvis(l.game_exe)

  $: for (const l of $appConfig.linked) {
    const js = jarvis[l.game_exe]
    if (js && js.kind !== 'other') checkRelease(l.game_exe)
  }

  // Game data files missing from each local server's Data/Game, by server exe path.
  let missingData: Record<string, string[]> = {}
  async function readMissing(serverExe: string) {
    if (!serverExe) return
    const m = await invoke<string[]>('missing_game_data', { serverExe }).catch(() => [])
    missingData = { ...missingData, [serverExe]: m }
  }
  $: for (const l of $appConfig.linked) if (!(l.server_exe in missingData)) readMissing(l.server_exe)

  let copying = ''
  async function copyGameData(l: LinkedInstall) {
    error = ''
    copying = l.server_exe
    try {
      await invoke('copy_game_data', { gameExe: l.game_exe, serverExe: l.server_exe })
    } catch (e) {
      error = String(e)
      errorId = l.id
    }
    await readMissing(l.server_exe)
    copying = ''
  }

  let installing = ''
  async function installJarvis(l: LinkedInstall, r: JarvisRelease) {
    if (!await confirmInstall(l.game_exe, r, jarvis[l.game_exe]?.kind === 'jarvis')) return
    error = ''
    installing = l.game_exe
    try {
      jarvis = { ...jarvis, [l.game_exe]: await installRelease(l.game_exe, l.version, r) }
    } catch (e) {
      error = String(e)
      errorId = l.id
    }
    installing = ''
  }

  async function removeJarvis(l: LinkedInstall) {
    if (!await askConfirm({
      title: 'Uninstall Jarvis?',
      message: 'Permanently deletes dinput8.dll from the game folder. Servers that require Jarvis will turn this game away.',
      okLabel: 'Uninstall', cancelLabel: 'Keep it',
    })) return
    error = ''
    try {
      await invoke('remove_jarvis', { gameExe: l.game_exe })
      jarvis = { ...jarvis, [l.game_exe]: { kind: 'none' } }
      markUninstalled(l.game_exe)
    } catch (e) {
      error = String(e)
      errorId = l.id
    }
  }

  async function save(l: LinkedInstall) {
    error = ''
    try {
      await upsertLinked(l)
    } catch (e) {
      error = String(e)
      errorId = l.id
    }
  }

  async function browse(l: LinkedInstall, field: 'game_exe' | 'server_exe') {
    const path = await pickExe()
    if (!path) return
    const next = { ...l, [field]: path }
    await save(withExes(l, next.game_exe, next.server_exe, await client(next), await server(next)))
  }

  async function openDir(l: LinkedInstall, field: 'game_exe' | 'server_exe') {
    error = ''
    try {
      await openPath(field === 'game_exe'
        ? await invoke<string>('get_client_dir', { gameExe: l.game_exe })
        : await invoke<string>('get_config_dir', { serverExe: l.server_exe }))
    } catch (e) {
      error = String(e)
      errorId = l.id
    }
  }

  async function add() {
    const l = newLinked(crypto.randomUUID(), $appConfig.launch_options.no_steam)
    openCard(`linked-${l.id}`)
    await save(l)
  }

  async function use(id: string) {
    error = ''
    try {
      await activateLinked(id)
    } catch (e) {
      error = String(e)
      errorId = id
    }
  }

  async function remove(l: LinkedInstall) {
    if (!await askConfirm({
      title: `Remove ${l.name || 'this install'}?`,
      message: 'Its game and server files stay where they are.',
      okLabel: 'Remove', cancelLabel: 'Keep it',
    })) return
    error = ''
    try {
      await deleteLinked(l.id)
    } catch (e) {
      error = String(e)
      errorId = l.id
    }
  }
</script>

<div class="lv-head subsection-title">
  <span>Game installs</span>
  <button class="btn btn-sm btn-outline" on:click={add}>Add game folder</button>
</div>

{#if error && !$appConfig.linked.some(l => l.id === errorId)}
  <div class="lv-error">{error}</div>
{/if}

{#each $appConfig.linked as l (l.id)}
  {@const i = info(l)}
  {@const active = l.id === $appConfig.active_linked_id}
  <!-- New exes on the active version are a switch, which is refused while the server, game or an update runs. -->
  {@const locked = active && !!$switchBlocked}
  {@const users = usedBy(l, $appConfig.servers, $appConfig.active_linked_id)}
  <!-- The saved version stands in for the detected one while detection runs. A version picked by hand stays short. -->
  <IntegrationCard id={`linked-${l.id}`} title={l.name || 'Unnamed'} subtitle={i.found || !i.known ? fullVersion(i.found ?? l.version) : l.version} flush>
    <svelte:fragment slot="actions">
      {#if l.custom}<span class="tag">Experimental</span>{/if}
      <span class="lv-version" class:warn={i.match === 'mismatch'}>
        {i.match === 'mismatch' ? 'Mismatch' : l.version}
      </span>
      {#if active}
        <span class="tag tag-active">Active</span>
      {:else}
        <button class="btn btn-sm btn-outline" on:click={() => use(l.id)}>Use</button>
      {/if}
    </svelte:fragment>

    <div class="row">
      <div class="row-text">
        <span class="row-name">Game</span>
        {#if i.match === 'mismatch'}
          <span class="row-desc warn">Client {fullVersion(i.client ?? '')}, server {fullVersion(i.server ?? '')}</span>
        {/if}
      </div>
      <div class="field-value path-value row-path" use:tip={l.game_exe}><bdi>{l.game_exe || 'Not set'}</bdi></div>
      {#if l.game_exe}
        <button class="btn-icon" aria-label="Open game folder" use:tip={'Open game folder'} on:click={() => openDir(l, 'game_exe')}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>
          </svg>
        </button>
      {/if}
      {#if !locked}<button class="btn btn-sm btn-outline" on:click={() => browse(l, 'game_exe')}>Browse</button>{/if}
    </div>

    {#if i.known && !i.found}
      <div class="row">
        <div class="row-text">
          <span class="name-line">
            <span class="row-name">Version</span>
            <button class="info-btn" aria-label="About Version" use:tip={"The game version couldn't be detected. Pick the one this install is."}>?</button>
          </span>
        </div>
        <div class="row-control">
          <Dropdown label="Version" value={l.version} options={VERSIONS.map(v => ({ value: v, label: v }))}
            onChange={(version) => save({ ...l, version })} --dd-width="100%" />
        </div>
      </div>
    {/if}

    <div class="row">
      <div class="row-text">
        <span class="name-line">
          <span class="row-name">Local server</span>
          <button class="info-btn" aria-label="About Local server" use:tip={'The MHServerEmu this install runs when you host your own server.'}>?</button>
        </span>
      </div>
      <div class="field-value path-value row-path" use:tip={l.server_exe}><bdi>{l.server_exe || 'None'}</bdi></div>
      {#if l.server_exe}
        <button class="btn-icon" aria-label="Open MHServerEmu folder" use:tip={'Open MHServerEmu folder'} on:click={() => openDir(l, 'server_exe')}>
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>
          </svg>
        </button>
      {/if}
      {#if !locked}<button class="btn btn-sm btn-outline" on:click={() => browse(l, 'server_exe')}>Browse</button>{/if}
    </div>

    {#if l.server_exe && missingData[l.server_exe]?.length}
      <div class="row">
        <div class="row-text">
          <span class="row-name">Game data</span>
          <span class="row-desc warn">Missing {missingData[l.server_exe].join(' and ')}</span>
        </div>
        <button class="btn btn-sm btn-outline" on:click={() => copyGameData(l)}
          disabled={!l.game_exe || copying === l.server_exe || i.match === 'mismatch'}
          use:tip={!l.game_exe ? 'Set the game first' : i.match === 'mismatch' ? "The game and server versions don't match" : ''}>
          {copying === l.server_exe ? 'Copying' : 'Copy from the game'}
        </button>
      </div>
    {/if}

    {#if l.game_exe}
      <!-- Shown before jarvis_status answers, so the row doesn't pop in. Its status and button fill in after. -->
      {@const js = jarvis[l.game_exe] ?? null}
      {@const r = $releases[l.game_exe] ?? null}
      {@const act = js ? jarvisAction(js, r, i.client) : null}
      <!-- A Jarvis built for another client. The client's version is in the card's subtitle. -->
      {@const wrongBuild = js?.kind === 'jarvis' && !!js.target && !!i.client && js.target !== i.client ? js.target : ''}
      {@const checkError = js?.kind === 'none' ? $releaseErrors[l.game_exe] : ''}
      {@const source = r ? `${formatSize(r.size)} from github.com/Crypto137/Jarvis` : ''}
      <div class="row">
        <div class="row-text">
          <span class="name-line">
            <span class="row-name">Jarvis</span>
            <button class="info-btn" aria-label="About Jarvis" use:tip={JARVIS_ABOUT}>?</button>
            {#if js?.kind === 'jarvis'}
              <span class="row-value" class:warn={!!wrongBuild}>{js.version ?? 'Installed'}</span>
            {:else if js?.kind === 'other'}
              <span class="row-value warn">Another dinput8.dll</span>
            {/if}
          </span>
          {#if wrongBuild}
            <span class="row-desc warn">Built for {wrongBuild}</span>
          {:else if checkError}
            <span class="row-desc warn">{checkError}</span>
          {/if}
        </div>
        {#if js?.kind !== 'other'}
          {@const url = r?.html_url ?? JARVIS_RELEASES}
          <button class="btn btn-sm btn-outline" use:tip={url} on:click={() => openUrl(url)}>Jarvis GitHub</button>
        {/if}
        {#if installing === l.game_exe}
          <span class="row-value">Installing</span>
        {:else if locked}
          <!-- Nothing to change while the install can't be switched. -->
        {:else if r && act === 'install'}
          <button class="btn btn-sm btn-outline" disabled={$gameRunning} use:tip={source} on:click={() => installJarvis(l, r)}>Install {r.latest}</button>
        {:else if r && act === 'update'}
          <button class="btn btn-sm btn-outline" disabled={$gameRunning} use:tip={source} on:click={() => installJarvis(l, r)}>Update to {r.latest}</button>
        {:else if act === 'uninstall'}
          <button class="btn btn-sm btn-outline" disabled={$gameRunning} on:click={() => removeJarvis(l)}>Uninstall</button>
        {:else if checkError}
          <button class="btn btn-sm btn-outline" on:click={() => checkRelease(l.game_exe, true)}>Check again</button>
        {/if}
      </div>
    {/if}

    <div class="row">
      <div class="row-text"><span class="row-name">Used by</span></div>
      <span class="row-value">{users.length ? users.join(', ') : 'No profiles'}</span>
    </div>

    <div class="row lv-foot">
      <label class="field-label" for={`lv-name-${l.id}`}>Name</label>
      <input id={`lv-name-${l.id}`} type="text" class="lv-name-input" value={l.name}
        on:change={(e) => save({ ...l, name: e.currentTarget.value.trim() })} />
      <span class="name-line lv-custom">
        <span class="field-label">Custom</span>
        <button class="info-btn" aria-label="About Custom" use:tip={'For a server build you made or changed. Turns off nightly server updates for this install.'}>?</button>
      </span>
      <div class="toggle-switch" class:on={l.custom} role="switch" aria-checked={l.custom} aria-label="Custom" tabindex="0"
        on:click={() => save({ ...l, custom: !l.custom })}
        on:keydown={(e) => e.key === 'Enter' && save({ ...l, custom: !l.custom })}></div>
      <span class="lv-spacer"></span>
      {#if !active}<button class="btn btn-sm btn-outline" on:click={() => remove(l)}>Remove</button>{/if}
    </div>

    {#if error && errorId === l.id}<div class="lv-error lv-card-error">{error}</div>{/if}
  </IntegrationCard>
{/each}

<style>
  .lv-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .tag-active { color: var(--accent); border-color: var(--accent-dim); }
  .lv-version {
    font-size: 12px;
    color: var(--text-1);
    font-variant-numeric: tabular-nums;
    min-width: 56px;
    text-align: right;
  }
  .warn { color: var(--amber); }

  /* Rows as on the Launch page's Profile card: name on the left, controls on the right. */
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-top: 1px solid var(--border);
    min-height: 52px;
  }
  .row:first-child { border-top: none; }
  .row-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  /* As the launch option names further down this page, not the Launch page's larger ones. */
  .row-name {
    font-family: var(--font-head);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-1);
  }
  .row-desc, .row-value {
    font-size: 12px;
    color: var(--text-2);
    user-select: text;
  }
  .row-value { color: var(--text-1); }
  .name-line { display: flex; align-items: center; gap: 6px; }
  .name-line .info-btn { display: inline-flex; }
  .row-control { width: 220px; flex-shrink: 0; }
  .row .btn-icon { flex-shrink: 0; }
  /* The shared path field, so paths can be selected and copied. */
  /* Right to left, so a long path is cut at the drive and the exe stays in view. <bdi> keeps the path's own order. */
  .row-path { flex: 0 1 420px; min-width: 0; direction: rtl; }

  /* Name, Custom and Remove: set once, so they sit apart at the bottom. */
  .lv-foot { gap: 10px; background: var(--bg-1); min-height: 0; }
  .lv-foot .field-label { margin-bottom: 0; }
  .lv-name-input { width: 180px; font-family: var(--font-body); }
  .lv-custom { margin-left: 14px; }
  .lv-spacer { flex: 1; }

  .lv-error {
    font-size: 12px;
    color: var(--text-error);
  }
  .lv-card-error { padding: 0 14px 12px; }
</style>
