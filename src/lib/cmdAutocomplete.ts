// Command autocomplete shared by the Server tab console and Config > Console presets.
// Each call returns the next state. The panel copies `text` back into its input.

import type { Cmd } from './serverCommands'

export interface Ac {
  text: string
  suggs: Cmd[]
  resolved: Cmd | null
  sel: number
  visible: boolean
}

function lcp(strs: string[]): string {
  if (!strs.length) return ''
  let p = strs[0]
  for (let i = 1; i < strs.length; i++) {
    while (!strs[i].startsWith(p)) p = p.slice(0, -1)
    if (!p) return ''
  }
  return p
}

export function acUpdate(cmds: Cmd[], text: string): Ac {
  if (!text || text === '!') return { text, suggs: [], resolved: null, sel: -1, visible: false }
  const lo = text.toLowerCase()
  const resolved = cmds.find(c => lo === c.f || lo.startsWith(c.f + ' ')) ?? null
  if (resolved) return { text, suggs: [], resolved, sel: -1, visible: true }
  const suggs = cmds.filter(c => c.f.startsWith(lo))
  return { text, suggs, resolved: null, sel: -1, visible: suggs.length > 0 }
}

export function acComplete(cmds: Cmd[], c: Cmd): Ac {
  return acUpdate(cmds, c.f + (c.a ? ' ' : ''))
}

/** Tab, Escape and the arrow keys. Returns the next state, or null when the key isn't ours
 *  (Enter with nothing selected means submit). */
export function acKey(cmds: Cmd[], s: Ac, key: string): Ac | null {
  const picking = s.sel >= 0 && !s.resolved
  if (key === 'Enter') return picking ? acComplete(cmds, s.suggs[s.sel]) : null
  if (key === 'Escape') return { ...s, resolved: null, sel: -1, visible: false }
  if (key === 'Tab') {
    if (s.resolved || !s.suggs.length) return s
    if (picking) return acComplete(cmds, s.suggs[s.sel])
    const prefix = lcp(s.suggs.map(c => c.f))
    if (prefix.length > s.text.length) {
      return s.suggs.length === 1 ? acComplete(cmds, s.suggs[0]) : acUpdate(cmds, prefix)
    }
    return { ...s, sel: 0 }
  }
  if (s.resolved || !s.visible) return null
  if (key === 'ArrowDown') return { ...s, sel: Math.min(s.sel + 1, s.suggs.length - 1) }
  if (key === 'ArrowUp') return { ...s, sel: Math.max(s.sel - 1, -1) }
  return null
}
