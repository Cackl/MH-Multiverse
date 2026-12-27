<script lang="ts">
  // The Launch page's client setup for one profile: which game install it plays on, Jarvis in that
  // install, and the patch pak Jarvis loads for it.
  import { invoke } from '@tauri-apps/api/core'
  import { open } from '@tauri-apps/plugin-dialog'
  import { openUrl } from '@tauri-apps/plugin-opener'
  import { appConfig, upsertServer, askConfirm, gameRunning, type Server } from '../../lib/store'
  import { tip } from '../../lib/tooltip'
  import { ADD_PAK, JARVIS_RELEASES, jarvisAction, jarvisLabel, pakOptions, releaseNote, withFirstPak, type JarvisRelease, type JarvisStatus } from '../../lib/jarvis'
  import { releases, releaseErrors, checkRelease, installRelease } from '../../lib/jarvisRelease'
  import Dropdown from '../Dropdown.svelte'

  export let server: Server
  /** The last Launch error, shown here where it has room to wrap. */
  export let launchError = ''

  let error = ''

  $: installId = server.linked_id || $appConfig.active_linked_id
  $: install = $appConfig.linked.find(l => l.id === installId) ?? null
  $: gameExe = install?.game_exe || $appConfig.game_exe
  $: gameOptions = $appConfig.linked.map(l => ({ value: l.id, label: l.name || l.version || 'Unnamed' }))

  let jarvis: JarvisStatus | null = null
  let client: string | null = null
  let paks: string[] = []
  async function read(exe: string) {
    jarvis = null
    client = null
    paks = []
    if (!exe) return
    const [s, c, p] = await Promise.all([
      invoke<JarvisStatus>('jarvis_status', { gameExe: exe }).catch(() => null),
      invoke<string | null>('detect_client_version', { gameExe: exe }).catch(() => null),
      invoke<string[]>('list_patch_paks', { gameExe: exe }).catch(() => []),
    ])
    if (exe !== gameExe) return
    jarvis = s
    client = c
    paks = p
  }
  $: read(gameExe)
  $: if (jarvis && jarvis.kind !== 'other') checkRelease(gameExe)

  $: r = $releases[gameExe] ?? null
  $: act = jarvis ? jarvisAction(jarvis, r, client) : null
  $: pak = server.patch_paks?.[0] ?? ''

  async function save(changes: Partial<Server>) {
    error = ''
    try {
      // A blank password keeps the saved one.
      await upsertServer({ ...server, ...changes }, '')
    } catch (e) {
      error = String(e)
    }
  }

  let installing = false
  async function installJarvis(rel: JarvisRelease) {
    error = ''
    installing = true
    try {
      jarvis = await installRelease(gameExe, install?.version ?? '', rel)
    } catch (e) {
      error = String(e)
    }
    installing = false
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

<section class="setup">
  <div class="setup-title">Client setup</div>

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

  {#if jarvis}
    {@const jl = jarvisLabel(jarvis, client)}
    <div class="row">
      <div class="row-text">
        <span class="row-name">Jarvis</span>
        <span class="row-desc" class:warn={jl.warn}>
          {jl.text}{#if r && (act === 'install' || act === 'update')}. {releaseNote(r)}{:else if jarvis.kind === 'none' && $releaseErrors[gameExe]}. {$releaseErrors[gameExe]}{/if}
        </span>
      </div>
      {#if installing}
        <span class="row-value">Installing</span>
      {:else if r && (act === 'install' || act === 'update')}
        <button class="btn btn-sm btn-outline" disabled={$gameRunning} on:click={() => installJarvis(r)}>{act === 'install' ? 'Install' : 'Update to'} {r.latest}</button>
      {:else if jarvis.kind === 'none' && $releaseErrors[gameExe]}
        <button class="btn btn-sm btn-outline" on:click={() => checkRelease(gameExe, true)}>Check again</button>
      {/if}
      {#if jarvis.kind !== 'other'}
        {@const url = r?.html_url ?? JARVIS_RELEASES}
        <button class="btn btn-sm btn-outline" use:tip={url} on:click={() => openUrl(url)}>Jarvis GitHub</button>
      {/if}
    </div>
  {/if}

  {#if jarvis?.kind === 'jarvis' || (!server.is_local && pak)}
    <div class="row">
      <div class="row-text">
        <span class="row-name">Patch pak</span>
        {#if server.is_local}
          <span class="row-desc">From the local server</span>
        {:else if jarvis?.kind !== 'jarvis'}
          <span class="row-desc warn">Needs Jarvis</span>
        {/if}
      </div>
      {#if !server.is_local}
        <div class="row-control">
          <Dropdown label="Patch pak" value={pak} options={pakOptions(paks, pak)} onChange={pickPak} --dd-width="100%" />
        </div>
      {/if}
    </div>
  {/if}

  {#if error}<div class="setup-error">{error}</div>{/if}
  {#if launchError}<div class="setup-error">{launchError}</div>{/if}
</section>

<style>
  .setup {
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
  }
  .setup-title {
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
  .row-desc, .row-value {
    font-size: 12px;
    color: var(--text-2);
    user-select: text;
  }
  .row-value { color: var(--text-1); }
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
</style>
