import { describe, it, expect, vi } from 'vitest'
import { get } from 'svelte/store'
import { ADD_PAK, changedDataPrompt, downloadOnce, formatSize, gameFilesPrompt, jarvisInstallPrompt, jarvisAction, jarvisLabel, manifestState, pakDownloads, pakOptions, serverFilesLabel, serverFilesPrompt, withFirstPak, type JarvisRelease, type PakCheck } from '../../src/lib/jarvis'

describe('jarvisLabel', () => {
  it('warns only when Jarvis will not run in this client', () => {
    expect(jarvisLabel({ kind: 'none' }, '1.52')).toEqual({ text: 'Not installed', warn: false })
    expect(jarvisLabel({ kind: 'other' }, '1.52').warn).toBe(true)
    expect(jarvisLabel({ kind: 'jarvis', target: '1.52', version: '1.0.0-96ff754' }, '1.52')).toEqual({ text: '1.0.0-96ff754', warn: false })
    expect(jarvisLabel({ kind: 'jarvis', target: '1.52', version: '1.0.0-96ff754' }, null)).toEqual({ text: '1.0.0-96ff754, for 1.52', warn: false })
    expect(jarvisLabel({ kind: 'jarvis', target: '1.48', version: null }, '1.52')).toEqual({ text: 'Installed, for 1.48, client is 1.52', warn: true })
    expect(jarvisLabel({ kind: 'jarvis', target: '1.48', version: null }, null).warn).toBe(false)
    expect(jarvisLabel({ kind: 'jarvis', target: null, version: null }, '1.52')).toEqual({ text: 'Installed', warn: false })
  })
})

describe('withFirstPak', () => {
  it('sets the first pak and keeps the rest', () => {
    expect(withFirstPak(undefined, 'a.sip')).toEqual(['a.sip'])
    expect(withFirstPak(undefined, '')).toEqual([])
    expect(withFirstPak(['old.sip', 'b.sip'], 'a.sip')).toEqual(['a.sip', 'b.sip'])
    expect(withFirstPak(['old.sip'], '')).toEqual([])
  })
})

describe('jarvisAction', () => {
  const r: JarvisRelease = { tag: '1.1.0', latest: '1.1.0', installed: '1.0.0', update_available: true, size: 1_234_567, html_url: '' }
  const j52 = { kind: 'jarvis', target: '1.52', version: '1.0.0-96ff754' } as const
  it('offers one button, naming a release only once it is known', () => {
    expect(jarvisAction({ kind: 'other' }, r, '1.52')).toBe(null)
    expect(jarvisAction({ kind: 'none' }, null, '1.52')).toBe(null)
    expect(jarvisAction({ kind: 'none' }, r, '1.52')).toBe('install')
    expect(jarvisAction(j52, r, '1.52')).toBe('update')
    expect(jarvisAction(j52, { ...r, update_available: false }, '1.52')).toBe('uninstall')
    expect(jarvisAction(j52, null, '1.52')).toBe('uninstall')
    expect(jarvisAction(j52, { ...r, update_available: false }, '1.48')).toBe('install')
  })
  it('sizes a download in MB or KB', () => {
    expect(formatSize(r.size)).toBe('1.2 MB')
    expect(formatSize(812_001)).toBe('813 KB')
  })
})

describe('pakOptions', () => {
  it('keeps a saved pak that has gone missing', () => {
    const values = (paks: string[], saved: string) => pakOptions(paks, saved).map(o => o.value)
    expect(values(['a.sip'], '')).toEqual(['', 'a.sip', ADD_PAK])
    expect(values(['a.sip'], 'a.sip')).toEqual(['', 'a.sip', ADD_PAK])
    expect(pakOptions(['a.sip'], 'gone.sip')[2]).toEqual({ value: 'gone.sip', label: 'gone.sip (not found)' })
  })
})

describe('downloadOnce', () => {
  const done: PakCheck = { have: 5, site: 'example.com', file: 'patch.sip', size: 5, crc32: 7, current: true, error: null }

  it('joins a running download of the same pak, and starts again after it', async () => {
    let finish = (_: PakCheck) => {}
    const start = vi.fn(() => new Promise<PakCheck>(r => { finish = r }))
    const first = downloadOnce('a', start)
    const second = downloadOnce('a', start)
    expect(start).toHaveBeenCalledTimes(1)
    downloadOnce('b', () => Promise.resolve(done))
    finish(done)
    expect(await first).toBe(done)
    expect(await second).toBe(done)
    expect(get(pakDownloads)).toEqual({})
    downloadOnce('a', start)
    expect(start).toHaveBeenCalledTimes(2)
    finish(done)
  })

  it('clears a failed download, so it can be tried again', async () => {
    await expect(downloadOnce('a', () => Promise.reject('no'))).rejects.toBe('no')
    expect(get(pakDownloads)).toEqual({})
  })
})

