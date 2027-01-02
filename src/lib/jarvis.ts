import { writable, get } from 'svelte/store'

/** What `jarvis_status` finds beside a client exe. */
export type JarvisStatus =
  | { kind: 'none' }
  | { kind: 'other' }
  | { kind: 'jarvis', target: string | null, version: string | null }

/** The Jarvis line on a linked version. `warn` when Jarvis won't run in this client. The build it targets
 *  shows only when it differs from the client or the client's version wasn't detected, since the client's
 *  version shows beside it. */
export function jarvisLabel(s: JarvisStatus, client: string | null): { text: string, warn: boolean } {
  if (s.kind === 'none') return { text: 'Not installed', warn: false }
  if (s.kind === 'other') return { text: 'Another dinput8.dll is in the client folder', warn: true }
  const name = s.version ?? 'Installed'
  if (!s.target) return { text: name, warn: false }
  if (client && client !== s.target) return { text: `${name}, for ${s.target}, client is ${client}`, warn: true }
  return { text: client ? name : `${name}, for ${s.target}`, warn: false }
}

/** The saved list with the first entry set to `first`. Later entries are kept for a version that loads more than one. */
export function withFirstPak(saved: string[] | undefined, first: string): string[] {
  const rest = (saved ?? []).slice(1)
  return first ? [first, ...rest] : rest
}

/** What `check_jarvis_release` returns: the latest release on github.com/Crypto137/Jarvis. */
export interface JarvisRelease {
  tag: string
  latest: string
  installed: string | null
  update_available: boolean
  size: number
  html_url: string
}

/** The dialog before a Jarvis download. `replacing` when the folder already has a Jarvis. */
export function jarvisInstallPrompt(r: JarvisRelease, gameExe: string, replacing: boolean): { title: string, message: string, note?: string } {
  const folder = gameExe.replace(/[\\/][^\\/]*$/, '')
  return {
    title: replacing ? `Update Jarvis to ${r.latest}?` : `Install Jarvis ${r.latest}?`,
    message: `Downloads Jarvis ${r.latest} (${formatSize(r.size)}) from \`https://github.com/Crypto137/Jarvis\` and checks it against GitHub's sha256.\n\n` +
      `${replacing ? 'Replaces' : 'Puts'} \`dinput8.dll\` in \`${folder}\``,
    note: replacing ? `Some servers only accept certain Jarvis versions. Check that your server accepts ${r.latest} before updating.` : undefined,
  }
}

/** The one Jarvis button on a game install. Install and Update need the release, so the button can name it.
 *  A Jarvis for another client build gets Install, which puts in the build for this client. */
export function jarvisAction(s: JarvisStatus, r: JarvisRelease | null, client: string | null): 'install' | 'update' | 'uninstall' | null {
  if (s.kind === 'other') return null
  if (s.kind === 'none') return r ? 'install' : null
  if (r && s.target && client && s.target !== client) return 'install'
  return r?.update_available ? 'update' : 'uninstall'
}

/** What Jarvis is, for Get Started and the Game installs tooltip. */
export const JARVIS_ABOUT = "Jarvis is a code extension mod by Crypto137 for the client, required by some servers. It extends the game's modding capabilities, improves compatibility with modern hardware, and fixes various bugs."

export function formatSize(bytes: number): string {
  return bytes >= 1e6 ? `${(bytes / 1e6).toFixed(1)} MB` : `${Math.ceil(bytes / 1e3)} KB`
}

/** What `check_pak_manifest` returns for a profile with a manifest link. */
export interface PakCheck {
  /** Size of this server's copy in the client, null when there is none. */
  have: number | null
  site: string
  file: string
  size: number
  crc32: number
  current: boolean
  error: string | null
}

/** Pak downloads still running, by link and game exe. Kept here since a server switch rebuilds the Profile card. */
export const pakDownloads = writable<Record<string, Promise<PakCheck>>>({})

/** Starts a pak download, or joins the one already running for `key`. */
export function downloadOnce(key: string, start: () => Promise<PakCheck>): Promise<PakCheck> {
  const running = get(pakDownloads)[key]
  if (running) return running
  const run = start().finally(() => pakDownloads.update(({ [key]: _, ...rest }) => rest))
  pakDownloads.update(d => ({ ...d, [key]: run }))
  return run
}

