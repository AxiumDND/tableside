import { randomBytes } from 'node:crypto'
import type { IncomingMessage, ServerResponse } from 'node:http'
import { createServer, type Server } from 'node:https'
import { networkInterfaces } from 'node:os'
import {
  VTT_DEFAULT_PORT,
  VTT_MAX_SEATS,
  VTT_SESSION_COOKIE,
  VTT_SETUP_NOTE,
  emptyVttHostState,
  type VttHostState,
  type VttPlayerSession
} from '../shared/vtt'
import {
  clearKicks,
  createAccountStore,
  findAccountById,
  kickAccount,
  loginAccount,
  newTableCode,
  publicSeats,
  registerAccount,
  removeAccount,
  resetAccountPassword,
  setAccountPassword,
  setCharacterName,
  type AccountFile,
  type AccountStore,
  type StoredAccount
} from './vttAccounts'
import { vttPlayerPageHtml } from './vttPlayerPage'
import { loadOrCreateLocalCert } from './vttTls'

const MAX_BODY_BYTES = 8 * 1024

export type VttTableOptions = {
  dataDir: string
  port?: number
  bindHost?: string
  advertiseHost?: string
  onChange?: () => void
}

type Session = {
  accountId: string
  lastSeenAt: number
}

export type VttTable = {
  load: () => Promise<void>
  getState: () => VttHostState
  share: () => Promise<VttHostState>
  endShare: () => Promise<VttHostState>
  stop: () => Promise<VttHostState>
  rotateLink: () => Promise<VttHostState>
  kickSeat: (id: string) => Promise<VttHostState>
  removeSeat: (id: string) => Promise<VttHostState>
  resetPassword: (id: string) => Promise<VttHostState>
  address: () => { port: number; host: string } | null
}

function lanIPv4s(): string[] {
  const found: string[] = []
  for (const entries of Object.values(networkInterfaces())) {
    for (const entry of entries ?? []) {
      if (entry.family === 'IPv4' && !entry.internal) found.push(entry.address)
    }
  }
  return found
}

function advertiseAddress(explicit?: string): string {
  if (explicit) return explicit
  return lanIPv4s()[0] ?? '127.0.0.1'
}

function readCookie(header: string | undefined, name: string): string | null {
  if (!header) return null
  for (const part of header.split(';')) {
    const [key, ...rest] = part.trim().split('=')
    if (key === name) return decodeURIComponent(rest.join('='))
  }
  return null
}

function send(res: ServerResponse, status: number, body: unknown, headers?: Record<string, string>): void {
  const json = JSON.stringify(body)
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff',
    ...headers
  })
  res.end(json)
}

function sendHtml(res: ServerResponse, status: number, html: string): void {
  res.writeHead(status, {
    'Content-Type': 'text/html; charset=utf-8',
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff'
  })
  res.end(html)
}

function readBody(req: IncomingMessage): Promise<string> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = []
    let size = 0
    req.on('data', (chunk: Buffer) => {
      size += chunk.length
      if (size > MAX_BODY_BYTES) {
        reject(new Error('too-large'))
        req.destroy()
        return
      }
      chunks.push(chunk)
    })
    req.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')))
    req.on('error', reject)
  })
}

async function readJson(req: IncomingMessage): Promise<Record<string, unknown>> {
  const raw = await readBody(req)
  if (!raw) return {}
  const parsed = JSON.parse(raw) as unknown
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {}
  return parsed as Record<string, unknown>
}

function cookieHeader(token: string | null): string {
  if (!token) {
    return `${VTT_SESSION_COOKIE}=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0`
  }
  return `${VTT_SESSION_COOKIE}=${encodeURIComponent(token)}; HttpOnly; Secure; SameSite=Lax; Path=/`
}

