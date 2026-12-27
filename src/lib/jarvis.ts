/** What `jarvis_status` finds beside a client exe. */
export type JarvisStatus =
  | { kind: 'none' }
  | { kind: 'other' }
  | { kind: 'jarvis', target: string | null, version: string | null }

/** The Jarvis line on a linked version. `warn` when Jarvis won't run in this client. */
export function jarvisLabel(s: JarvisStatus, client: string | null): { text: string, warn: boolean } {
  if (s.kind === 'none') return { text: 'Not installed', warn: false }
  if (s.kind === 'other') return { text: 'Another dinput8.dll is in the client folder', warn: true }
  const name = s.version ?? 'Installed'
  if (!s.target) return { text: name, warn: false }
  if (client && client !== s.target) return { text: `${name}, for ${s.target}, client is ${client}`, warn: true }
  return { text: `${name}, for ${s.target}`, warn: false }
}

/** Adds .sip to a typed patch pak name that lacks it. */
export function withSip(name: string): string {
  const n = name.trim()
  return !n || /\.sip$/i.test(n) ? n : `${n}.sip`
}

/** Same rule as `check_pak_name` in jarvis.rs: a .sip file name, no spaces or folders. '' is fine. */
export function patchPakError(name: string): string {
  if (!name) return ''
  if (/[\s/\\]/.test(name)) return "The patch pak name can't have spaces or folders."
  if (!/^.+\.sip$/i.test(name)) return 'The patch pak name must be a .sip file name.'
  return ''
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

/** The one Jarvis button on a game install. Install and Update need the release, so the button can name it.
 *  A Jarvis for another client build gets Install, which puts in the build for this client. */
export function jarvisAction(s: JarvisStatus, r: JarvisRelease | null, client: string | null): 'install' | 'update' | 'uninstall' | null {
  if (s.kind === 'other') return null
  if (s.kind === 'none') return r ? 'install' : null
  if (r && s.target && client && s.target !== client) return 'install'
  return r?.update_available ? 'update' : 'uninstall'
}

/** Where a download comes from and how big it is, for the Jarvis row. */
export function releaseNote(r: JarvisRelease): string {
  const size = r.size >= 1e6 ? `${(r.size / 1e6).toFixed(1)} MB` : `${Math.ceil(r.size / 1e3)} KB`
  return `${r.latest} is on github.com/Crypto137/Jarvis (${size})`
}
