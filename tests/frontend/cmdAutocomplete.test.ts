import { describe, it, expect } from 'vitest'
import { acUpdate, acComplete, acKey } from '../../src/lib/cmdAutocomplete'

const cmds = [
  { f: '!account ban', a: '[email]', d: 'Ban.' },
  { f: '!account create', a: '[email] [name] [pw]', d: 'Create.' },
  { f: '!server status', a: '', d: 'Status.' },
]

describe('cmdAutocomplete', () => {
  it('hides on empty or a bare prefix', () => {
    expect(acUpdate(cmds, '').visible).toBe(false)
    expect(acUpdate(cmds, '!').visible).toBe(false)
  })

  it('suggests by case-insensitive prefix', () => {
    const s = acUpdate(cmds, '!ACC')
    expect(s.suggs.map(c => c.f)).toEqual(['!account ban', '!account create'])
    expect(s.visible).toBe(true)
    expect(acUpdate(cmds, '!zzz').visible).toBe(false)
  })

  it('resolves a full command, with or without arguments', () => {
    expect(acUpdate(cmds, '!account ban').resolved?.f).toBe('!account ban')
    expect(acUpdate(cmds, '!account ban a@b.co').resolved?.f).toBe('!account ban')
  })

  it('completes with a trailing space only when the command takes arguments', () => {
    expect(acComplete(cmds, cmds[0]).text).toBe('!account ban ')
    expect(acComplete(cmds, cmds[2]).text).toBe('!server status')
  })

  it('Tab extends to the common prefix, then selects, then completes', () => {
    let s = acKey(cmds, acUpdate(cmds, '!a'), 'Tab')!
    expect(s.text).toBe('!account ')
    s = acKey(cmds, s, 'Tab')!
    expect(s.sel).toBe(0)
    s = acKey(cmds, s, 'ArrowDown')!
    s = acKey(cmds, s, 'Tab')!
    expect(s.text).toBe('!account create ')
    expect(s.resolved?.f).toBe('!account create')
  })

  it('Tab completes an arrow selection before extending the common prefix', () => {
    const s = acKey(cmds, acUpdate(cmds, '!a'), 'ArrowDown')!
    const t = acKey(cmds, acKey(cmds, s, 'ArrowDown')!, 'Tab')!
    expect(t.text).toBe('!account create ')
  })

  it('Tab with one match completes it', () => {
    expect(acKey(cmds, acUpdate(cmds, '!s'), 'Tab')!.text).toBe('!server status')
  })

  it('arrows clamp to the list', () => {
    let s = acUpdate(cmds, '!account')
    s = acKey(cmds, s, 'ArrowUp')!
    expect(s.sel).toBe(-1)
    s = acKey(cmds, acKey(cmds, acKey(cmds, s, 'ArrowDown')!, 'ArrowDown')!, 'ArrowDown')!
    expect(s.sel).toBe(1)
  })

  it('Enter completes a selected suggestion, otherwise falls through to submit', () => {
    const sel = { ...acUpdate(cmds, '!account'), sel: 1 }
    expect(acKey(cmds, sel, 'Enter')!.text).toBe('!account create ')
    expect(acKey(cmds, acUpdate(cmds, '!account'), 'Enter')).toBeNull()
    expect(acKey(cmds, acUpdate(cmds, '!server status'), 'Enter')).toBeNull()
  })

  it('Escape hides the panel and other keys pass through', () => {
    expect(acKey(cmds, acUpdate(cmds, '!account'), 'Escape')!.visible).toBe(false)
    expect(acKey(cmds, acUpdate(cmds, '!account'), 'a')).toBeNull()
  })
})
