/** Password-login remote table with shared map, fog, tokens, and assigned moves. */

export const VTT_MAX_SEATS = 6
export const VTT_MIN_PASSWORD_LENGTH = 8
export const VTT_MAX_PASSWORD_LENGTH = 128
export const VTT_USERNAME_MIN = 3
export const VTT_USERNAME_MAX = 24
export const VTT_CHARACTER_NAME_MAX = 40
export const VTT_DEFAULT_PORT = 17443
export const VTT_SESSION_COOKIE = 'tableside_seat'

export const VTT_SETUP_NOTE =
  'This PC is serving a local player site. House port forward, a public hostname, and the 5G login-page check are setup only and are not verified.'

export type VttSeatStatus = 'created' | 'signed-in' | 'kicked' | 'reset'

export type VttPublicSeat = {
  id: string
  username: string
  characterName: string
  status: VttSeatStatus
  tokenLabel: string
  assignedTokenId: string | null
  lastSeenAt: string | null
}

export type VttMapTokenOption = {
  id: string
  label: string
  kind: 'pc' | 'npc' | 'monster'
}

export type VttHostState = {
  listening: boolean
  sharing: boolean
  hostStatus: 'Off' | 'Listening' | 'Sharing'
  hostDetail: string
  tableLink: string | null
  setupNote: string
  seats: VttPublicSeat[]
  seatCap: number
  mapTokens: VttMapTokenOption[]
}

export type VttPlayerSession = {
  username: string
  characterName: string
}

export type VttTableToken = {
  id: string
  x: number
  y: number
  size: number
  label: string
  kind: 'pc' | 'npc' | 'monster'
  imageUrl: string | null
  overlayTags?: { label: string; tone?: 'blood' | 'muted' }[]
  space?: string
}

export type VttTableSnapshot = {
  view: 'idle' | 'art' | 'map'
  title: string
  imageUrl: string | null
  artFixed: boolean
  camera: { zoom: number; centerX: number; centerY: number } | null
  fog: string
  fogSize: number
  tokens: VttTableToken[]
  pins: { id: string; x: number; y: number; label: string }[]
  tokenScale: number
  gridX: number
  gridY: number
  mapAspect: number
  assignedTokenId: string | null
  username: string
  characterName: string
}

export type FieldResult<T> = { ok: true; value: T } | { ok: false; error: string }

const USERNAME_RE = /^[A-Za-z0-9_]+$/

export function emptyVttHostState(): VttHostState {
  return {
    listening: false,
    sharing: false,
    hostStatus: 'Off',
    hostDetail: 'Share table starts a local HTTPS player site on this PC. Table mode does not listen.',
    tableLink: null,
    setupNote: VTT_SETUP_NOTE,
    seats: [],
    seatCap: VTT_MAX_SEATS,
    mapTokens: []
  }
}

export function usernameKey(username: string): string {
  return username.trim().toLowerCase()
}

export function parseUsername(raw: unknown): FieldResult<string> {
  if (typeof raw !== 'string') return { ok: false, error: 'Choose a username.' }
  const value = raw.trim()
  if (value.length < VTT_USERNAME_MIN || value.length > VTT_USERNAME_MAX) {
    return {
      ok: false,
      error: `Username must be ${VTT_USERNAME_MIN}–${VTT_USERNAME_MAX} characters.`
    }
  }
  if (!USERNAME_RE.test(value)) {
    return { ok: false, error: 'Username can use letters, numbers, and underscore only.' }
  }
  return { ok: true, value }
}

export function parseCharacterName(raw: unknown): FieldResult<string> {
  if (typeof raw !== 'string') return { ok: false, error: 'Set a character name.' }
  const value = raw.trim().replace(/\s+/g, ' ')
  if (!value) return { ok: false, error: 'Set a character name.' }
  if (value.length > VTT_CHARACTER_NAME_MAX) {
    return { ok: false, error: `Character name must be ${VTT_CHARACTER_NAME_MAX} characters or fewer.` }
  }
  return { ok: true, value }
}

export function parsePassword(raw: unknown): FieldResult<string> {
  if (typeof raw !== 'string') return { ok: false, error: 'Choose a password.' }
  if (raw.length < VTT_MIN_PASSWORD_LENGTH) {
    return { ok: false, error: `Password must be at least ${VTT_MIN_PASSWORD_LENGTH} characters.` }
  }
  if (raw.length > VTT_MAX_PASSWORD_LENGTH) {
    return { ok: false, error: `Password must be ${VTT_MAX_PASSWORD_LENGTH} characters or fewer.` }
  }
  return { ok: true, value: raw }
}

export function passwordsMatch(password: string, confirm: unknown): FieldResult<string> {
  if (typeof confirm !== 'string' || confirm !== password) {
    return { ok: false, error: 'Passwords do not match.' }
  }
  return { ok: true, value: password }
}

export function seatStatusLabel(status: VttSeatStatus): string {
  if (status === 'signed-in') return 'Signed in'
  if (status === 'kicked') return 'Kicked'
  if (status === 'reset') return 'Password reset'
  return 'Account created'
}

export function parseTokenMove(raw: {
  tokenId?: unknown
  x?: unknown
  y?: unknown
}): FieldResult<{ tokenId: string; x: number; y: number }> {
  if (typeof raw.tokenId !== 'string' || !raw.tokenId.trim()) {
    return { ok: false, error: 'Move your assigned token.' }
  }
  const x = typeof raw.x === 'number' ? raw.x : Number(raw.x)
  const y = typeof raw.y === 'number' ? raw.y : Number(raw.y)
  if (!Number.isFinite(x) || !Number.isFinite(y)) {
    return { ok: false, error: 'Token position is not valid.' }
  }
  return { ok: true, value: { tokenId: raw.tokenId.trim(), x, y } }
}
