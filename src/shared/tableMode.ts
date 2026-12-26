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

/**
 * Honest VTT host snapshot for this build.
 * The remote HTTPS host, table link, and player login are not running yet.
 */
export const VTT_SHARE_PLACEHOLDER = {
  listening: false,
  tableLink: null as string | null,
  hostStatus: 'Off',
  hostDetail:
    'This PC is not serving a player site. No public port is open. Login, map sync, and token moves are not in this build.',
  tableLinkLabel: 'None',
  tableLinkDetail: 'A table link appears here after Share table can start the HTTPS host.',
  seatsDetail: 'No seats. Player accounts and password login are not in this build.'
} as const
