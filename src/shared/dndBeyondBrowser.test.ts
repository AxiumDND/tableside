import { describe, expect, it } from 'vitest'
import {
  DND_BEYOND_CHARACTERS,
  DND_BEYOND_HOME,
  DND_BEYOND_SIGN_IN,
  isDndBeyondFramingBlockedUrl,
  sanitizeDndBeyondBrowserUrl
} from './dndBeyondBrowser'

describe('sanitizeDndBeyondBrowserUrl', () => {
  it('keeps https D&D Beyond and ddb.ac addresses', () => {
    expect(sanitizeDndBeyondBrowserUrl(DND_BEYOND_HOME)).toBe(DND_BEYOND_HOME)
    expect(sanitizeDndBeyondBrowserUrl('dndbeyond.com/characters/42')).toBe(
      'https://dndbeyond.com/characters/42'
    )
    expect(sanitizeDndBeyondBrowserUrl('/characters/99')).toBe('https://www.dndbeyond.com/characters/99')
    expect(sanitizeDndBeyondBrowserUrl('https://www.ddb.ac/characters/7')).toBe(
      'https://www.ddb.ac/characters/7'
    )
    expect(sanitizeDndBeyondBrowserUrl(DND_BEYOND_CHARACTERS)).toBe(
      'https://www.dndbeyond.com/characters'
    )
  })

  it('rejects other sites, credentials, and javascript URLs', () => {
    expect(sanitizeDndBeyondBrowserUrl('https://example.com/')).toBeNull()
    expect(sanitizeDndBeyondBrowserUrl('javascript:alert(1)')).toBeNull()
    expect(sanitizeDndBeyondBrowserUrl('https://user:pass@www.dndbeyond.com/')).toBeNull()
    expect(sanitizeDndBeyondBrowserUrl('')).toBeNull()
  })
})

describe('isDndBeyondFramingBlockedUrl', () => {
  it('treats Beyond sign-in as blocked from an iframe', () => {
    expect(isDndBeyondFramingBlockedUrl(DND_BEYOND_SIGN_IN)).toBe(true)
    expect(isDndBeyondFramingBlockedUrl('https://www.dndbeyond.com/login')).toBe(true)
    expect(isDndBeyondFramingBlockedUrl(DND_BEYOND_HOME)).toBe(false)
    expect(isDndBeyondFramingBlockedUrl('https://www.dndbeyond.com/characters/42')).toBe(false)
  })
})
