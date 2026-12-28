#!/usr/bin/env node
// Read-only verification of FFmpeg and its notices inside finished packages.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { hostPlatform, manifest, notice, sha256 } from './fetch.mjs'

const here = path.dirname(fileURLToPath(import.meta.url))
const native = path.resolve(here, '..')

async function checkBundle(directory, platform) {
  const entry = manifest.platforms[platform]
  const binary = path.join(directory, entry.binary)
  assert.equal(await sha256(binary), entry.binarySha256, `Unexpected FFmpeg binary: ${binary}`)
  if (platform === 'linux-x64') {
    assert.equal(fs.statSync(binary).mode & 0o111, 0o111, `${binary} is not executable by all users`)
  }
  for (const name of ['LGPL-3.0.txt', 'GPL-3.0.txt']) {
    assert.deepEqual(
      fs.readFileSync(path.join(directory, name)),
      fs.readFileSync(path.join(here, 'licenses', name)),
      `Missing or changed license: ${path.join(directory, name)}`
    )
  }
  assert.equal(fs.readFileSync(path.join(directory, 'NOTICE.txt'), 'utf8'), notice(entry))
  if (platform === hostPlatform()) {
    // Run with no system FFmpeg or other programs available through PATH.
    const output = execFileSync(binary, ['-hide_banner', '-version'], {
      env: { ...process.env, PATH: '' },
      encoding: 'utf8'
    })
    assert.ok(output.includes(manifest.version), `Unexpected FFmpeg version from ${binary}`)
  }
}

function only(directory, predicate) {
  const files = fs.readdirSync(directory).filter(predicate)
  assert.equal(files.length, 1, `Expected one matching package in ${directory}, found ${files.join(', ')}`)
  return path.join(directory, files[0])
}

async function main() {
  const platform = hostPlatform()
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'tableside-ffmpeg-packages-'))
  try {
    for (const [app, binary] of [
      ['tableside', 'Tableside'],
      ['tableside-player', 'Tableside-Player']
    ]) {
      const dist = path.join(native, 'apps', app, 'dist')
      if (platform === 'linux-x64') {
        const deb = only(dist, (name) => name.startsWith(`${binary}_`) && name.endsWith('.deb'))
        const debOut = path.join(temp, `${app}-deb`)
        execFileSync('dpkg-deb', ['-x', deb, debOut])
        assert.ok(fs.existsSync(path.join(debOut, 'usr/bin', binary)))
        const depends = execFileSync('dpkg-deb', ['-f', deb, 'Depends'], { encoding: 'utf8' })
        assert.ok(!/\bffmpeg\b/i.test(depends), `${deb} still depends on system FFmpeg: ${depends}`)
        await checkBundle(path.join(debOut, 'usr/lib', binary, 'ffmpeg'), platform)
        console.log(`Verified bundled FFmpeg in ${path.basename(deb)}`)

        const appimage = only(
          dist,
          (name) => name.startsWith(`${binary}_`) && name.endsWith('.AppImage')
        )
        const imageOut = path.join(temp, `${app}-appimage`)
        fs.mkdirSync(imageOut)
        execFileSync(appimage, ['--appimage-extract'], { cwd: imageOut, stdio: 'ignore' })
        const root = path.join(imageOut, 'squashfs-root')
        assert.ok(fs.existsSync(path.join(root, 'usr/bin', binary)))
        await checkBundle(path.join(root, 'usr/lib', binary, 'ffmpeg'), platform)
        console.log(`Verified bundled FFmpeg in ${path.basename(appimage)}`)
      } else {
        const installer = only(
          dist,
          (name) => name.startsWith(`${binary}_`) && name.endsWith('-setup.exe')
        )
        const sevenZip = [
          process.env.ProgramFiles && path.join(process.env.ProgramFiles, '7-Zip', '7z.exe'),
          'C:\\Program Files\\7-Zip\\7z.exe'
        ].find((candidate) => candidate && fs.existsSync(candidate)) ?? '7z'
        const output = path.join(temp, app)
        execFileSync(sevenZip, ['x', '-y', `-o${output}`, installer], {
          stdio: ['ignore', 'ignore', 'inherit']
        })
        await checkBundle(path.join(output, 'ffmpeg'), platform)
        console.log(`Verified bundled FFmpeg in ${path.basename(installer)}`)
      }
    }
  } finally {
    fs.rmSync(temp, { recursive: true, force: true })
  }
}

main().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
