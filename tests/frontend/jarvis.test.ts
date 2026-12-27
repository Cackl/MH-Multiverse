import { describe, it, expect } from 'vitest'
import { ADD_PAK, jarvisAction, jarvisLabel, pakOptions, releaseNote, withFirstPak, type JarvisRelease } from '../../src/lib/jarvis'

describe('jarvisLabel', () => {
  it('warns only when Jarvis will not run in this client', () => {
    expect(jarvisLabel({ kind: 'none' }, '1.52')).toEqual({ text: 'Not installed', warn: false })
    expect(jarvisLabel({ kind: 'other' }, '1.52').warn).toBe(true)
    expect(jarvisLabel({ kind: 'jarvis', target: '1.52', version: '1.0.0-96ff754' }, '1.52')).toEqual({ text: '1.0.0-96ff754, for 1.52', warn: false })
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
  it('names the site and size', () => {
    expect(releaseNote(r)).toBe('1.1.0 is on github.com/Crypto137/Jarvis (1.2 MB)')
    expect(releaseNote({ ...r, size: 812_001 })).toBe('1.1.0 is on github.com/Crypto137/Jarvis (813 KB)')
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
