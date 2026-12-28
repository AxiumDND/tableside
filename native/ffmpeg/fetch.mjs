#!/usr/bin/env node
// Downloads the pinned FFmpeg build used by the native Tableside packages.
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { Readable, Transform } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { createInflateRaw } from 'node:zlib'

const here = path.dirname(fileURLToPath(import.meta.url))
export const manifest = JSON.parse(fs.readFileSync(path.join(here, 'manifest.json'), 'utf8'))

export function hostPlatform(platform = process.platform, arch = process.arch) {
  const os = platform === 'win32' ? 'windows' : platform
  const key = `${os}-${arch}`
  if (!Object.hasOwn(manifest.platforms, key)) {
    throw new Error(`No bundled FFmpeg build is available for ${platform}/${arch}. Supported platforms: linux-x64, windows-x64.`)
  }
  return key
}

export function archiveUrl(entry) {
  return `https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/${manifest.release}/${entry.archive}`
}

export async function sha256(file) {
  const hash = createHash('sha256')
  for await (const chunk of fs.createReadStream(file)) hash.update(chunk)
  return hash.digest('hex')
}

export async function verify(file, expected) {
  const actual = await sha256(file)
  if (actual !== expected) {
    throw new Error(`SHA-256 mismatch for ${file}: expected ${expected}, got ${actual}`)
  }
}

async function matches(file, expected) {
  try {
    return fs.statSync(file).isFile() && (await sha256(file)) === expected
  } catch (error) {
    if (error.code === 'ENOENT') return false
    throw error
  }
}

function childEnv() {
  const env = { ...process.env }
  delete env.CARGO_PACKAGER_SIGN_PRIVATE_KEY
  delete env.CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD
  return env
}

async function download(url, destination) {
  let lastError
  for (let attempt = 1; attempt <= 3; attempt++) {
    try {
      const response = await fetch(url, {
        redirect: 'follow',
        signal: AbortSignal.timeout(10 * 60 * 1000)
      })
      if (!response.ok || !response.body) {
        throw new Error(`Downloading ${url} failed: HTTP ${response.status}`)
      }
      await pipeline(Readable.fromWeb(response.body), fs.createWriteStream(destination))
      return
    } catch (error) {
      lastError = error
      fs.rmSync(destination, { force: true })
      if (attempt < 3) {
        console.error(`Download attempt ${attempt} failed: ${error.message}. Retrying...`)
        await new Promise((resolve) => setTimeout(resolve, attempt * 1000))
      }
    }
  }
  throw lastError
}

function readAt(fd, length, position) {
  const buffer = Buffer.alloc(length)
  let read = 0
  while (read < length) {
    const count = fs.readSync(fd, buffer, read, length - read, position + read)
    if (count === 0) throw new Error('Unexpected end of ZIP archive')
    read += count
  }
  return buffer
}

// Extract one named file from a ZIP archive without relying on platform-specific tools.
export async function extractZipEntry(archive, name, destination) {
  const fd = fs.openSync(archive, 'r')
  let entry
  try {
    const size = fs.fstatSync(fd).size
    const tailSize = Math.min(size, 65557)
    const tail = readAt(fd, tailSize, size - tailSize)
    let end = -1
    for (let i = tail.length - 22; i >= 0; i--) {
      if (tail.readUInt32LE(i) === 0x06054b50) {
        end = i
        break
      }
    }
    if (end < 0) throw new Error('ZIP end of central directory not found')
    const count = tail.readUInt16LE(end + 10)
    const directorySize = tail.readUInt32LE(end + 12)
    const directoryOffset = tail.readUInt32LE(end + 16)
    const directory = readAt(fd, directorySize, directoryOffset)
    let offset = 0
    for (let i = 0; i < count; i++) {
      if (directory.readUInt32LE(offset) !== 0x02014b50) {
        throw new Error('Invalid ZIP central directory')
      }
      const method = directory.readUInt16LE(offset + 10)
      const compressed = directory.readUInt32LE(offset + 20)
      const uncompressed = directory.readUInt32LE(offset + 24)
      const nameLength = directory.readUInt16LE(offset + 28)
      const extraLength = directory.readUInt16LE(offset + 30)
      const commentLength = directory.readUInt16LE(offset + 32)
      const localOffset = directory.readUInt32LE(offset + 42)
      const entryName = directory.toString('utf8', offset + 46, offset + 46 + nameLength)
      if (entryName === name) {
        const local = readAt(fd, 30, localOffset)
        if (local.readUInt32LE(0) !== 0x04034b50) throw new Error('Invalid ZIP local header')
        const start = localOffset + 30 + local.readUInt16LE(26) + local.readUInt16LE(28)
        entry = { method, compressed, uncompressed, start }
        break
      }
      offset += 46 + nameLength + extraLength + commentLength
    }
  } finally {
    fs.closeSync(fd)
  }
  if (!entry) throw new Error(`${name} not found in ${archive}`)
  const input = fs.createReadStream(archive, {
    start: entry.start,
    end: entry.start + entry.compressed - 1
  })
  let written = 0
  const counter = new Transform({
    transform(chunk, _encoding, callback) {
      written += chunk.length
      callback(null, chunk)
    }
  })
  const output = fs.createWriteStream(destination)
  if (entry.method === 8) {
    await pipeline(input, createInflateRaw(), counter, output)
  } else if (entry.method === 0) {
    await pipeline(input, counter, output)
  } else {
    input.destroy()
    throw new Error(`Unsupported ZIP compression method ${entry.method}`)
  }
  if (written !== entry.uncompressed) throw new Error(`Incomplete ZIP entry ${name}`)
}

