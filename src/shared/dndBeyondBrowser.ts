/**
 * D&D Beyond URLs the signed-in player sidebar may open.
 *
 * The sidebar is a browser pane for Beyond, not a Tableside character sheet.
 * Tableside never collects or stores a D&D Beyond password.
 */

export const DND_BEYOND_HOME = 'https://www.dndbeyond.com/'
export const DND_BEYOND_SIGN_IN = 'https://www.dndbeyond.com/sign-in'
export const DND_BEYOND_CHARACTERS = 'https://www.dndbeyond.com/characters'
export const DND_BEYOND_WINDOW_NAME = 'tableside-dndbeyond'

const ALLOWED_HOSTS = new Set(['dndbeyond.com', 'ddb.ac'])

function hostAllowed(hostname: string): boolean {
  const host = hostname.replace(/^www\./i, '').toLowerCase()
  if (ALLOWED_HOSTS.has(host)) return true
  return [...ALLOWED_HOSTS].some((suffix) => host.endsWith(`.${suffix}`))
}

/** Canonical https D&D Beyond URL, or null if the address is not Beyond. */
export function sanitizeDndBeyondBrowserUrl(raw: unknown): string | null {
  if (typeof raw !== 'string') return null
  const trimmed = raw.trim()
  if (!trimmed) return null
  // eslint-disable-next-line no-control-regex
  if (/[\u0000-\u001f\u007f]/.test(trimmed)) return null

  let candidate = trimmed
  if (candidate.startsWith('/')) candidate = `https://www.dndbeyond.com${candidate}`
  else if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(candidate)) candidate = `https://${candidate}`

  let parsed: URL
  try {
    parsed = new URL(candidate)
  } catch {
    return null
  }
  if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return null
  if (parsed.username || parsed.password) return null
  if (!hostAllowed(parsed.hostname)) return null
  parsed.protocol = 'https:'
  parsed.hash = ''
  return parsed.toString()
}

/**
 * Sign-in pages send X-Frame-Options: SAMEORIGIN, so they cannot sit in the
 * player-page iframe. Other Beyond pages currently can.
 */
export function isDndBeyondFramingBlockedUrl(raw: unknown): boolean {
  const url = sanitizeDndBeyondBrowserUrl(raw)
  if (!url) return false
  const path = new URL(url).pathname.toLowerCase().replace(/\/+$/, '') || '/'
  return (
    path === '/sign-in' ||
    path.startsWith('/sign-in/') ||
    path === '/login' ||
    path.startsWith('/login/') ||
    path === '/account/login' ||
    path.startsWith('/account/login/')
  )
}
