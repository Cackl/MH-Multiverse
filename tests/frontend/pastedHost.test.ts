import { describe, it, expect } from 'vitest'
import { parsePastedHost } from '../../src/lib/pastedHost'

describe('parsePastedHost', () => {
  it('leaves a bare host to paste as is', () => {
    expect(parsePastedHost('mhtahiti.com')).toBeNull()
    expect(parsePastedHost('10.0.0.5:8080')).toBeNull()
  })

  it('takes host and HTTPS from a website URL', () => {
    expect(parsePastedHost('https://mhtahiti.com/')).toEqual({ host: 'mhtahiti.com', https: true })
    expect(parsePastedHost(' http://MHTahiti.com:8080/SiteConfig.xml?x=1 \r\n')).toEqual({ host: 'mhtahiti.com:8080', https: false })
  })

  it('strips the path from a host without a scheme and leaves HTTPS alone', () => {
    expect(parsePastedHost('mhtahiti.com/SiteConfig.xml')).toEqual({ host: 'mhtahiti.com' })
  })

  it('reads host, HTTPS and name from a server link', () => {
    expect(parsePastedHost('mhmultiverse://add-server?name=My%20Server&host=mh.example.com:8443&https=1'))
      .toEqual({ name: 'My Server', host: 'mh.example.com:8443', https: true })
    expect(parsePastedHost('mhmultiverse://add-server?host=a.com')).toEqual({ host: 'a.com', https: false })
  })

  it('reads a known client version from a server link and ignores others', () => {
    expect(parsePastedHost('mhmultiverse://add-server?host=a.com&version=1.48')!.version).toBe('1.48')
    expect(parsePastedHost('mhmultiverse://add-server?host=a.com&version=1.99')).toEqual({ host: 'a.com', https: false })
    expect(parsePastedHost('https://a.com/?version=1.48')).toEqual({ host: 'a.com', https: true })
  })

  it('ignores email and password in a server link', () => {
    expect(parsePastedHost('mhmultiverse://add-server?host=a.com&email=x@y.z&password=hunter2'))
      .toEqual({ host: 'a.com', https: false })
  })

  it('strips control characters from a link name and caps its length', () => {
    expect(parsePastedHost('mhmultiverse://add-server?host=a.com&name=A%E2%80%AEB%0AC')!.name).toBe('ABC')
    expect(parsePastedHost(`mhmultiverse://add-server?host=a.com&name=${'x'.repeat(100)}`)!.name).toHaveLength(64)
  })

  it('pastes anything else as is', () => {
    expect(parsePastedHost('ftp://a.com/')).toBeNull()
    expect(parsePastedHost('mhmultiverse://remove-server?host=a.com')).toBeNull()
    expect(parsePastedHost('mhmultiverse://add-server?host=a.com/path')).toBeNull()
    expect(parsePastedHost('some text / with a slash')).toBeNull()
    expect(parsePastedHost('')).toBeNull()
  })
})

describe('parsePastedHost manifest links', () => {
  const link = (m: string) => parsePastedHost(`mhmultiverse://add-server?host=mh.example.com&manifest=${encodeURIComponent(m)}`)
  it('reads an HTTPS pak manifest link', () => {
    expect(link('https://example.com/pak-cdn/pak-manifest.json')?.manifest).toBe('https://example.com/pak-cdn/pak-manifest.json')
  })
  it('reads a file list link the same way', () => {
    const files = (f: string) => parsePastedHost(`mhmultiverse://add-server?host=mh.example.com&files=${encodeURIComponent(f)}`)
    expect(files('https://example.com/files.json')).toEqual({ host: 'mh.example.com', https: false, files: 'https://example.com/files.json' })
    expect(files('http://example.com/files.json')).toEqual({ host: 'mh.example.com', https: false })
  })
  it('drops links that are not HTTPS', () => {
    for (const m of ['http://example.com/m.json', 'file:///C:/m.json', 'javascript:alert(1)', 'https://exa mple.com/m.json']) {
      expect(link(m)).toEqual({ host: 'mh.example.com', https: false })
    }
  })
})
