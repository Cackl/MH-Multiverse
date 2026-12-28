<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { openUrl } from '@tauri-apps/plugin-opener'
  import { appConfig, upsertLinked, deleteLinked, activateLinked, askConfirm, switchBlocked, gameRunning, type LinkedInstall } from '../../lib/store'
  import { pickExe } from '../../lib/browseExe'
  import { fullVersion, versionMatch } from '../../lib/versionCaps'
  import { newLinked, serverFolder, usedBy, withExes } from '../../lib/linkedVersions'
  import { tip } from '../../lib/tooltip'
  import { JARVIS_RELEASES, jarvisAction, jarvisLabel, releaseNote, type JarvisRelease, type JarvisStatus } from '../../lib/jarvis'
  import { releases, releaseErrors, checking, checkRelease, confirmInstall, installRelease, markUninstalled } from '../../lib/jarvisRelease'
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
      message: 'Moves dinput8.dll from the game folder to the Recycle Bin. Servers that require Jarvis will turn this game away.',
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
  <IntegrationCard id={`linked-${l.id}`} title={l.name || 'Unnamed'} subtitle={serverFolder(l.server_exe) || 'No server'}>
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

    <div class="lv-edit">
      <span class="field-label">Name</span>
      <input type="text" class="lv-name-input" value={l.name}
        on:change={(e) => save({ ...l, name: e.currentTarget.value.trim() })} />
      <span></span>

      <span class="field-label">Game</span>
      <div class="field-value path-value" use:tip={l.game_exe}>{l.game_exe || 'Not set'}</div>
      {#if locked}<span></span>{:else}<button class="btn btn-sm btn-outline" on:click={() => browse(l, 'game_exe')}>Browse</button>{/if}

      <span class="field-label">Version</span>
      {#if i.match === 'mismatch'}
        <span class="lv-value warn">Client {fullVersion(i.client ?? '')}, server {fullVersion(i.server ?? '')}</span>
      {:else if i.found || !i.known}
        <!-- Detected, so the exact build is known. A version picked by hand stays short. -->
        <span class="lv-value">{i.found ? fullVersion(i.found) : l.version}</span>
      {:else}
        <div class="lv-select">
          <Dropdown label="Version" value={l.version} options={VERSIONS.map(v => ({ value: v, label: v }))}
            onChange={(version) => save({ ...l, version })} />
        </div>
      {/if}
      <span></span>

      {#if l.game_exe && jarvis[l.game_exe]}
        {@const js = jarvis[l.game_exe]}
        {@const jl = jarvisLabel(js, i.client)}
        {@const r = $releases[l.game_exe] ?? null}
        {@const act = jarvisAction(js, r, i.client)}
        <span class="field-label">Jarvis</span>
        <div class="lv-jarvis">
          <span class="lv-value" class:warn={jl.warn}>
            {jl.text}{#if r && (act === 'install' || act === 'update')}. {releaseNote(r)}{:else if js.kind === 'none' && $checking[l.game_exe]}. Checking github.com/Crypto137/Jarvis{:else if js.kind === 'none' && $releaseErrors[l.game_exe]}. {$releaseErrors[l.game_exe]}{/if}
          </span>
          {#if js.kind !== 'other'}
            {@const url = r?.html_url ?? JARVIS_RELEASES}
            <button class="btn btn-sm btn-outline" use:tip={url} on:click={() => openUrl(url)}>Jarvis GitHub</button>
          {/if}
        </div>
        {#if locked || installing === l.game_exe}
          <span class="lv-value">{installing === l.game_exe ? 'Installing' : ''}</span>
          {:else if r && act === 'install'}
            <button class="btn btn-sm btn-outline" disabled={$gameRunning} on:click={() => installJarvis(l, r)}>Install {r.latest}</button>
          {:else if r && act === 'update'}
            <button class="btn btn-sm btn-outline" disabled={$gameRunning} on:click={() => installJarvis(l, r)}>Update to {r.latest}</button>
          {:else if act === 'uninstall'}
            <button class="btn btn-sm btn-outline" disabled={$gameRunning} on:click={() => removeJarvis(l)}>Uninstall</button>
          {:else if js.kind === 'none' && $releaseErrors[l.game_exe]}
            <button class="btn btn-sm btn-outline" on:click={() => checkRelease(l.game_exe, true)}>Check again</button>
          {:else}
            <span></span>
          {/if}
      {/if}

      <span class="field-label">Local server</span>
      <div class="field-value path-value" use:tip={l.server_exe}>{l.server_exe || 'None'}</div>
      {#if locked}<span></span>{:else}<button class="btn btn-sm btn-outline" on:click={() => browse(l, 'server_exe')}>Browse</button>{/if}

      {#if l.server_exe && missingData[l.server_exe]?.length}
        <span class="field-label">Game data</span>
        <span class="lv-value warn">Missing {missingData[l.server_exe].join(' and ')}, click to copy from the game</span>
        <button class="btn btn-sm btn-outline" on:click={() => copyGameData(l)}
          disabled={!l.game_exe || copying === l.server_exe || i.match === 'mismatch'}
          use:tip={!l.game_exe ? 'Set the game first' : i.match === 'mismatch' ? "The game and server versions don't match" : ''}>
          {copying === l.server_exe ? 'Copying' : 'Copy'}
        </button>
      {/if}

      <span class="field-label">Used by</span>
      <span class="lv-value">{users.length ? users.join(', ') : 'No profiles'}</span>
      <span></span>

      <span class="field-label">Custom</span>
      <label class="check-row">
        <input type="checkbox" checked={l.custom} aria-label="Custom"
          on:change={(e) => save({ ...l, custom: e.currentTarget.checked })} />
      </label>
      {#if active}
        <span></span>
      {:else}
        <button class="btn btn-sm btn-outline" on:click={() => remove(l)}>Remove</button>
      {/if}

      {#if error && errorId === l.id}<div class="lv-error">{error}</div>{/if}
    </div>
  </IntegrationCard>
{/each}

<style>
  .lv-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .tag-active { color: var(--accent); border-color: var(--accent-dim); }
  .lv-version, .lv-value {
    font-size: 12px;
    color: var(--text-1);
    font-variant-numeric: tabular-nums;
  }
  .lv-value { user-select: text; }
  .lv-version { min-width: 56px; text-align: right; }
  .warn { color: var(--amber); }

  .lv-edit {
    display: grid;
    grid-template-columns: 72px minmax(0, 1fr) auto;
    gap: 8px 10px;
    align-items: center;
  }
  .lv-edit .field-label { margin-bottom: 0; }
  .lv-name-input { font-family: var(--font-body); }
  .lv-select { justify-self: start; }
  .lv-jarvis { display: flex; align-items: center; gap: 10px; }
  .lv-jarvis .lv-value { flex: 1; min-width: 0; }
  .lv-edit .lv-error { grid-column: 1 / -1; }
  .lv-error {
    font-size: 12px;
    color: var(--text-error);
  }
</style>
