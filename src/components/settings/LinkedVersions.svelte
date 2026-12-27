<script context="module" lang="ts">
  import type { JarvisRelease } from '../../lib/jarvis'
  // One GitHub check per client per app session (unauthenticated GitHub calls are limited). Failures aren't kept.
  const checked = new Map<string, JarvisRelease>()
</script>

<script lang="ts">
  import { invoke } from '@tauri-apps/api/core'
  import { appConfig, upsertLinked, deleteLinked, activateLinked, askConfirm, switchBlocked, type LinkedInstall } from '../../lib/store'
  import { pickExe } from '../../lib/browseExe'
  import { versionMatch } from '../../lib/versionCaps'
  import { newLinked, serverFolder, usedBy, withExes } from '../../lib/linkedVersions'
  import { tip } from '../../lib/tooltip'
  import { jarvisAction, jarvisLabel, releaseNote, type JarvisStatus } from '../../lib/jarvis'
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

  // The latest Jarvis release by client exe path. Checks only, the download is the Install or Update click.
  let release: Record<string, JarvisRelease> = Object.fromEntries(checked)
  let releaseError: Record<string, string> = {}
  let checking: Record<string, boolean> = {}
  async function checkRelease(gameExe: string) {
    if (checking[gameExe]) return
    checking = { ...checking, [gameExe]: true }
    try {
      const r = await invoke<JarvisRelease>('check_jarvis_release', { gameExe })
      checked.set(gameExe, r)
      release = { ...release, [gameExe]: r }
      releaseError = { ...releaseError, [gameExe]: '' }
    } catch (e) {
      releaseError = { ...releaseError, [gameExe]: String(e) }
    }
    checking = { ...checking, [gameExe]: false }
  }
  $: for (const l of $appConfig.linked) {
    const js = jarvis[l.game_exe]
    if (js && js.kind !== 'other' && !(l.game_exe in release) && !(l.game_exe in releaseError)) checkRelease(l.game_exe)
  }

  let installing = ''
  async function installJarvis(l: LinkedInstall, r: JarvisRelease) {
    error = ''
    installing = l.game_exe
    try {
      const s = await invoke<JarvisStatus>('install_jarvis_release', { gameExe: l.game_exe, version: l.version, tag: r.tag })
      jarvis = { ...jarvis, [l.game_exe]: s }
      const done = { ...r, installed: r.latest, update_available: false }
      checked.set(l.game_exe, done)
      release = { ...release, [l.game_exe]: done }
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
      const r = release[l.game_exe]
      if (r) {
        const none = { ...r, installed: null, update_available: false }
        checked.set(l.game_exe, none)
        release = { ...release, [l.game_exe]: none }
      }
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
        <span class="lv-value warn">Client {i.client}, server {i.server}</span>
      {:else if i.found || !i.known}
        <span class="lv-value">{i.found ?? l.version}</span>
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
        {@const r = release[l.game_exe] ?? null}
        {@const act = jarvisAction(js, r, i.client)}
        <span class="field-label">Jarvis</span>
        <span class="lv-value" class:warn={jl.warn}>
          {jl.text}{#if r && (act === 'install' || act === 'update')}. {releaseNote(r)}{:else if js.kind === 'none' && checking[l.game_exe]}. Checking github.com/Crypto137/Jarvis{:else if js.kind === 'none' && releaseError[l.game_exe]}. {releaseError[l.game_exe]}{/if}
        </span>
        {#if locked || installing === l.game_exe}
          <span class="lv-value">{installing === l.game_exe ? 'Installing' : ''}</span>
        {:else if r && act === 'install'}
          <button class="btn btn-sm btn-outline" on:click={() => installJarvis(l, r)}>Install {r.latest}</button>
        {:else if r && act === 'update'}
          <button class="btn btn-sm btn-outline" on:click={() => installJarvis(l, r)}>Update to {r.latest}</button>
        {:else if act === 'uninstall'}
          <button class="btn btn-sm btn-outline" on:click={() => removeJarvis(l)}>Uninstall</button>
        {:else if js.kind === 'none' && releaseError[l.game_exe]}
          <button class="btn btn-sm btn-outline" on:click={() => checkRelease(l.game_exe)}>Check again</button>
        {:else}
          <span></span>
        {/if}
      {/if}

      <span class="field-label">Local server</span>
      <div class="field-value path-value" use:tip={l.server_exe}>{l.server_exe || 'None'}</div>
      {#if locked}<span></span>{:else}<button class="btn btn-sm btn-outline" on:click={() => browse(l, 'server_exe')}>Browse</button>{/if}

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
  .lv-edit .lv-error { grid-column: 1 / -1; }
  .lv-error {
    font-size: 12px;
    color: var(--text-error);
  }
</style>