export function notice(entry) {
  return `FFmpeg ${manifest.version}

Tableside includes an unmodified FFmpeg executable as a separate program.
FFmpeg is licensed under the GNU Lesser General Public License, version 3 or later.
See LGPL-3.0.txt and GPL-3.0.txt in this directory.

FFmpeg project: https://ffmpeg.org/
FFmpeg licensing: https://ffmpeg.org/legal.html
FFmpeg source code: ${manifest.source}
Build scripts and third-party library sources: ${manifest.buildSource}
Original download: ${archiveUrl(entry)}
Original download SHA-256: ${entry.sha256}

The included FFmpeg build also contains third-party libraries under their own licenses.
Run the FFmpeg executable in this directory with -version to see its build configuration,
and with -L to display its license information.
`
}

export async function prepare({
  platform = hostPlatform(),
  root = here,
  archiveDir = process.env.TABLESIDE_FFMPEG_ARCHIVE_DIR,
  entry = manifest.platforms[platform],
  fetchArchive = download
} = {}) {
  if (!entry) throw new Error(`Unsupported FFmpeg platform: ${platform}`)
  fs.mkdirSync(root, { recursive: true })
  const bundle = path.join(root, 'bundle')
  const cache = path.join(root, '.cache')
  const notices = {
    'LGPL-3.0.txt': fs.readFileSync(path.join(here, 'licenses', 'LGPL-3.0.txt')),
    'GPL-3.0.txt': fs.readFileSync(path.join(here, 'licenses', 'GPL-3.0.txt')),
    'NOTICE.txt': Buffer.from(notice(entry))
  }

  let valid = await matches(path.join(bundle, entry.binary), entry.binarySha256)
  if (valid) {
    const expectedFiles = [entry.binary, ...Object.keys(notices)].sort()
    valid = JSON.stringify(fs.readdirSync(bundle).sort()) === JSON.stringify(expectedFiles)
    for (const [name, content] of Object.entries(notices)) {
      if (!valid) break
      valid = fs.readFileSync(path.join(bundle, name)).equals(content)
    }
  }
  if (valid) {
    if (process.platform !== 'win32') fs.chmodSync(path.join(bundle, entry.binary), 0o755)
    console.log(`Using verified FFmpeg ${manifest.version} for ${platform}`)
    return bundle
  }

  fs.mkdirSync(cache, { recursive: true })
  const temp = fs.mkdtempSync(path.join(root, '.staging-'))
  try {
    let archive
    if (archiveDir) {
      archive = path.resolve(archiveDir, entry.archive)
      await verify(archive, entry.sha256)
    } else {
      archive = path.join(cache, entry.archive)
      if (!(await matches(archive, entry.sha256))) {
        fs.rmSync(archive, { force: true })
        const partial = path.join(temp, entry.archive)
        console.log(`Downloading ${archiveUrl(entry)}`)
        await fetchArchive(archiveUrl(entry), partial)
        await verify(partial, entry.sha256)
        fs.renameSync(partial, archive)
      }
    }

    const staged = path.join(temp, 'bundle')
    fs.mkdirSync(staged)
    const binary = path.join(staged, entry.binary)
    const prefix = entry.archive.replace(/\.(tar\.xz|zip)$/, '')
    const member = `${prefix}/bin/${entry.binary}`
    if (entry.archive.endsWith('.zip')) {
      await extractZipEntry(archive, member, binary)
    } else {
      const extracted = path.join(temp, 'extracted')
      fs.mkdirSync(extracted)
      execFileSync('tar', ['-xJf', archive, '-C', extracted, member], {
        env: childEnv(),
        stdio: 'inherit'
      })
      fs.renameSync(path.join(extracted, ...member.split('/')), binary)
    }
    await verify(binary, entry.binarySha256)
    if (process.platform !== 'win32') fs.chmodSync(binary, 0o755)
    for (const [name, content] of Object.entries(notices)) {
      fs.writeFileSync(path.join(staged, name), content, { mode: 0o644 })
    }
    fs.rmSync(bundle, { recursive: true, force: true })
    fs.renameSync(staged, bundle)
    console.log(`Prepared verified FFmpeg ${manifest.version} for ${platform} in ${bundle}`)
    return bundle
  } finally {
    fs.rmSync(temp, { recursive: true, force: true })
  }
}

async function main() {
  const args = process.argv.slice(2)
  let platform
  if (args.length === 2 && args[0] === '--platform') {
    platform = args[1]
    if (!Object.hasOwn(manifest.platforms, platform)) {
      throw new Error(`Unsupported FFmpeg platform: ${platform}`)
    }
  } else if (args.length !== 0) {
    throw new Error('Usage: node native/ffmpeg/fetch.mjs [--platform linux-x64|windows-x64]')
  }
  await prepare({ platform: platform ?? hostPlatform() })
}

if (
  process.argv[1] &&
  fs.existsSync(process.argv[1]) &&
  pathToFileURL(fs.realpathSync(process.argv[1])).href === import.meta.url
) {
  main().catch((error) => {
    console.error(`Could not prepare bundled FFmpeg: ${error.message}`)
    process.exitCode = 1
  })
}
