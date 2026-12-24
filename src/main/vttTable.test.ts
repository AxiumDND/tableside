import { mkdtemp, readFile } from 'node:fs/promises'
import { request as httpsRequest } from 'node:https'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import { createVttTable, type VttTable } from './vttTable'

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

function requestText(port: number, path: string): Promise<{ status: number; body: string }> {
  return new Promise((resolve, reject) => {
    const req = httpsRequest(
      { host: '127.0.0.1', port, path, method: 'GET', rejectUnauthorized: false },
      (res) => {
        const chunks: Buffer[] = []
        res.on('data', (chunk) => chunks.push(chunk as Buffer))
        res.on('end', () => {
          resolve({ status: res.statusCode ?? 0, body: Buffer.concat(chunks).toString('utf8') })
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
    expect(page.body).toContain('Map sync and token moves come next')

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
