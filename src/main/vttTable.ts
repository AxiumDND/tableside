import { createHash, randomBytes } from 'node:crypto'
import { createReadStream, existsSync } from 'node:fs'
import type { IncomingMessage, ServerResponse } from 'node:http'
import { createServer, type Server } from 'node:https'
import { networkInterfaces } from 'node:os'
import type { PlayerMapView, PlayerState } from '../shared/types'
import { emptyPlayerState } from '../shared/types'
import {
  VTT_DEFAULT_PORT,
  VTT_MAX_SEATS,
  VTT_SESSION_COOKIE,
  VTT_SETUP_NOTE,
  emptyVttHostState,
  parseTokenMove,
  type VttHostState,
  type VttMapTokenOption,
  type VttPlayerSession,
  type VttTableSnapshot
} from '../shared/vtt'
import {
  assignAccountToken,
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
import {
  findLiveMapNote,
  mapAspectForNote,
  mimeForPath,
  persistAssignedTokenMove,
  resolveTabledmFile,
  type LiveMapNote
} from './vttCampaign'
import { vttPlayerPageHtml } from './vttPlayerPage'
import { loadOrCreateLocalCert } from './vttTls'

const MAX_BODY_BYTES = 8 * 1024

export type VttTableOptions = {
  dataDir: string
  port?: number
  bindHost?: string
  advertiseHost?: string
  onChange?: () => void
  getCampaignFolder?: () => string | null
  getPlayerState?: () => PlayerState
  setPlayerState?: (next: PlayerState) => void
  onMapNoteWritten?: (path: string) => void
  resolveBundledAsset?: (src: string) => string | null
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
  assignToken: (id: string, tokenId: string | null) => Promise<VttHostState>
  refreshLiveMap: () => Promise<void>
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

function sendFile(res: ServerResponse, path: string): void {
  if (!existsSync(path)) {
    send(res, 404, { error: 'Not found.' })
    return
  }
  res.writeHead(200, {
    'Content-Type': mimeForPath(path),
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff'
  })
  createReadStream(path).pipe(res)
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
  let liveMap: LiveMapNote | null = null
  let mapAspect = 1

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

  function playerState(): PlayerState {
    return options.getPlayerState?.() ?? emptyPlayerState()
  }

  async function refreshLiveMap(): Promise<void> {
    const folder = options.getCampaignFolder?.() ?? null
    const state = playerState()
    if (!folder || !state.imageSrc || !state.mapView) {
      liveMap = null
      mapAspect = 1
      return
    }
    liveMap = await findLiveMapNote(folder, state.imageSrc)
    mapAspect = liveMap ? await mapAspectForNote(folder, liveMap) : 1
  }

  function signedInIds(): Set<string> {
    return new Set([...sessions.values()].map((session) => session.accountId))
  }

  function tableLink(): string | null {
    if (!sharing || !boundPort) return null
    const host = advertiseAddress(options.advertiseHost)
    return `https://${host}:${boundPort}/t/${file.tableCode}`
  }

  function mapTokens(): VttMapTokenOption[] {
    const view = playerState().mapView
    if (!view?.tokens) return []
    return view.tokens.map((token) => ({ id: token.id, label: token.label, kind: token.kind }))
  }

  function getState(): VttHostState {
    const tokens = mapTokens()
    if (!server) return { ...emptyVttHostState(), seats: publicSeats(file, new Set()), mapTokens: tokens }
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
      seatCap: VTT_MAX_SEATS,
      mapTokens: tokens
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

  function gallerySlide(state: PlayerState): { src: string; title: string } | null {
    const gallery = state.gallery
    if (!gallery?.slides?.length) return null
    const rawIndex = Number.isFinite(gallery.index) ? Math.floor(gallery.index) : 0
    const index = Math.max(0, Math.min(gallery.slides.length - 1, rawIndex))
    const slide = gallery.slides[index]
    const src = slide?.src?.trim()
    if (!src) return null
    const title =
      (gallery.showTitle && gallery.title?.trim()) || slide.label?.trim() || gallery.title?.trim() || 'Gallery'
    return { src, title }
  }

  function pictureSrc(state: PlayerState): string | null {
    return gallerySlide(state)?.src ?? state.imageSrc
  }

  function assetUrl(kind: 'picture' | 'token', id?: string, picture?: string | null): string {
    if (kind === 'picture') {
      const rev = createHash('sha1').update(picture ?? '').digest('hex').slice(0, 16)
      return `/api/asset/picture?v=${rev}`
    }
    return `/api/asset/token/${encodeURIComponent(id ?? '')}`
  }

  function assignedOnLiveMap(account: StoredAccount): string | null {
    if (!account.assignedTokenId) return null
    if (liveMap && account.assignedMapPath && account.assignedMapPath !== liveMap.path) return null
    const tokens = playerState().mapView?.tokens ?? liveMap?.data.tokens ?? []
    return tokens.some((token) => token.id === account.assignedTokenId) ? account.assignedTokenId : null
  }

  function idleSnapshot(account: StoredAccount, assignedTokenId: string | null): VttTableSnapshot {
    return {
      view: 'idle',
      title: '',
      imageUrl: null,
      artFixed: true,
      camera: null,
      fog: '',
      fogSize: 96,
      tokens: [],
      pins: [],
      tokenScale: 0.05,
      gridX: 0,
      gridY: 0,
      mapAspect: 1,
      assignedTokenId,
      username: account.username,
      characterName: account.characterName
    }
  }

  function artSnapshot(
    account: StoredAccount,
    assignedTokenId: string | null,
    title: string,
    src: string
  ): VttTableSnapshot {
    return {
      ...idleSnapshot(account, assignedTokenId),
      view: 'art',
      title,
      imageUrl: assetUrl('picture', undefined, src),
      artFixed: true
    }
  }

  function snapshotFor(account: StoredAccount): VttTableSnapshot {
    const state = playerState()
    const view = state.mapView
    const assignedTokenId = assignedOnLiveMap(account)
    const gallery = gallerySlide(state)
    if (gallery) {
      return artSnapshot(account, assignedTokenId, gallery.title, gallery.src)
    }
    if (state.imageSrc && view) {
      return {
        view: 'map',
        title: state.imageTitle || 'Map',
        imageUrl: assetUrl('picture', undefined, state.imageSrc),
        artFixed: false,
        camera: { zoom: view.zoom, centerX: view.centerX, centerY: view.centerY },
        fog: view.fog ?? '',
        fogSize: view.fogSize || 96,
        tokens: (view.tokens ?? []).map((token) => ({
          id: token.id,
          x: token.x,
          y: token.y,
          size: token.size,
          label:
            assignedTokenId === token.id
              ? account.characterName
              : token.label,
          kind: token.kind,
          imageUrl: token.imageSrc ? assetUrl('token', token.id) : null,
          overlayTags: token.overlayTags,
          space: liveMap?.data.tokens.find((item) => item.id === token.id)?.space
        })),
        pins: view.pins ?? [],
        tokenScale: liveMap?.data.tokenScale ?? 0.05,
        gridX: liveMap?.data.gridX ?? 0,
        gridY: liveMap?.data.gridY ?? 0,
        mapAspect,
        assignedTokenId,
        username: account.username,
        characterName: account.characterName
      }
    }
    if (state.imageSrc) {
      return artSnapshot(account, assignedTokenId, state.imageTitle || 'Art', state.imageSrc)
    }
    return idleSnapshot(account, assignedTokenId)
  }

  function allowedAsset(kind: 'picture' | 'token', tokenId?: string): string | null {
    const folder = options.getCampaignFolder?.() ?? null
    const state = playerState()
    if (kind === 'picture') {
      return resolveTabledmFile(folder, pictureSrc(state), options.resolveBundledAsset)
    }
    const token = state.mapView?.tokens?.find((item) => item.id === tokenId)
    return resolveTabledmFile(folder, token?.imageSrc, options.resolveBundledAsset)
  }

  async function applyTokenMove(
    account: StoredAccount,
    tokenId: string,
    x: number,
    y: number
  ): Promise<{ ok: true; snapshot: VttTableSnapshot } | { ok: false; status: number; error: string }> {
    if (!account.assignedTokenId || account.assignedTokenId !== tokenId) {
      return { ok: false, status: 403, error: 'You can move only the token the DM assigned to you.' }
    }
    const folder = options.getCampaignFolder?.() ?? null
    if (!folder) return { ok: false, status: 409, error: 'No campaign is open.' }
    await refreshLiveMap()
    if (!liveMap) return { ok: false, status: 409, error: 'The DM has not shared a map.' }
    if (account.assignedMapPath && account.assignedMapPath !== liveMap.path) {
      return { ok: false, status: 403, error: 'You can move only the token the DM assigned to you.' }
    }
    const current = liveMap.data.tokens.find((token) => token.id === tokenId)
    if (!current) return { ok: false, status: 404, error: 'That token is not on this map.' }
    const saved = await persistAssignedTokenMove({
      campaignFolder: folder,
      mapPath: liveMap.path,
      tokenId,
      x,
      y
    })
    if (!saved) return { ok: false, status: 404, error: 'That token is not on this map.' }
    liveMap = { ...liveMap, markdown: saved.markdown, data: saved.data }
    const state = playerState()
    if (state.mapView) {
      const nextView: PlayerMapView = {
        ...state.mapView,
        tokens: (state.mapView.tokens ?? []).map((token) =>
          token.id === tokenId ? { ...token, x: saved.token.x, y: saved.token.y } : token
        )
      }
      options.setPlayerState?.({ ...state, mapView: nextView })
    }
    options.onMapNoteWritten?.(liveMap.path)
    notify()
    return { ok: true, snapshot: snapshotFor(account) }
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

    if (req.method === 'GET' && url.pathname === '/api/table') {
      if (rejectClosed(res)) return
      const account = sessionAccount(req)
      if (!account) {
        send(res, 401, { error: 'Sign in with your username and password.' })
        return
      }
      await refreshLiveMap()
      send(res, 200, snapshotFor(account))
      return
    }

    if (req.method === 'GET' && url.pathname === '/api/asset/picture') {
      if (rejectClosed(res)) return
      const account = sessionAccount(req)
      if (!account) {
        send(res, 401, { error: 'Sign in with your username and password.' })
        return
      }
      const path = allowedAsset('picture')
      if (!path) {
        send(res, 404, { error: 'Not found.' })
        return
      }
      sendFile(res, path)
      return
    }

    const tokenAsset = /^\/api\/asset\/token\/([^/]+)$/.exec(url.pathname)
    if (req.method === 'GET' && tokenAsset) {
      if (rejectClosed(res)) return
      const account = sessionAccount(req)
      if (!account) {
        send(res, 401, { error: 'Sign in with your username and password.' })
        return
      }
      const path = allowedAsset('token', decodeURIComponent(tokenAsset[1] ?? ''))
      if (!path) {
        send(res, 404, { error: 'Not found.' })
        return
      }
      sendFile(res, path)
      return
    }

    if (req.method === 'POST' && url.pathname === '/api/token-move') {
      if (rejectClosed(res)) return
      const account = sessionAccount(req)
      if (!account) {
        send(res, 401, { error: 'Sign in with your username and password.' })
        return
      }
      const body = await readJson(req)
      const parsed = parseTokenMove(body)
      if (!parsed.ok) {
        send(res, 400, { error: parsed.error })
        return
      }
      const moved = await applyTokenMove(account, parsed.value.tokenId, parsed.value.x, parsed.value.y)
      if (!moved.ok) {
        send(res, moved.status, { error: moved.error })
        return
      }
      send(res, 200, moved.snapshot)
      return
    }

    if (req.method === 'POST' && (url.pathname === '/api/fog' || url.pathname === '/api/token-claim')) {
      if (rejectClosed(res)) return
      const account = sessionAccount(req)
      if (!account) {
        send(res, 401, { error: 'Sign in with your username and password.' })
        return
      }
      send(res, 403, { error: 'Players cannot paint fog or claim a token.' })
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
      await refreshLiveMap()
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
    async assignToken(id: string, tokenId: string | null) {
      await ensureLoaded()
      await refreshLiveMap()
      if (!tokenId) {
        assignAccountToken(file, id, null)
        await persist()
        return getState()
      }
      const token = mapTokens().find((item) => item.id === tokenId && item.kind === 'pc')
      if (!token || !liveMap) return getState()
      assignAccountToken(file, id, { id: token.id, label: token.label, mapPath: liveMap.path })
      await persist()
      return getState()
    },
    refreshLiveMap,
    address() {
      if (!server) return null
      return { port: boundPort, host: advertiseAddress(options.advertiseHost) }
    }
  }
}
