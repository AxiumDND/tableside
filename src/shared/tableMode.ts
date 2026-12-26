/** DM console night type. Table mode is the in-person laptop + TV path. */
export const TABLE_MODES = ['table', 'vtt'] as const

export type TableMode = (typeof TABLE_MODES)[number]

export const DEFAULT_TABLE_MODE: TableMode = 'table'

export const TABLE_MODE_LABELS: Record<TableMode, string> = {
  table: 'Table mode',
  vtt: 'VTT mode'
}

export function parseTableMode(value?: string | null): TableMode {
  return value === 'vtt' ? 'vtt' : DEFAULT_TABLE_MODE
}

export function tableModeLabel(mode: TableMode): string {
  return TABLE_MODE_LABELS[mode]
}
