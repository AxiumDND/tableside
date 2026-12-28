import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { afterEach, beforeEach, test } from 'node:test'
import { deflateRawSync, crc32 } from 'node:zlib'
import { hostPlatform, manifest, prepare } from './fetch.mjs'

let root
beforeEach(() => {
  root = fs.mkdtempSync(path.join(os.tmpdir(), 'tableside-ffmpeg-fetch-'))
})
afterEach(() => {
  fs.rmSync(root, { recursive: true, force: true })
})

const hash = (data) => createHash('sha256').update(data).digest('hex')

function zip(name, content) {
  const filename = Buffer.from(name)
  const compressed = deflateRawSync(content)
  const local = Buffer.alloc(30)
  local.writeUInt32LE(0x04034b50, 0)
  local.writeUInt16LE(20, 4)
  local.writeUInt16LE(8, 8)
  local.writeUInt32LE(crc32(content), 14)
  local.writeUInt32LE(compressed.length, 18)
  local.writeUInt32LE(content.length, 22)
  local.writeUInt16LE(filename.length, 26)

  const central = Buffer.alloc(46)
  central.writeUInt32LE(0x02014b50, 0)
  central.writeUInt16LE(20, 4)
  central.writeUInt16LE(20, 6)
  central.writeUInt16LE(8, 10)
  central.writeUInt32LE(crc32(content), 16)
  central.writeUInt32LE(compressed.length, 20)
  central.writeUInt32LE(content.length, 24)
  central.writeUInt16LE(filename.length, 28)

  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50, 0)
  end.writeUInt16LE(1, 8)
  end.writeUInt16LE(1, 10)
  end.writeUInt32LE(central.length + filename.length, 12)
  end.writeUInt32LE(local.length + filename.length + compressed.length, 16)
  return Buffer.concat([local, filename, compressed, central, filename, end])
}

function fixture(platform = 'windows-x64') {
  const windows = platform === 'windows-x64'
  const binary = windows ? 'ffmpeg.exe' : 'ffmpeg'
  const content = Buffer.from(`test executable for ${platform}`)
  let archive
  if (windows) {
    archive = zip(`test/bin/${binary}`, content)
  } else {
    const source = path.join(root, 'source')
    fs.mkdirSync(path.join(source, 'test/bin'), { recursive: true })
    fs.writeFileSync(path.join(source, 'test/bin', binary), content)
    const file = path.join(root, 'source.tar.xz')
    execFileSync('tar', ['-cJf', file, '-C', source, 'test'])
    archive = fs.readFileSync(file)
  }
  return {
    content,
    archive,
    entry: {
      archive: windows ? 'test.zip' : 'test.tar.xz',
      sha256: hash(archive),
      binary,
      binarySha256: hash(content)
    }
  }
}

async function checkPlatform(platform) {
  const f = fixture(platform)
  const destination = path.join(root, 'output')
  let downloads = 0
  const options = {
    platform,
    root: destination,
    archiveDir: '',
    entry: f.entry,
    fetchArchive: async (_url, file) => {
      downloads++
      fs.writeFileSync(file, f.archive)
    }
  }
  const bundle = await prepare(options)
  assert.deepEqual(fs.readFileSync(path.join(bundle, f.entry.binary)), f.content)
  assert.deepEqual(fs.readdirSync(bundle).sort(), [
    'GPL-3.0.txt',
    'LGPL-3.0.txt',
    'NOTICE.txt',
    f.entry.binary
  ].sort())
  assert.match(fs.readFileSync(path.join(bundle, 'NOTICE.txt'), 'utf8'), /FFmpeg source code:/)
  if (process.platform !== 'win32') {
    assert.equal(fs.statSync(path.join(bundle, f.entry.binary)).mode & 0o777, 0o755)
  }

  await prepare(options)
  assert.equal(downloads, 1)

  // A modified executable is replaced from the verified cached archive.
  fs.writeFileSync(path.join(bundle, f.entry.binary), 'modified')
  await prepare(options)
  assert.deepEqual(fs.readFileSync(path.join(bundle, f.entry.binary)), f.content)
  assert.equal(downloads, 1)
}

test('prepares and reuses the Windows bundle', () => checkPlatform('windows-x64'))

test('prepares and reuses the Linux bundle', { skip: process.platform !== 'linux' }, () =>
  checkPlatform('linux-x64')
)

test('rejects a download with an incorrect checksum', async () => {
  const f = fixture()
  const destination = path.join(root, 'output')
  await assert.rejects(
    prepare({
      platform: 'windows-x64',
      root: destination,
      archiveDir: '',
      entry: f.entry,
      fetchArchive: async (_url, file) => fs.writeFileSync(file, 'corrupted')
    }),
    /SHA-256 mismatch/
  )
  assert.equal(fs.existsSync(path.join(destination, 'bundle')), false)
  assert.deepEqual(fs.readdirSync(path.join(destination, '.cache')), [])
  assert.equal(fs.readdirSync(destination).some((name) => name.startsWith('.staging-')), false)
})

test('rejects an extracted binary with an incorrect checksum', async () => {
  const f = fixture()
  const destination = path.join(root, 'output')
  await assert.rejects(
    prepare({
      platform: 'windows-x64',
      root: destination,
      archiveDir: '',
      entry: { ...f.entry, binarySha256: '0'.repeat(64) },
      fetchArchive: async (_url, file) => fs.writeFileSync(file, f.archive)
    }),
    /SHA-256 mismatch/
  )
  assert.equal(fs.existsSync(path.join(destination, 'bundle')), false)
})

test('uses verified offline archives and rejects unsupported platforms', async () => {
  const f = fixture()
  const archives = path.join(root, 'archives')
  fs.mkdirSync(archives)
  fs.writeFileSync(path.join(archives, f.entry.archive), f.archive)
  const options = {
    platform: 'windows-x64',
    root: path.join(root, 'output'),
    archiveDir: archives,
    entry: f.entry,
    fetchArchive: async () => assert.fail('offline preparation must not download')
  }
  await prepare(options)
  fs.rmSync(path.join(options.root, 'bundle'), { recursive: true })
  fs.writeFileSync(path.join(archives, f.entry.archive), 'corrupted')
  await assert.rejects(prepare(options), /SHA-256 mismatch/)

  assert.equal(hostPlatform('win32', 'x64'), 'windows-x64')
  assert.equal(hostPlatform('linux', 'x64'), 'linux-x64')
  assert.throws(() => hostPlatform('linux', 'arm64'), /No bundled FFmpeg/)
  for (const entry of Object.values(manifest.platforms)) {
    assert.match(entry.sha256, /^[a-f0-9]{64}$/)
    assert.match(entry.binarySha256, /^[a-f0-9]{64}$/)
  }
})
