import { describe, expect, it } from 'vitest'
import {
  DEFAULT_TABLE_MODE,
  VTT_SHARE_PLACEHOLDER,
  parseTableMode,
  tableModeLabel
} from './tableMode'

describe('parseTableMode', () => {
  it('defaults to Table mode', () => {
    expect(DEFAULT_TABLE_MODE).toBe('table')
    expect(parseTableMode(undefined)).toBe('table')
    expect(parseTableMode(null)).toBe('table')
    expect(parseTableMode('')).toBe('table')
    expect(parseTableMode('online')).toBe('table')
    expect(parseTableMode('table')).toBe('table')
  })

  it('accepts VTT mode', () => {
    expect(parseTableMode('vtt')).toBe('vtt')
    expect(tableModeLabel('table')).toBe('Table mode')
    expect(tableModeLabel('vtt')).toBe('VTT mode')
  })
})

describe('VTT share placeholder', () => {
  it('does not claim a running internet table', () => {
    expect(VTT_SHARE_PLACEHOLDER.listening).toBe(false)
    expect(VTT_SHARE_PLACEHOLDER.tableLink).toBeNull()
    expect(VTT_SHARE_PLACEHOLDER.hostStatus).toBe('Off')
  })
})
