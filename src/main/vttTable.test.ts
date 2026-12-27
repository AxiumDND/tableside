import { mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises'
import { request as httpsRequest } from 'node:https'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import { emptyPlayerState, type PlayerState } from '../shared/types'
import { extractMapNote } from '../shared/mapNoteFence'
import { createVttTable, type VttTable } from './vttTable'

const PNG_1X1 = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
  'base64'
)

type JsonResult = {
  status: number
  body: Record<string, unknown>
  cookie: string | null
}

function requestJson(
  port: number,
  method: string,
  path: string,
  body?: unknown,
  cookie?: string | null
): Promise<JsonResult> {
  const payload = body === undefined ? '' : JSON.stringify(body)
  return new Promise((resolve, reject) => {
    const req = httpsRequest(
      {
        host: '127.0.0.1',
        port,
        path,
        method,
        rejectUnauthorized: false,
        headers: {
          'Content-Type': 'application/json',
          ...(cookie ? { Cookie: cookie } : {}),
          ...(payload ? { 'Content-Length': Buffer.byteLength(payload) } : {})
        }
      },
      (res) => {
        const chunks: Buffer[] = []
        res.on('data', (chunk) => chunks.push(chunk as Buffer))
        res.on('end', () => {
          const raw = Buffer.concat(chunks).toString('utf8')
          let parsed: Record<string, unknown> = {}
          try {
            parsed = JSON.parse(raw) as Record<string, unknown>
          } catch {
            parsed = { raw }
          }
          const setCookie = res.headers['set-cookie']?.[0] ?? null
          resolve({
            status: res.statusCode ?? 0,
            body: parsed,
            cookie: setCookie ? setCookie.split(';')[0] ?? null : null
          })
        })
      }
    )
    req.on('error', reject)
    if (payload) req.write(payload)
    req.end()
  })
}

function requestText(
  port: number,
  path: string,
  cookie?: string | null
): Promise<{ status: number; body: string; bytes: Buffer }> {
  return new Promise((resolve, reject) => {
    const req = httpsRequest(
      {
        host: '127.0.0.1',
        port,
        path,
        method: 'GET',
        rejectUnauthorized: false,
        headers: cookie ? { Cookie: cookie } : {}
      },
      (res) => {
        const chunks: Buffer[] = []
        res.on('data', (chunk) => chunks.push(chunk as Buffer))
        res.on('end', () => {
          const bytes = Buffer.concat(chunks)
          resolve({ status: res.statusCode ?? 0, body: bytes.toString('utf8'), bytes })
        })
      }
    )
    req.on('error', reject)
    req.end()
  })
}

