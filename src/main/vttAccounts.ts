import { randomBytes, scrypt as scryptCb, timingSafeEqual, type ScryptOptions } from 'node:crypto'
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import {
  VTT_MAX_SEATS,
  parseCharacterName,
  parsePassword,
  parseUsername,
  usernameKey,
  type VttPublicSeat,
  type VttSeatStatus
} from '../shared/vtt'

const SCRYPT_N = 16384
const SCRYPT_R = 8
const SCRYPT_P = 1
const SCRYPT_KEYLEN = 64

export type StoredAccount = {
  id: string
  username: string
  characterName: string
  passwordHash: string | null
  passwordResetRequired: boolean
  kicked: boolean
  createdAt: string
  lastSeenAt: string | null
  assignedTokenId: string | null
  assignedTokenLabel: string | null
  assignedMapPath: string | null
}

export type AccountFile = {
  tableCode: string
  accounts: StoredAccount[]
}

export type AccountStore = {
  path: string
  load: () => Promise<AccountFile>
  save: (file: AccountFile) => Promise<void>
}

function nowIso(): string {
  return new Date().toISOString()
}

function scrypt(
  password: string,
  salt: Buffer,
  keylen: number,
  options: ScryptOptions
): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    scryptCb(password, salt, keylen, options, (error, derived) => {
      if (error) reject(error)
      else resolve(derived)
    })
  })
}

export function newTableCode(): string {
  return randomBytes(9).toString('base64url')
}

export function accountsPath(dataDir: string): string {
  return join(dataDir, 'vtt-table.json')
}

export function createAccountStore(dataDir: string): AccountStore {
  const path = accountsPath(dataDir)
  return {
    path,
    async load() {
      try {
        const parsed = JSON.parse(await readFile(path, 'utf8')) as Partial<AccountFile>
        const accounts = Array.isArray(parsed.accounts) ? parsed.accounts.map(normalizeAccount).filter(Boolean) as StoredAccount[] : []
        const tableCode =
          typeof parsed.tableCode === 'string' && parsed.tableCode.trim()
            ? parsed.tableCode.trim()
            : newTableCode()
        return { tableCode, accounts }
      } catch {
        return { tableCode: newTableCode(), accounts: [] }
      }
    },
    async save(file) {
      await mkdir(dirname(path), { recursive: true })
      const tmp = `${path}.${process.pid}.tmp`
      await writeFile(tmp, JSON.stringify(file, null, 2), 'utf8')
      await rename(tmp, path)
    }
  }
}

function normalizeAccount(raw: unknown): StoredAccount | null {
  if (!raw || typeof raw !== 'object') return null
  const row = raw as Partial<StoredAccount>
  if (typeof row.id !== 'string' || typeof row.username !== 'string') return null
  const username = parseUsername(row.username)
  const characterName = parseCharacterName(row.characterName ?? row.username)
  if (!username.ok || !characterName.ok) return null
  return {
    id: row.id,
    username: username.value,
    characterName: characterName.value,
    passwordHash: typeof row.passwordHash === 'string' && row.passwordHash.startsWith('scrypt$') ? row.passwordHash : null,
    passwordResetRequired: row.passwordResetRequired === true || !row.passwordHash,
    kicked: row.kicked === true,
    createdAt: typeof row.createdAt === 'string' ? row.createdAt : nowIso(),
    lastSeenAt: typeof row.lastSeenAt === 'string' ? row.lastSeenAt : null,
    assignedTokenId: typeof row.assignedTokenId === 'string' && row.assignedTokenId.trim() ? row.assignedTokenId.trim() : null,
    assignedTokenLabel:
      typeof row.assignedTokenLabel === 'string' && row.assignedTokenLabel.trim()
        ? row.assignedTokenLabel.trim()
        : null,
    assignedMapPath: typeof row.assignedMapPath === 'string' && row.assignedMapPath.trim() ? row.assignedMapPath.trim() : null
  }
}

export async function hashPassword(password: string): Promise<string> {
  const salt = randomBytes(16)
  const derived = await scrypt(password, salt, SCRYPT_KEYLEN, {
    N: SCRYPT_N,
    r: SCRYPT_R,
    p: SCRYPT_P
  })
  return `scrypt$${SCRYPT_N}$${SCRYPT_R}$${SCRYPT_P}$${salt.toString('hex')}$${derived.toString('hex')}`
}

export async function verifyPassword(password: string, stored: string | null): Promise<boolean> {
  if (!stored || !stored.startsWith('scrypt$')) return false
  const parts = stored.split('$')
  if (parts.length !== 6) return false
  const n = Number(parts[1])
  const r = Number(parts[2])
  const p = Number(parts[3])
  const salt = Buffer.from(parts[4] ?? '', 'hex')
  const expected = Buffer.from(parts[5] ?? '', 'hex')
  if (!n || !r || !p || salt.length === 0 || expected.length === 0) return false
  const derived = await scrypt(password, salt, expected.length, { N: n, r, p })
  if (derived.length !== expected.length) return false
  return timingSafeEqual(derived, expected)
}

export function findAccount(file: AccountFile, username: string): StoredAccount | undefined {
  const key = usernameKey(username)
  return file.accounts.find((account) => usernameKey(account.username) === key)
}

export function findAccountById(file: AccountFile, id: string): StoredAccount | undefined {
  return file.accounts.find((account) => account.id === id)
}

export function publicSeat(account: StoredAccount, signedIn: boolean): VttPublicSeat {
  let status: VttSeatStatus = 'created'
  if (account.kicked) status = 'kicked'
  else if (account.passwordResetRequired || !account.passwordHash) status = 'reset'
  else if (signedIn) status = 'signed-in'
  return {
    id: account.id,
    username: account.username,
    characterName: account.characterName,
    status,
    tokenLabel: account.assignedTokenLabel || 'Unassigned',
    assignedTokenId: account.assignedTokenId,
    lastSeenAt: account.lastSeenAt
  }
}

