// Pasting into Host / IP in Add Server. A website or SiteConfig URL becomes its host (and HTTPS from the
// scheme), and a mhmultiverse://add-server?name=&host=&https=1 link fills in host, HTTPS, name, client version
// pak manifest link and file list link. Only name, host, https, version, manifest and files are read from a link. Email, password and
// anything else are ignored.

export interface PastedHost {
  host: string
  https?: boolean
  name?: string
  /** Client version from a server link, one of the versions Multiverse can link. */
  version?: string
  /** Pak manifest link from a server link, HTTPS only. */
  manifest?: string
  /** File list link from a server link, HTTPS only. */
  files?: string
}

const HOST_RE = /^[A-Za-z0-9.-]{1,253}(:\d{1,5})?$/
const MAX_NAME = 64
const VERSIONS = ['1.48', '1.52', '1.53']

/** What to put in the form for a paste into Host, or null to paste the text as is. */
export function parsePastedHost(text: string): PastedHost | null {
  const t = text.trim()
  if (!t.includes('/')) return null
  let url: URL
  try { url = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(t) ? t : `http://${t}`) } catch { return null }
  const scheme = /^[a-z][a-z0-9+.-]*:\/\//i.test(t) ? url.protocol : null

  if (scheme === 'mhmultiverse:') {
    if (url.hostname !== 'add-server') return null
    const host = (url.searchParams.get('host') ?? '').trim()
    if (!HOST_RE.test(host)) return null
    // Control characters out, so a crafted name can't hide text in the field.
    const name = (url.searchParams.get('name') ?? '').replace(/[\p{Cc}\p{Cf}]/gu, '').trim().slice(0, MAX_NAME)
    const version = url.searchParams.get('version') ?? ''
    const manifest = (url.searchParams.get('manifest') ?? '').trim()
    const files = (url.searchParams.get('files') ?? '').trim()
    return {
      host,
      https: ['1', 'true'].includes(url.searchParams.get('https') ?? ''),
      ...(name && { name }),
      ...(VERSIONS.includes(version) && { version }),
      ...(isHttpsLink(manifest) && { manifest }),
      ...(isHttpsLink(files) && { files }),
    }
  }
  if (scheme && scheme !== 'http:' && scheme !== 'https:') return null
  if (!HOST_RE.test(url.host)) return null
  // A bare "host/path" says nothing about HTTPS, so the checkbox is left alone.
  return scheme ? { host: url.host, https: scheme === 'https:' } : { host: url.host }
}

function isHttpsLink(link: string): boolean {
  if (link.length > 2048 || /[\p{Cc}\p{Cf}\s]/u.test(link)) return false
  try { return new URL(link).protocol === 'https:' } catch { return false }
}