describe('manifestState', () => {
  const c: PakCheck = { have: null, site: 'example.com', file: 'patch.sip', size: 1_200_000, crc32: 7, current: false, error: null }
  it('offers Download for a missing or changed pak only', () => {
    expect(manifestState(c)).toEqual({ text: "patch.sip isn't downloaded", warn: true, download: true })
    expect(manifestState({ ...c, have: 5 }).text).toBe('example.com has a new patch.sip')
    expect(manifestState({ ...c, have: 5, current: true })).toEqual({ text: 'patch.sip from example.com is up to date', warn: false, download: false })
  })
  it('says Launch keeps the old copy when the manifest is unreachable', () => {
    expect(manifestState({ ...c, error: "Can't reach example.com." }).download).toBe(false)
    expect(manifestState({ ...c, have: 5, error: "Can't reach example.com." }).text).toBe("Can't reach example.com. Launch uses the copy you have.")
  })
})

describe('serverFilesLabel', () => {
  it('names a few files and counts many', () => {
    const s = (outdated: string[]) => serverFilesLabel({ outdated, page: null, site: '' })
    expect(s([])).toEqual({ text: 'Up to date', warn: false })
    expect(s(['a.dll', 'b.dll'])).toEqual({ text: 'Missing or different: a.dll, b.dll', warn: true })
    expect(s(['a', 'b', 'c', 'd']).text).toBe('Missing or different: 4 files')
  })
})

describe('serverFilesPrompt', () => {
  it('names each file, the server and its download page', () => {
    const s = { outdated: ['dinput8.dll', 'TbuePlugin.dll'], page: 'https://example.com/r', site: 'example.com' }
    expect(serverFilesPrompt(s, 'Tahiti').message).toBe(
      "Missing or different from Tahiti's list:\n- `dinput8.dll`\n- `TbuePlugin.dll`\n\nThe server may refuse your login. Its files are at `https://example.com/r`")
    expect(serverFilesPrompt({ ...s, page: null }, 'Tahiti').message).toMatch(/refuse your login\.$/)
  })
})

describe('changedDataPrompt', () => {
  it('names the files and the server', () => {
    const p = changedDataPrompt(['Calligraphy.sip'], 'Tahiti')
    expect(p.message).toMatch(/^Not the game's original files:\n- `Calligraphy\.sip`\n\nTahiti may refuse your login\./)
    expect(p.message).not.toMatch(/[;\u2014]/)
  })
})

describe('gameFilesPrompt', () => {
  it('lists new and changed files apart, with what each one is', () => {
    const one = gameFilesPrompt([{ file: 'dinput8.dll', sha256: 'a', changed: false, note: 'labelled Jarvis 1.0.0-96ff754' }])
    expect(one.title).toBe('New File Found')
    expect(one.message).toMatch(/^New:\n- `dinput8\.dll` \(labelled Jarvis 1\.0\.0-96ff754\)\n\nMultiverse didn't add or update this file\./)
    expect(one.note).toContain('can do anything the game can')
    const two = gameFilesPrompt([
      { file: 'dinput8.dll', sha256: 'a', changed: true, note: 'not Jarvis' },
      { file: 'Plugins/x.dll', sha256: 'b', changed: false, note: '' },
    ])
    expect(two.title).toBe('New and Changed Files Found')
    expect(two.message).toMatch(/^New:\n- `Plugins\\x\.dll`\n\nChanged:\n- `dinput8\.dll` \(not Jarvis\)\n\nMultiverse didn't add or update these files/)
    expect(gameFilesPrompt([{ file: 'dinput8.dll', sha256: 'a', changed: true, note: '' }]).title).toBe('Changed File Found')
    expect(two.message + two.note).not.toMatch(/[;\u2014]/)
  })
})

describe('jarvisInstallPrompt', () => {
  const r: JarvisRelease = { tag: '1.0.0', latest: '1.0.0', installed: null, update_available: false, size: 1_300_000, html_url: '' }
  it('names the file, the site and the folder, and warns when it replaces a Jarvis', () => {
    const p = jarvisInstallPrompt(r, 'D:\\MHO\\UnrealEngine3\\Binaries\\Win64\\MarvelHeroesOmega.exe', false)
    expect(p.title).toBe('Install Jarvis 1.0.0?')
    expect(p.message).toContain('`https://github.com/Crypto137/Jarvis`')
    expect(p.message).toContain('Puts `dinput8.dll` in `D:\\MHO\\UnrealEngine3\\Binaries\\Win64`')
    expect(p.note).toBeUndefined()
    expect(p.message).not.toMatch(/[;\u2014]/)
    const update = jarvisInstallPrompt(r, 'C:/g/x.exe', true)
    expect(update.title).toBe('Update Jarvis to 1.0.0?')
    expect(update.note).toBe("Some servers only accept certain Jarvis versions. Check that your server accepts 1.0.0 before updating.")
    expect(update.note).not.toMatch(/[;\u2014]/)
  })
})
