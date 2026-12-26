import { existsSync } from 'node:fs'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { X509Certificate } from 'node:crypto'
import { generate } from 'selfsigned'

export type TlsPem = {
  key: string
  cert: string
}

type TlsMeta = {
  names: string[]
}

function tlsDir(dataDir: string): string {
  return join(dataDir, 'vtt-tls')
}

function unique(values: string[]): string[] {
  return [...new Set(values.map((value) => value.trim()).filter(Boolean))].sort()
}

function certCovers(certPem: string, names: string[]): boolean {
  try {
    const cert = new X509Certificate(certPem)
    if (Date.parse(cert.validTo) <= Date.now() + 24 * 60 * 60 * 1000) return false
    const san = cert.subjectAltName ?? ''
    return names.every((name) => san.includes(name))
  } catch {
    return false
  }
}

export async function loadOrCreateLocalCert(dataDir: string, names: string[]): Promise<TlsPem> {
  const needed = unique(['localhost', '127.0.0.1', ...names])
  const dir = tlsDir(dataDir)
  const keyPath = join(dir, 'key.pem')
  const certPath = join(dir, 'cert.pem')
  const metaPath = join(dir, 'meta.json')
  if (existsSync(keyPath) && existsSync(certPath)) {
    const key = await readFile(keyPath, 'utf8')
    const cert = await readFile(certPath, 'utf8')
    if (certCovers(cert, needed)) return { key, cert }
  }

  const altNames = needed.map((name) =>
    /^\d{1,3}(\.\d{1,3}){3}$/.test(name) || name.includes(':')
      ? { type: 7 as const, ip: name }
      : { type: 2 as const, value: name }
  )
  const pems = await generate([{ name: 'commonName', value: 'Tableside local table' }], {
    keySize: 2048,
    algorithm: 'sha256',
    extensions: [
      { name: 'basicConstraints', cA: false },
      { name: 'keyUsage', digitalSignature: true, keyEncipherment: true },
      { name: 'extKeyUsage', serverAuth: true },
      { name: 'subjectAltName', altNames }
    ]
  })
  await mkdir(dir, { recursive: true })
  await writeFile(keyPath, pems.private, 'utf8')
  await writeFile(certPath, pems.cert, 'utf8')
  const meta: TlsMeta = { names: needed }
  await writeFile(metaPath, JSON.stringify(meta, null, 2), 'utf8')
  return { key: pems.private, cert: pems.cert }
}
