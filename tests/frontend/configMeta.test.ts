import { describe, it, expect } from 'vitest'
import { CONFIG_SCHEMA, changedValues, editedPages, fieldError, fieldPlace, fieldsFor, otherSettings, searchConfig, type Field, type SubSection } from '../../src/lib/configMeta'

describe('fieldsFor', () => {
  const progression = CONFIG_SCHEMA.find(p => p.id === 'gameplay')!.subsections!.flatMap(s => s.fields)
  const keys = (hasInfinity: boolean) => fieldsFor(progression, hasInfinity).map(f => f.key)

  it('hides Infinity and Difficulty choice without the Infinity system', () => {
    expect(keys(false)).not.toContain('InfinitySystemEnabled')
    expect(keys(false)).not.toContain('IsDifficultySliderEnabled')
    expect(keys(false)).toContain('TeamUpSystemEnabled')
    expect(keys(false)).toHaveLength(progression.length - 2)
  })

  it('shows every field with it', () => {
    expect(keys(true)).toEqual(progression.map(f => f.key))
  })
})

describe('otherSettings', () => {
  it('lists keys no page shows, sorted and grouped by section, with switches for true/false', () => {
    const defaults = {
      GameOptions: { OrbisTrophiesEnabled: 'true', TeamUpSystemEnabled: 'true' },
      Frontend: { Port: '4306' },
    }
    const values = {
      GameOptions: { OrbisTrophiesEnabled: 'false', TeamUpSystemEnabled: 'true' },
      Frontend: { Port: '4306' },
      Zeta: { NewKey: '1.0', AFlag: 'False' },
    }
    const descriptions = { GameOptions: { OrbisTrophiesEnabled: 'PS4 trophies.' } }

    expect(otherSettings(values, defaults, descriptions)).toEqual([
      { title: 'GameOptions', fields: [
        { key: 'OrbisTrophiesEnabled', section: 'GameOptions', label: 'OrbisTrophiesEnabled', type: 'bool', description: 'PS4 trophies.' },
      ] },
      { title: 'Zeta', fields: [
        { key: 'AFlag', section: 'Zeta', label: 'AFlag', type: 'bool', description: '' },
        { key: 'NewKey', section: 'Zeta', label: 'NewKey', type: 'string', description: '' },
      ] },
    ])
  })
})

describe('changedValues', () => {
  const saved = { Frontend: { Port: '4306', BindIP: '127.0.0.1' }, Logging: { EnableFile: 'false' } }

  it('is empty when nothing changed', () => {
    expect(changedValues(structuredClone(saved), saved)).toEqual({})
  })

  it('keeps an edit on one page while another page is edited', () => {
    const values = structuredClone(saved)
    values.Frontend.Port = '4307'
    values.Logging.EnableFile = 'true'
    expect(changedValues(values, saved)).toEqual({ Frontend: { Port: '4307' }, Logging: { EnableFile: 'true' } })
  })

  it('treats a key missing from the saved file as blank', () => {
    expect(changedValues({ Leaderboards: { AutoSave: '' } }, saved)).toEqual({})
    expect(changedValues({ Leaderboards: { AutoSave: '5' } }, saved)).toEqual({ Leaderboards: { AutoSave: '5' } })
  })
})