/** The patch pak row for a profile with a manifest link. `download` when the Download button shows. */
export function manifestState(c: PakCheck): { text: string, warn: boolean, download: boolean } {
  if (c.error) return { text: c.have === null ? c.error : `${c.error.replace(/\.?$/, '.')} Launch uses the copy you have.`, warn: true, download: false }
  if (c.current) return { text: `${c.file} from ${c.site} is up to date`, warn: false, download: false }
  if (c.have === null) return { text: `${c.file} isn't downloaded`, warn: true, download: true }
  return { text: `${c.site} has a new ${c.file}`, warn: true, download: true }
}

/** What `check_server_files` returns for a server that lists its Jarvis, plugins and screens. */
export interface ServerFiles {
  outdated: string[]
  page: string | null
  site: string
}

/** The Server files row. */
export function serverFilesLabel(s: ServerFiles): { text: string, warn: boolean } {
  if (!s.outdated.length) return { text: 'Up to date', warn: false }
  const names = s.outdated.length > 3 ? `${s.outdated.length} files` : s.outdated.join(', ')
  return { text: `Missing or different: ${names}`, warn: true }
}

/** The question before a launch with files that don't match the server's list. */
export function serverFilesPrompt(s: ServerFiles, server: string): { title: string, message: string, okLabel: string, cancelLabel: string } {
  return {
    title: 'Launch with different files?',
    message: `Missing or different from ${server}'s list:\n${s.outdated.map(f => `- \`${f}\``).join('\n')}\n\n` +
      `The server may refuse your login.${s.page ? ` Its files are at \`${s.page}\`` : ''}`,
    okLabel: 'Launch anyway',
    cancelLabel: 'Cancel',
  }
}

/** The question before a launch with Calligraphy.sip or mu_cdata.sip edited. */
export function changedDataPrompt(files: string[], server: string): { title: string, message: string, okLabel: string, cancelLabel: string } {
  return {
    title: 'Launch with changed game data?',
    message: `Not the game's original files:\n${files.map(f => `- \`${f}\``).join('\n')}\n\n` +
      `${server} may refuse your login. To restore them on Steam, verify the game's files. Otherwise copy them from a clean install.`,
    okLabel: 'Launch anyway',
    cancelLabel: 'Cancel',
  }
}

/** The patch pak dropdown's value for "Add a file...". Can't clash with a pak, which must end in .sip. */
export const ADD_PAK = 'add-file'

/** None, the paks in the game's Data/Game, the saved pak if it has gone missing, then Add a file. */
export function pakOptions(paks: string[], saved: string): { value: string, label: string }[] {
  const missing = saved && !paks.some(p => p === saved) ? [{ value: saved, label: `${saved} (not found)` }] : []
  return [
    { value: '', label: 'None' },
    ...paks.map(p => ({ value: p, label: p })),
    ...missing,
    { value: ADD_PAK, label: 'Add a file...' },
  ]
}

/** What `check_game_files` returns: a DLL the game loads that the player hasn't allowed, or that changed since. */
export interface GameFile {
  /** Relative to the game exe's folder, with forward slashes. */
  file: string
  sha256: string
  changed: boolean
  /** "labelled Jarvis 1.0.0-96ff754", "not Jarvis", or empty. */
  note: string
}

/** The Launch dialog for game files the player hasn't allowed, new ones and changed ones listed apart. */
export function gameFilesPrompt(files: GameFile[]): { title: string, message: string, note: string } {
  const one = files.length === 1
  const fresh = files.filter(f => !f.changed)
  const changed = files.filter(f => f.changed)
  const list = (fs: GameFile[]) => fs.map(f => `- \`${f.file.replace(/\//g, '\\')}\`${f.note ? ` (${f.note})` : ''}`).join('\n')
  const sections = [fresh.length ? `New:\n${list(fresh)}` : '', changed.length ? `Changed:\n${list(changed)}` : ''].filter(Boolean)
  const what = !changed.length ? 'New' : !fresh.length ? 'Changed' : 'New and Changed'
  return {
    title: `${what} ${one ? 'File' : 'Files'} Found`,
    message: `${sections.join('\n\n')}\n\nMultiverse didn't add or update ${one ? 'this file' : 'these files'}. Allow only if you trust where ${one ? 'it' : 'they'} came from.`,
    note: `The game loads ${one ? 'this file' : 'these files'} at start, and ${one ? 'it' : 'they'} can do anything the game can on this PC.`,
  }
}

/** Jarvis's releases page, for the GitHub button before a release has been checked. */
export const JARVIS_RELEASES = 'https://github.com/Crypto137/Jarvis/releases'
