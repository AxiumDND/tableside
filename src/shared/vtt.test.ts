import { describe, expect, it } from 'vitest'
import {
  emptyVttHostState,
  parseCharacterName,
  parsePassword,
  parseTokenMove,
  parseUsername,
  passwordsMatch,
  usernameKey
} from './vtt'

describe('VTT login fields', () => {
  it('accepts a player-chosen username and folds case for the login key', () => {
    expect(parseUsername('Mira_1')).toEqual({ ok: true, value: 'Mira_1' })
    expect(usernameKey('Mira_1')).toBe('mira_1')
    expect(parseUsername('ab').ok).toBe(false)
    expect(parseUsername('bad name').ok).toBe(false)
  })

  it('requires a character name the player can change later', () => {
    expect(parseCharacterName('  Sister   Vale ')).toEqual({ ok: true, value: 'Sister Vale' })
    expect(parseCharacterName('').ok).toBe(false)
  })

  it('rejects a short password and a mismatched confirm', () => {
    expect(parsePassword('short').ok).toBe(false)
    expect(parsePassword('longenough')).toEqual({ ok: true, value: 'longenough' })
    expect(passwordsMatch('longenough', 'otherpass').ok).toBe(false)
    expect(passwordsMatch('longenough', 'longenough').ok).toBe(true)
  })

  it('starts with the host off and no table link', () => {
    const state = emptyVttHostState()
    expect(state.listening).toBe(false)
    expect(state.tableLink).toBeNull()
    expect(state.hostStatus).toBe('Off')
    expect(state.setupNote).toMatch(/not verified/)
    expect(state.mapTokens).toEqual([])
  })

  it('accepts a token move payload and rejects a missing token', () => {
    expect(parseTokenMove({ tokenId: 'nessa', x: 0.2, y: 0.3 })).toEqual({
      ok: true,
      value: { tokenId: 'nessa', x: 0.2, y: 0.3 }
    })
    expect(parseTokenMove({ x: 0.2, y: 0.3 }).ok).toBe(false)
  })
})
