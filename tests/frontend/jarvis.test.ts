import { describe, it, expect } from 'vitest'
import { jarvisLabel, patchPakError, withFirstPak, withSip } from '../../src/lib/jarvis'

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

describe('patchPakError', () => {
  it('matches the backend rule', () => {
    for (const ok of ['', 'patch.sip', 'Tahiti.SIP', 'my-server_2.sip']) expect(patchPakError(ok)).toBe('')
    for (const bad of ['.sip', 'patch', 'my patch.sip', 'patches/x.sip', '..\\x.sip', 'patch.sip.zip']) expect(patchPakError(bad)).not.toBe('')
  })
})

describe('withSip', () => {
  it('adds .sip only when missing', () => {
    expect(withSip(' patch ')).toBe('patch.sip')
    expect(withSip('Tahiti.SIP')).toBe('Tahiti.SIP')
    expect(withSip('')).toBe('')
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