describe('VTT local host login', () => {
  let table: VttTable | null = null

  afterEach(async () => {
    await table?.stop()
    table = null
  })

  it('serves the player site, registers, signs in later, and keeps hashes after end share', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tableside-vtt-host-'))
    table = createVttTable({ dataDir: dir, port: 0, bindHost: '127.0.0.1', advertiseHost: '127.0.0.1' })
    await table.load()
    expect(table.getState().listening).toBe(false)

    const shared = await table.share()
    expect(shared.sharing).toBe(true)
    expect(shared.tableLink).toMatch(/^https:\/\/127\.0\.0\.1:\d+\/t\//)
    expect(shared.setupNote).toMatch(/not verified/)
    const address = table.address()
    if (!address || !shared.tableLink) throw new Error('host did not start')
    const code = shared.tableLink.split('/t/')[1] ?? ''

    const page = await requestText(address.port, `/t/${code}`)
    expect(page.status).toBe(200)
    expect(page.body).toContain('Create account')
    expect(page.body).toContain('The DM has not shared a map')
    expect(page.body).toContain('id="ddb-sidebar"')
    expect(page.body).toContain('id="ddb-toggle"')

    const created = await requestJson(address.port, 'POST', '/api/register', {
      code,
      username: 'mira',
      password: 'longenough',
      confirmPassword: 'longenough',
      characterName: 'Sister Vale'
    })
    expect(created.status).toBe(200)
    expect(created.body).toEqual({ username: 'mira', characterName: 'Sister Vale' })
    expect(created.cookie).toMatch(/^tableside_seat=/)

    const renamed = await requestJson(
      address.port,
      'PATCH',
      '/api/me',
      { characterName: 'Vale of Greystead' },
      created.cookie
    )
    expect(renamed.status).toBe(200)
    expect(renamed.body.characterName).toBe('Vale of Greystead')
    expect(renamed.body.username).toBe('mira')

    await table.endShare()
    const blocked = await requestJson(address.port, 'POST', '/api/login', {
      code,
      username: 'mira',
      password: 'longenough'
    })
    expect(blocked.status).toBe(403)

    const raw = await readFile(join(dir, 'vtt-table.json'), 'utf8')
    expect(raw).toContain('scrypt$')
    expect(raw.includes('longenough')).toBe(false)

    const again = await table.share()
    const login = await requestJson(address.port, 'POST', '/api/login', {
      code: again.tableLink?.split('/t/')[1],
      username: 'mira',
      password: 'longenough'
    })
    expect(login.status).toBe(200)
    expect(login.body.characterName).toBe('Vale of Greystead')
  })

  it('rotates the table link, kicks a seat, and resets a password', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tableside-vtt-host-'))
    table = createVttTable({ dataDir: dir, port: 0, bindHost: '127.0.0.1', advertiseHost: '127.0.0.1' })
    const shared = await table.share()
    const address = table.address()
    if (!address || !shared.tableLink) throw new Error('host did not start')
    const code = shared.tableLink.split('/t/')[1] ?? ''

    const created = await requestJson(address.port, 'POST', '/api/register', {
      code,
      username: 'mira',
      password: 'longenough',
      confirmPassword: 'longenough',
      characterName: 'Sister Vale'
    })
    expect(created.status).toBe(200)
    const seatId = table.getState().seats[0]?.id
    if (!seatId) throw new Error('missing seat')

    await table.kickSeat(seatId)
    const kicked = await requestJson(address.port, 'GET', '/api/me', undefined, created.cookie)
    expect(kicked.status).toBe(401)
    const kickedLogin = await requestJson(address.port, 'POST', '/api/login', {
      code,
      username: 'mira',
      password: 'longenough'
    })
    expect(kickedLogin.status).toBe(403)

    await table.endShare()
    const reshared = await table.share()
    const nextCode = reshared.tableLink?.split('/t/')[1] ?? ''
    await table.resetPassword(seatId)
    const resetLogin = await requestJson(address.port, 'POST', '/api/login', {
      code: nextCode,
      username: 'mira',
      password: 'longenough'
    })
    expect(resetLogin.status).toBe(409)
    expect(resetLogin.body.resetRequired).toBe(true)
    const setNew = await requestJson(address.port, 'POST', '/api/reset-password', {
      code: nextCode,
      username: 'mira',
      password: 'anotherone',
      confirmPassword: 'anotherone'
    })
    expect(setNew.status).toBe(200)

    const rotated = await table.rotateLink()
    const stale = await requestJson(address.port, 'POST', '/api/login', {
      code: nextCode,
      username: 'mira',
      password: 'anotherone'
    })
    expect(stale.status).toBe(403)
    const fresh = await requestJson(address.port, 'POST', '/api/login', {
      code: rotated.tableLink?.split('/t/')[1],
      username: 'mira',
      password: 'anotherone'
    })
    expect(fresh.status).toBe(200)

    await table.removeSeat(seatId)
    expect(table.getState().seats).toEqual([])
  })
})