export function createVttTable(options: VttTableOptions): VttTable {
  const store: AccountStore = createAccountStore(options.dataDir)
  const bindHost = options.bindHost ?? '0.0.0.0'
  const wantedPort = options.port ?? Number(process.env.TABLESIDE_VTT_PORT || VTT_DEFAULT_PORT)
  let file: AccountFile = { tableCode: newTableCode(), accounts: [] }
  let loaded = false
  let sharing = false
  let server: Server | null = null
  let boundPort = 0
  const sessions = new Map<string, Session>()

  async function persist(): Promise<void> {
    await store.save(file)
  }

  function notify(): void {
    options.onChange?.()
  }

  async function ensureLoaded(): Promise<void> {
    if (loaded) return
    file = await store.load()
    await persist()
    loaded = true
  }

  function signedInIds(): Set<string> {
    return new Set([...sessions.values()].map((session) => session.accountId))
  }

  function tableLink(): string | null {
    if (!sharing || !boundPort) return null
    const host = advertiseAddress(options.advertiseHost)
    return `https://${host}:${boundPort}/t/${file.tableCode}`
  }

  function getState(): VttHostState {
    if (!server) return { ...emptyVttHostState(), seats: publicSeats(file, new Set()) }
    const link = tableLink()
    return {
      listening: true,
      sharing,
      hostStatus: sharing ? 'Sharing' : 'Listening',
      hostDetail: sharing
        ? 'Players open the one table link in a laptop browser and sign in with a Tableside password.'
        : 'The local player site is up. Share table to accept logins.',
      tableLink: link,
      setupNote: VTT_SETUP_NOTE,
      seats: publicSeats(file, signedInIds()),
      seatCap: VTT_MAX_SEATS
    }
  }

  function dropSessionsFor(accountId: string): void {
    for (const [token, session] of sessions) {
      if (session.accountId === accountId) sessions.delete(token)
    }
  }

  function sessionAccount(req: IncomingMessage): StoredAccount | null {
    const token = readCookie(req.headers.cookie, VTT_SESSION_COOKIE)
    if (!token) return null
    const session = sessions.get(token)
    if (!session) return null
    const account = findAccountById(file, session.accountId)
    if (!account || account.kicked) {
      sessions.delete(token)
      return null
    }
    session.lastSeenAt = Date.now()
    account.lastSeenAt = new Date().toISOString()
    return account
  }

  function issueSession(account: StoredAccount): string {
    dropSessionsFor(account.id)
    const token = randomBytes(24).toString('base64url')
    sessions.set(token, { accountId: account.id, lastSeenAt: Date.now() })
    return token
  }

  function playerSession(account: StoredAccount): VttPlayerSession {
    return { username: account.username, characterName: account.characterName }
  }

  function codeMatches(raw: unknown): boolean {
    return typeof raw === 'string' && raw === file.tableCode
  }

  function rejectClosed(res: ServerResponse): boolean {
    if (sharing) return false
    send(res, 403, { error: 'The DM has not opened the table.' })
    return true
  }

  async function handleApi(req: IncomingMessage, res: ServerResponse, url: URL): Promise<void> {
    if (req.method === 'GET' && url.pathname === '/api/gate') {
      if (!codeMatches(url.searchParams.get('code'))) {
        send(res, 403, { ok: false, error: 'This table link is no longer valid.' })
        return
      }
      if (!sharing) {
        send(res, 403, { ok: false, error: 'The DM has not opened the table.' })
        return
      }
      send(res, 200, { ok: true })
      return
    }

    if (req.method === 'POST' && url.pathname === '/api/register') {
      if (rejectClosed(res)) return
      const body = await readJson(req)
      if (!codeMatches(body.code)) {
        send(res, 403, { error: 'This table link is no longer valid.' })
        return
      }
      const result = await registerAccount(file, {
        username: body.username,
        password: body.password,
        confirmPassword: body.confirmPassword,
        characterName: body.characterName
      })
      if (!result.ok) {
        send(res, result.status, { error: result.error })
        return
      }
      await persist()
      const token = issueSession(result.account)
      send(res, 200, playerSession(result.account), { 'Set-Cookie': cookieHeader(token) })
      notify()
      return
    }

    if (req.method === 'POST' && url.pathname === '/api/login') {
      if (rejectClosed(res)) return
      const body = await readJson(req)
      if (!codeMatches(body.code)) {
        send(res, 403, { error: 'This table link is no longer valid.' })
        return
      }
      const result = await loginAccount(file, { username: body.username, password: body.password })
      if (!result.ok) {
        send(res, result.status, { error: result.error, resetRequired: result.resetRequired === true })
        return
      }
      await persist()
      const token = issueSession(result.account)
      send(res, 200, playerSession(result.account), { 'Set-Cookie': cookieHeader(token) })
      notify()
      return
    }

    if (req.method === 'POST' && url.pathname === '/api/reset-password') {
      if (rejectClosed(res)) return
      const body = await readJson(req)
      if (!codeMatches(body.code)) {
        send(res, 403, { error: 'This table link is no longer valid.' })
        return
      }
      const result = await setAccountPassword(file, {
        username: body.username,
        password: body.password,
        confirmPassword: body.confirmPassword
      })
      if (!result.ok) {
        send(res, result.status, { error: result.error })
        return
      }
      await persist()
      const token = issueSession(result.account)
      send(res, 200, playerSession(result.account), { 'Set-Cookie': cookieHeader(token) })
      notify()
      return
    }

    if (req.method === 'POST' && url.pathname === '/api/logout') {
      const token = readCookie(req.headers.cookie, VTT_SESSION_COOKIE)
      if (token) sessions.delete(token)
      send(res, 200, { ok: true }, { 'Set-Cookie': cookieHeader(null) })
      notify()
      return
    }

    if (url.pathname === '/api/me' && (req.method === 'GET' || req.method === 'PATCH')) {
      if (rejectClosed(res)) return
      const account = sessionAccount(req)
      if (!account) {
        send(res, 401, { error: 'Sign in with your username and password.' })
        return
      }
      if (req.method === 'PATCH') {
        const body = await readJson(req)
        const renamed = setCharacterName(account, body.characterName)
        if (!renamed.ok) {
          send(res, 400, { error: renamed.error })
          return
        }
        await persist()
        notify()
      }
      send(res, 200, playerSession(account))
      return
    }

    if (req.method === 'GET' && url.pathname === '/api/seats') {
      if (rejectClosed(res)) return
      const account = sessionAccount(req)
      if (!account) {
        send(res, 401, { error: 'Sign in with your username and password.' })
        return
      }
      send(res, 200, {
        seats: file.accounts
          .filter((seat) => !seat.kicked)
          .map((seat) => ({ characterName: seat.characterName }))
      })
      return
    }

    send(res, 404, { error: 'Not found.' })
  }

  async function onRequest(req: IncomingMessage, res: ServerResponse): Promise<void> {
    try {
      const url = new URL(req.url ?? '/', 'https://tableside.local')
      if (url.pathname.startsWith('/api/')) {
        await handleApi(req, res, url)
        return
      }
      if (req.method === 'GET' && (url.pathname === '/' || url.pathname.startsWith('/t/'))) {
        sendHtml(res, 200, vttPlayerPageHtml())
        return
      }
      sendHtml(res, 404, '<!doctype html><title>Tableside</title><p>Not found.</p>')
    } catch {
      if (!res.headersSent) send(res, 400, { error: 'Could not read that request.' })
    }
  }

  async function listen(): Promise<void> {
    if (server) return
    const names = ['localhost', '127.0.0.1', advertiseAddress(options.advertiseHost), ...lanIPv4s()]
    const tls = await loadOrCreateLocalCert(options.dataDir, names)
    const ports =
      wantedPort === 0
        ? [0]
        : Array.from({ length: 10 }, (_, index) => wantedPort + index)
    let lastError: unknown
    for (const port of ports) {
      try {
        const next = createServer({ key: tls.key, cert: tls.cert }, (req, res) => {
          void onRequest(req, res)
        })
        await new Promise<void>((resolve, reject) => {
          next.once('error', reject)
          next.listen(port, bindHost, () => resolve())
        })
        const address = next.address()
        boundPort = typeof address === 'object' && address ? address.port : port
        server = next
        return
      } catch (error) {
        lastError = error
      }
    }
    throw lastError instanceof Error ? lastError : new Error('Could not start the local player site.')
  }

  async function closeServer(): Promise<void> {
    const current = server
    server = null
    boundPort = 0
    sessions.clear()
    sharing = false
    if (!current) return
    await new Promise<void>((resolve) => current.close(() => resolve()))
  }

  return {
    async load() {
      await ensureLoaded()
    },
    getState,
    async share() {
      await ensureLoaded()
      await listen()
      sharing = true
      return getState()
    },
    async endShare() {
      await ensureLoaded()
      sharing = false
      sessions.clear()
      clearKicks(file)
      await persist()
      return getState()
    },
    async stop() {
      await ensureLoaded()
      clearKicks(file)
      await persist()
      await closeServer()
      return getState()
    },
    async rotateLink() {
      await ensureLoaded()
      file.tableCode = newTableCode()
      await persist()
      return getState()
    },
    async kickSeat(id: string) {
      await ensureLoaded()
      const account = findAccountById(file, id)
      if (account) {
        kickAccount(account)
        dropSessionsFor(id)
        await persist()
      }
      return getState()
    },
    async removeSeat(id: string) {
      await ensureLoaded()
      dropSessionsFor(id)
      removeAccount(file, id)
      await persist()
      return getState()
    },
    async resetPassword(id: string) {
      await ensureLoaded()
      const account = findAccountById(file, id)
      if (account) {
        resetAccountPassword(account)
        dropSessionsFor(id)
        await persist()
      }
      return getState()
    },
    address() {
      if (!server) return null
      return { port: boundPort, host: advertiseAddress(options.advertiseHost) }
    }
  }
}
