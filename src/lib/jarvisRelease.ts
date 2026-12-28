import { writable, get, type Writable } from 'svelte/store'
import { invoke } from '@tauri-apps/api/core'
import { jarvisInstallPrompt, type JarvisRelease, type JarvisStatus } from './jarvis'
import { askConfirm } from './store'

// The latest Jarvis release by client exe path, shared by Game installs and the Launch card.
// One GitHub check per client per app session (unauthenticated GitHub calls are limited).
// A failed check stays failed until Check again. Downloads happen only in installRelease, from a click.
export const releases = writable<Record<string, JarvisRelease>>({})
export const releaseErrors = writable<Record<string, string>>({})
export const checking = writable<Record<string, boolean>>({})

const set = <T>(store: Writable<Record<string, T>>, key: string, value: T) =>
  store.update(m => ({ ...m, [key]: value }))

export async function checkRelease(gameExe: string, again = false) {
  if (!gameExe || get(checking)[gameExe]) return
  if (!again && (gameExe in get(releases) || gameExe in get(releaseErrors))) return
  set(checking, gameExe, true)
  try {
    set(releases, gameExe, await invoke<JarvisRelease>('check_jarvis_release', { gameExe }))
    releaseErrors.update(m => { const { [gameExe]: _, ...rest } = m; return rest })
  } catch (e) {
    set(releaseErrors, gameExe, String(e))
  }
  set(checking, gameExe, false)
}

/** Asks before a Jarvis download, naming the file, the site and the folder. `replacing` when the folder has a Jarvis already. */
export function confirmInstall(gameExe: string, r: JarvisRelease, replacing: boolean): Promise<boolean> {
  return askConfirm({ ...jarvisInstallPrompt(r, gameExe, replacing), okLabel: replacing ? 'Update' : 'Install', cancelLabel: 'Cancel', okClass: 'btn-accent' })
}

/** Installs release `r` for this client, after `confirmInstall`. `version` is the install's, for a client whose own can't be detected. */
export async function installRelease(gameExe: string, version: string, r: JarvisRelease): Promise<JarvisStatus> {
  const s = await invoke<JarvisStatus>('install_jarvis_release', { gameExe, version, tag: r.tag })
  set(releases, gameExe, { ...r, installed: r.latest, update_available: false })
  return s
}

export function markUninstalled(gameExe: string) {
  const r = get(releases)[gameExe]
  if (r) set(releases, gameExe, { ...r, installed: null, update_available: false })
}