describe('VTT shared map and token moves', () => {
  let table: VttTable | null = null

  afterEach(async () => {
    await table?.stop()
    table = null
  })

  it('shows the shared map to signed-in players and lets a seat move only its assigned token', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tableside-vtt-map-'))
    const campaign = join(dir, 'campaign')
    await mkdir(join(campaign, 'Maps', 'Art'), { recursive: true })
    await writeFile(join(campaign, 'Maps', 'Art', 'cave.png'), PNG_1X1)
    await writeFile(
      join(campaign, 'Maps', 'Cave.md'),
      `# Cave

\`\`\`map
image: cave.png
pins: []
tokens:
  - id: nessa
    kind: pc
    source: Party/PC — Nessa Pike.md
    x: 0.25
    y: 0.25
    label: Nessa Pike
  - id: bren
    kind: pc
    source: Party/PC — Bren Oak.md
    x: 0.75
    y: 0.75
    label: Bren Oak
  - id: cultist
    kind: monster
    x: 0.5
    y: 0.5
    label: Cultist
tokenScale: 0.05
pinsLocked: true
fogSize: 8
fog: AQ==
\`\`\`
`,
      'utf8'
    )

    let player: PlayerState = {
      ...emptyPlayerState(),
      imageSrc: 'tabledm://file/?path=Maps%2FArt%2Fcave.png',
      imageTitle: 'Cave',
      mapView: {
        zoom: 1,
        centerX: 0.5,
        centerY: 0.5,
        fog: 'AQ==',
        fogSize: 8,
        tokens: [
          { id: 'nessa', x: 0.25, y: 0.25, size: 0.05, label: 'Nessa Pike', kind: 'pc', imageSrc: null },
          { id: 'bren', x: 0.75, y: 0.75, size: 0.05, label: 'Bren Oak', kind: 'pc', imageSrc: null },
          { id: 'cultist', x: 0.5, y: 0.5, size: 0.05, label: 'Cultist', kind: 'monster', imageSrc: null }
        ]
      }
    }

    table = createVttTable({
      dataDir: dir,
      port: 0,
      bindHost: '127.0.0.1',
      advertiseHost: '127.0.0.1',
      getCampaignFolder: () => campaign,
      getPlayerState: () => player,
      setPlayerState: (next) => {
        player = next
      }
    })
    const shared = await table.share()
    const address = table.address()
    if (!address || !shared.tableLink) throw new Error('host did not start')
    const code = shared.tableLink.split('/t/')[1] ?? ''

    const blocked = await requestJson(address.port, 'GET', '/api/table')
    expect(blocked.status).toBe(401)

    const mira = await requestJson(address.port, 'POST', '/api/register', {
      code,
      username: 'mira',
      password: 'longenough',
      confirmPassword: 'longenough',
      characterName: 'Sister Vale'
    })
    const rowan = await requestJson(address.port, 'POST', '/api/register', {
      code,
      username: 'rowan',
      password: 'longenough',
      confirmPassword: 'longenough',
      characterName: 'Oak'
    })
    expect(mira.status).toBe(200)
    expect(rowan.status).toBe(200)

    const picture = await requestText(address.port, '/api/asset/picture', mira.cookie)
    expect(picture.status).toBe(200)
    expect(picture.bytes.subarray(0, 8).equals(PNG_1X1.subarray(0, 8))).toBe(true)

    const seen = await requestJson(address.port, 'GET', '/api/table', undefined, mira.cookie)
    expect(seen.status).toBe(200)
    expect(seen.body.view).toBe('map')
    expect(String(seen.body.imageUrl)).toMatch(/^\/api\/asset\/picture\?v=/)
    expect(seen.body.fog).toBe('AQ==')
    expect(seen.body.assignedTokenId).toBeNull()
    expect(Array.isArray(seen.body.tokens) && (seen.body.tokens as { id: string }[]).map((token) => token.id)).toEqual([
      'nessa',
      'bren',
      'cultist'
    ])

    const seatId = table.getState().seats.find((seat) => seat.username === 'mira')?.id
    if (!seatId) throw new Error('missing mira')
    await table.assignToken(seatId, 'nessa')
    expect(table.getState().seats.find((seat) => seat.username === 'mira')?.tokenLabel).toBe('Nessa Pike')

    const stolen = await requestJson(
      address.port,
      'POST',
      '/api/token-move',
      { tokenId: 'cultist', x: 0.2, y: 0.2 },
      mira.cookie
    )
    expect(stolen.status).toBe(403)

    const otherPc = await requestJson(
      address.port,
      'POST',
      '/api/token-move',
      { tokenId: 'bren', x: 0.2, y: 0.2 },
      mira.cookie
    )
    expect(otherPc.status).toBe(403)

    const fog = await requestJson(address.port, 'POST', '/api/fog', { fog: '' }, mira.cookie)
    expect(fog.status).toBe(403)

    const moved = await requestJson(
      address.port,
      'POST',
      '/api/token-move',
      { tokenId: 'nessa', x: 0.12, y: 0.11 },
      mira.cookie
    )
    expect(moved.status).toBe(200)
    const nessa = (moved.body.tokens as { id: string; x: number; y: number }[]).find((token) => token.id === 'nessa')
    expect(nessa?.x).toBeCloseTo(0.125)
    expect(nessa?.y).toBeCloseTo(0.125)
    expect(player.mapView?.tokens?.find((token) => token.id === 'nessa')?.x).toBeCloseTo(0.125)

    const saved = extractMapNote(await readFile(join(campaign, 'Maps', 'Cave.md'), 'utf8'))
    expect(saved?.tokens.find((token) => token.id === 'nessa')?.x).toBeCloseTo(0.125)

    const otherSeat = await requestJson(address.port, 'GET', '/api/table', undefined, rowan.cookie)
    const otherNessa = (otherSeat.body.tokens as { id: string; x: number }[]).find((token) => token.id === 'nessa')
    expect(otherNessa?.x).toBeCloseTo(0.125)

    player = {
      ...player,
      mapView: null,
      imageSrc: 'tabledm://file/?path=Maps%2FArt%2Fcave.png',
      imageTitle: 'Portrait'
    }
    const art = await requestJson(address.port, 'GET', '/api/table', undefined, mira.cookie)
    expect(art.body.view).toBe('art')
    expect(art.body.artFixed).toBe(true)
    expect(String(art.body.imageUrl)).toMatch(/^\/api\/asset\/picture\?v=/)
  })

  it('shows gallery slides after a map and returns to the map when the gallery stops', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tableside-vtt-art-'))
    const campaign = join(dir, 'campaign')
    await mkdir(join(campaign, 'Maps', 'Art'), { recursive: true })
    await mkdir(join(campaign, 'NPCs', 'Art'), { recursive: true })
    const mapPng = PNG_1X1
    const aldenPng = Buffer.concat([PNG_1X1, Buffer.from('alden')])
    const liraPng = Buffer.concat([PNG_1X1, Buffer.from('lira')])
    await writeFile(join(campaign, 'Maps', 'Art', 'cave.png'), mapPng)
    await writeFile(join(campaign, 'NPCs', 'Art', 'alden.png'), aldenPng)
    await writeFile(join(campaign, 'NPCs', 'Art', 'lira.png'), liraPng)
    await writeFile(
      join(campaign, 'Maps', 'Cave.md'),
      `# Cave

\`\`\`map
image: cave.png
pins: []
tokens: []
tokenScale: 0.05
fogSize: 8
fog: AQ==
\`\`\`
`,
      'utf8'
    )

    const mapState: PlayerState = {
      ...emptyPlayerState(),
      imageSrc: 'tabledm://file/?path=Maps%2FArt%2Fcave.png',
      imageTitle: 'Cave',
      mapView: {
        zoom: 1,
        centerX: 0.5,
        centerY: 0.5,
        fog: 'AQ==',
        fogSize: 8,
        tokens: []
      }
    }
    let player: PlayerState = mapState

    table = createVttTable({
      dataDir: dir,
      port: 0,
      bindHost: '127.0.0.1',
      advertiseHost: '127.0.0.1',
      getCampaignFolder: () => campaign,
      getPlayerState: () => player,
      setPlayerState: (next) => {
        player = next
      }
    })
    const shared = await table.share()
    const address = table.address()
    if (!address || !shared.tableLink) throw new Error('host did not start')
    const code = shared.tableLink.split('/t/')[1] ?? ''
    const mira = await requestJson(address.port, 'POST', '/api/register', {
      code,
      username: 'mira',
      password: 'longenough',
      confirmPassword: 'longenough',
      characterName: 'Sister Vale'
    })
    expect(mira.status).toBe(200)

    const mapSeen = await requestJson(address.port, 'GET', '/api/table', undefined, mira.cookie)
    expect(mapSeen.body.view).toBe('map')
    const mapPicture = await requestText(address.port, String(mapSeen.body.imageUrl), mira.cookie)
    expect(mapPicture.bytes.equals(mapPng)).toBe(true)

    player = {
      ...mapState,
      gallery: {
        title: 'Faces',
        slides: [
          { src: 'tabledm://file/?path=NPCs%2FArt%2Falden.png', label: 'Alden' },
          { src: 'tabledm://file/?path=NPCs%2FArt%2Flira.png', label: 'Lira' }
        ],
        index: 0,
        startedAt: 1
      }
    }
    const gallery = await requestJson(address.port, 'GET', '/api/table', undefined, mira.cookie)
    expect(gallery.body.view).toBe('art')
    expect(gallery.body.artFixed).toBe(true)
    expect(gallery.body.title).toBe('Alden')
    expect(gallery.body.imageUrl).not.toBe(mapSeen.body.imageUrl)
    const galleryPicture = await requestText(address.port, String(gallery.body.imageUrl), mira.cookie)
    expect(galleryPicture.bytes.equals(aldenPng)).toBe(true)

    player = {
      ...player,
      gallery: { ...player.gallery!, index: 1 }
    }
    const nextSlide = await requestJson(address.port, 'GET', '/api/table', undefined, mira.cookie)
    expect(nextSlide.body.view).toBe('art')
    expect(nextSlide.body.title).toBe('Lira')
    expect(nextSlide.body.imageUrl).not.toBe(gallery.body.imageUrl)
    const nextPicture = await requestText(address.port, String(nextSlide.body.imageUrl), mira.cookie)
    expect(nextPicture.bytes.equals(liraPng)).toBe(true)

    player = {
      ...mapState,
      mapView: null,
      imageSrc: 'tabledm://file/?path=NPCs%2FArt%2Falden.png',
      imageTitle: 'Alden Crowe'
    }
    const art = await requestJson(address.port, 'GET', '/api/table', undefined, mira.cookie)
    expect(art.body.view).toBe('art')
    expect(art.body.artFixed).toBe(true)
    const artPicture = await requestText(address.port, String(art.body.imageUrl), mira.cookie)
    expect(artPicture.bytes.equals(aldenPng)).toBe(true)

    player = mapState
    const mapAgain = await requestJson(address.port, 'GET', '/api/table', undefined, mira.cookie)
    expect(mapAgain.body.view).toBe('map')
    expect(mapAgain.body.artFixed).toBe(false)
    expect(mapAgain.body.imageUrl).toBe(mapSeen.body.imageUrl)
    const mapAgainPicture = await requestText(address.port, String(mapAgain.body.imageUrl), mira.cookie)
    expect(mapAgainPicture.bytes.equals(mapPng)).toBe(true)
  })
})