export function publicSeats(file: AccountFile, signedInIds: Set<string>): VttPublicSeat[] {
  return file.accounts.map((account) => publicSeat(account, signedInIds.has(account.id)))
}

export async function registerAccount(
  file: AccountFile,
  input: { username: unknown; password: unknown; confirmPassword: unknown; characterName: unknown }
): Promise<{ ok: true; account: StoredAccount } | { ok: false; error: string; status: number }> {
  const username = parseUsername(input.username)
  if (!username.ok) return { ok: false, error: username.error, status: 400 }
  const password = parsePassword(input.password)
  if (!password.ok) return { ok: false, error: password.error, status: 400 }
  if (typeof input.confirmPassword !== 'string' || input.confirmPassword !== password.value) {
    return { ok: false, error: 'Passwords do not match.', status: 400 }
  }
  const characterName = parseCharacterName(input.characterName)
  if (!characterName.ok) return { ok: false, error: characterName.error, status: 400 }
  if (findAccount(file, username.value)) {
    return { ok: false, error: 'That username is taken.', status: 409 }
  }
  if (file.accounts.length >= VTT_MAX_SEATS) {
    return { ok: false, error: 'This table is full.', status: 409 }
  }
  const account: StoredAccount = {
    id: randomBytes(8).toString('hex'),
    username: username.value,
    characterName: characterName.value,
    passwordHash: await hashPassword(password.value),
    passwordResetRequired: false,
    kicked: false,
    createdAt: nowIso(),
    lastSeenAt: nowIso(),
    assignedTokenId: null,
    assignedTokenLabel: null,
    assignedMapPath: null
  }
  file.accounts.push(account)
  return { ok: true, account }
}

export async function loginAccount(
  file: AccountFile,
  input: { username: unknown; password: unknown }
): Promise<
  | { ok: true; account: StoredAccount }
  | { ok: false; error: string; status: number; resetRequired?: boolean }
> {
  const username = parseUsername(input.username)
  if (!username.ok) return { ok: false, error: 'Username or password is wrong.', status: 401 }
  const account = findAccount(file, username.value)
  if (!account) return { ok: false, error: 'Username or password is wrong.', status: 401 }
  if (account.kicked) return { ok: false, error: 'This seat was kicked.', status: 403 }
  if (account.passwordResetRequired || !account.passwordHash) {
    return {
      ok: false,
      error: 'The DM reset this password. Choose a new password.',
      status: 409,
      resetRequired: true
    }
  }
  const password = typeof input.password === 'string' ? input.password : ''
  if (!(await verifyPassword(password, account.passwordHash))) {
    return { ok: false, error: 'Username or password is wrong.', status: 401 }
  }
  account.lastSeenAt = nowIso()
  return { ok: true, account }
}

export async function setAccountPassword(
  file: AccountFile,
  input: { username: unknown; password: unknown; confirmPassword: unknown }
): Promise<{ ok: true; account: StoredAccount } | { ok: false; error: string; status: number }> {
  const username = parseUsername(input.username)
  if (!username.ok) return { ok: false, error: username.error, status: 400 }
  const account = findAccount(file, username.value)
  if (!account) return { ok: false, error: 'No seat uses that username.', status: 404 }
  if (account.kicked) return { ok: false, error: 'This seat was kicked.', status: 403 }
  if (!account.passwordResetRequired && account.passwordHash) {
    return { ok: false, error: 'This seat already has a password. Sign in instead.', status: 409 }
  }
  const password = parsePassword(input.password)
  if (!password.ok) return { ok: false, error: password.error, status: 400 }
  if (typeof input.confirmPassword !== 'string' || input.confirmPassword !== password.value) {
    return { ok: false, error: 'Passwords do not match.', status: 400 }
  }
  account.passwordHash = await hashPassword(password.value)
  account.passwordResetRequired = false
  account.lastSeenAt = nowIso()
  return { ok: true, account }
}

export function setCharacterName(
  account: StoredAccount,
  raw: unknown
): { ok: true } | { ok: false; error: string } {
  const characterName = parseCharacterName(raw)
  if (!characterName.ok) return characterName
  account.characterName = characterName.value
  account.lastSeenAt = nowIso()
  return { ok: true }
}

export function resetAccountPassword(account: StoredAccount): void {
  account.passwordHash = null
  account.passwordResetRequired = true
}

export function kickAccount(account: StoredAccount): void {
  account.kicked = true
}

export function clearKicks(file: AccountFile): void {
  for (const account of file.accounts) account.kicked = false
}

export function assignAccountToken(
  file: AccountFile,
  accountId: string,
  token: { id: string; label: string; mapPath: string } | null
): StoredAccount | null {
  const account = findAccountById(file, accountId)
  if (!account) return null
  if (!token) {
    account.assignedTokenId = null
    account.assignedTokenLabel = null
    account.assignedMapPath = null
    return account
  }
  for (const other of file.accounts) {
    if (other.id !== accountId && other.assignedTokenId === token.id && other.assignedMapPath === token.mapPath) {
      other.assignedTokenId = null
      other.assignedTokenLabel = null
      other.assignedMapPath = null
    }
  }
  account.assignedTokenId = token.id
  account.assignedTokenLabel = token.label
  account.assignedMapPath = token.mapPath
  return account
}

export function removeAccount(file: AccountFile, id: string): boolean {
  const next = file.accounts.filter((account) => account.id !== id)
  if (next.length === file.accounts.length) return false
  file.accounts = next
  return true
}

export function fileContainsPlaintextPassword(raw: string, password: string): boolean {
  return raw.includes(password)
}
