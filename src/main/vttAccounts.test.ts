import { mkdtemp, readFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  createAccountStore,
  fileContainsPlaintextPassword,
  findAccount,
  hashPassword,
  loginAccount,
  publicSeat,
  registerAccount,
  resetAccountPassword,
  setAccountPassword,
  verifyPassword
} from './vttAccounts'

describe('VTT password hashes', () => {
  it('hashes a password and never stores the plaintext', async () => {
    const password = 'table-secret-9'
    const hashed = await hashPassword(password)
    expect(hashed.startsWith('scrypt$')).toBe(true)
    expect(hashed.includes(password)).toBe(false)
    expect(await verifyPassword(password, hashed)).toBe(true)
    expect(await verifyPassword('wrong-password', hashed)).toBe(false)
  })
})

describe('VTT account store', () => {
  it('persists accounts and hashes across reloads without plaintext', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tableside-vtt-'))
    const store = createAccountStore(dir)
    const file = await store.load()
    const created = await registerAccount(file, {
      username: 'mira',
      password: 'longenough',
      confirmPassword: 'longenough',
      characterName: 'Sister Vale'
    })
    expect(created.ok).toBe(true)
    await store.save(file)

    const raw = await readFile(store.path, 'utf8')
    expect(fileContainsPlaintextPassword(raw, 'longenough')).toBe(false)
    expect(raw).toContain('scrypt$')
    expect(raw).not.toContain('password":')

    const reloaded = await store.load()
    const account = findAccount(reloaded, 'MIRA')
    expect(account?.characterName).toBe('Sister Vale')
    const signedIn = await loginAccount(reloaded, { username: 'mira', password: 'longenough' })
    expect(signedIn.ok).toBe(true)
  })

  it('lets the DM reset a password so the player can set a new one', async () => {
    const dir = await mkdtemp(join(tmpdir(), 'tableside-vtt-'))
    const store = createAccountStore(dir)
    const file = await store.load()
    const created = await registerAccount(file, {
      username: 'mira',
      password: 'longenough',
      confirmPassword: 'longenough',
      characterName: 'Sister Vale'
    })
    if (!created.ok) throw new Error('register failed')
    resetAccountPassword(created.account)
    expect(publicSeat(created.account, false).status).toBe('reset')
    const blocked = await loginAccount(file, { username: 'mira', password: 'longenough' })
    expect(blocked.ok).toBe(false)
    if (blocked.ok) throw new Error('expected reset')
    expect(blocked.resetRequired).toBe(true)
    const next = await setAccountPassword(file, {
      username: 'mira',
      password: 'newpassword',
      confirmPassword: 'newpassword'
    })
    expect(next.ok).toBe(true)
    const signedIn = await loginAccount(file, { username: 'mira', password: 'newpassword' })
    expect(signedIn.ok).toBe(true)
    await store.save(file)
  })
})
