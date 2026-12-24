import { describe, expect, it } from 'vitest'
import { DEFAULT_TABLE_MODE, parseTableMode, tableModeLabel } from './tableMode'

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