describe('fieldError', () => {
  const all = CONFIG_SCHEMA.flatMap(p => [...(p.fields ?? []), ...(p.subsections ?? []).flatMap(s => s.fields)])
  const get = (id: string) => all.find(f => `${f.section}.${f.key}` === id)!
  const burst = get('WebFrontend.LoginRateLimitBurst')
  const port = get('Frontend.Port')
  const loot = get('CustomGameOptions.LootSpawnGridCellRadius')
  const bindIp = get('Frontend.BindIP')

  it('takes whole numbers for int fields and rejects decimals and blanks', () => {
    expect(fieldError(burst, '5')).toBeNull()
    expect(fieldError(burst, '12.5')).toBe('Enter a whole number')
    expect(fieldError(burst, '')).toBe('Enter a whole number')
    expect(fieldError(burst, '1')).toBe('Enter a number of at least 2')
  })

  it('takes decimals for float fields but not blanks', () => {
    expect(fieldError(loot, '20.5')).toBeNull()
    expect(fieldError(loot, '')).toBe('Enter a number')
    expect(fieldError(loot, '200')).toBe('Enter a number from 16 to 128')
  })

  it('keeps ports in 1 to 65535', () => {
    expect(fieldError(port, '4306')).toBeNull()
    expect(fieldError(port, '0')).toBe('Enter a number from 1 to 65535')
    expect(fieldError(port, '65536')).toBe('Enter a number from 1 to 65535')
  })

  it('takes only an IP address for Bind IP', () => {
    for (const ok of ['127.0.0.1', '0.0.0.0', '::', '::1', 'fe80::1']) expect(fieldError(bindIp, ok)).toBeNull()
    for (const bad of ['localhost', '256.1.1.1', '1.2.3', '']) expect(fieldError(bindIp, bad)).toBe('Enter an IP address like 127.0.0.1')
  })

  it('leaves text fields alone', () => {
    expect(fieldError({ key: 'X', section: 'S', type: 'string', label: 'X', description: '' } as Field, '')).toBeNull()
  })

  it('marks every integer the server reads as int', () => {
    const ints = [
      'Frontend.Port', 'WebFrontend.Port', 'Frontend.ReceiveTimeoutMS',
      'WebFrontend.LoginRateLimitCostMS', 'WebFrontend.LoginRateLimitBurst',
      'PlayerManager.ServerCapacity', 'PlayerManager.MaxLoginQueueClients', 'GameInstance.NumWorkerThreads',
      'SQLiteDBManager.MaxBackupNumber', 'SQLiteDBManager.BackupIntervalMinutes',
      'JsonDBManager.MaxBackupNumber', 'JsonDBManager.BackupIntervalMinutes',
      'Leaderboards.AutoSaveIntervalMinutes', 'CustomGameOptions.AutosaveIntervalMinutes',
      'GameOptions.GiftingAccountAgeInDaysRequired', 'GameOptions.GiftingAvatarLevelRequired', 'GameOptions.GiftingLoginCountRequired',
      'MTXStore.GazillioniteBalanceForNewAccounts', 'MTXStore.ESToGazillioniteConversionStep',
      'MTXStore.GiftingOmegaLevelRequired', 'MTXStore.GiftingInfinityLevelRequired',
    ]
    for (const id of ints) expect(get(id)?.int, id).toBe(true)
  })
})

describe('searchConfig', () => {
  const titles = (q: string, inf = true, other: SubSection[] = []) => searchConfig(q, inf, other).map(g => g.title)

  it('finds both Port fields, grouped by page and group', () => {
    const groups = searchConfig('port', true, [])
    expect(groups.map(g => g.title)).toEqual(expect.arrayContaining(['Network › Game server', 'Network › Web frontend']))
    expect(groups.find(g => g.title === 'Network › Web frontend')!.fields.map(f => f.key)).toContain('Port')
  })

  it('matches the INI key, description and group title, needing every word', () => {
    expect(searchConfig('EnableDashboard', true, [])[0].fields.map(f => f.key)).toEqual(['EnableDashboard'])
    expect(titles('listens on all network interfaces')).toEqual(['Network › Game server'])
    expect(searchConfig('web frontend', true, []).find(g => g.title === 'Network › Web frontend')!.fields.length)
      .toBe(CONFIG_SCHEMA[0].subsections!.find(s => s.title === 'Web frontend')!.fields.length)
    expect(titles('port zzz')).toEqual([])
  })

  it('includes All settings and drops fields the version hides', () => {
    const other = [{ title: 'GameOptions', fields: [{ key: 'OrbisTrophiesEnabled', section: 'GameOptions', type: 'bool', label: 'OrbisTrophiesEnabled', description: '' } as Field] }]
    expect(titles('orbis', true, other)).toEqual(['All settings › GameOptions'])
    expect(titles('InfinitySystemEnabled', true)).toHaveLength(1)
    expect(titles('InfinitySystemEnabled', false)).toEqual([])
  })

  it('gives nothing for a blank query', () => {
    expect(searchConfig('   ', true, [])).toEqual([])
  })
})

describe('editedPages', () => {
  it('names the page each change is on, All settings for keys no page shows', () => {
    expect([...editedPages({ Frontend: { Port: '1' }, WebFrontend: { Port: '2' }, GameOptions: { OrbisTrophiesEnabled: 'false' } })].sort())
      .toEqual(['all', 'network'])
    expect(editedPages({}).size).toBe(0)
  })
})

describe('fieldPlace', () => {
  it('names label and group, so the two Port fields differ', () => {
    const port = (section: string) => ({ key: 'Port', section, type: 'number', label: 'Port', description: '' } as Field)
    expect(fieldPlace(port('Frontend'))).toBe('Port (Game server)')
    expect(fieldPlace(port('WebFrontend'))).toBe('Port (Web frontend)')
    expect(fieldPlace(port('Zeta'))).toBe('Port (Zeta)')
  })

  it('relies on group titles being unique across pages', () => {
    const titles = CONFIG_SCHEMA.flatMap(p => (p.subsections ?? []).map(s => s.title))
    expect(new Set(titles).size).toBe(titles.length)
  })
})
