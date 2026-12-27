import { createWriteStream } from 'node:fs'
import { chmod, mkdir } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { app, shell } from 'electron'
import { spawn } from 'node:child_process'
import {
  nativeUpdateOffer,
  pickNativeRelease,
  type NativeRelease,
  type NativeUpdateOffer
} from '../shared/nativeRelease'
import type { UpdateChannel } from '../shared/updateChannel'
import { APP_VERSION } from '../shared/version'

const RELEASES = 'https://api.github.com/repos/AxiumDND/tableside/releases?per_page=20'

export function linuxPackageKind(): 'appimage' | 'deb' {
  return process.env.APPIMAGE ? 'appimage' : 'deb'
}

export async function findNativeUpdate(channel: UpdateChannel): Promise<NativeUpdateOffer | null> {
  const response = await fetch(RELEASES, {
    headers: {
      Accept: 'application/vnd.github+json',
      'User-Agent': `Tableside/${APP_VERSION}`
    }
  })
  if (!response.ok) {
    throw new Error(`GitHub release list returned ${response.status}`)
  }
  const releases = (await response.json()) as NativeRelease[]
  const release = pickNativeRelease(releases, channel)
  if (!release) return null
  return nativeUpdateOffer(release, process.platform, linuxPackageKind(), APP_VERSION)
}

export async function downloadNativeUpdate(
  offer: NativeUpdateOffer,
  onProgress: (percent: number) => void
): Promise<string> {
  const folder = join(tmpdir(), 'tableside-native-update')
  await mkdir(folder, { recursive: true })
  const dest = join(folder, offer.assetName)
  const response = await fetch(offer.downloadUrl, {
    headers: {
      Accept: 'application/octet-stream',
      'User-Agent': `Tableside/${APP_VERSION}`
    },
    redirect: 'follow'
  })
  if (!response.ok || !response.body) {
    throw new Error(`Could not download ${offer.assetName}`)
  }
  const total = Number(response.headers.get('content-length') || offer.size || 0)
  const file = createWriteStream(dest)
  const reader = response.body.getReader()
  let received = 0
  try {
    while (true) {
      const { done, value } = await reader.read()
      if (done) break
      received += value.byteLength
      if (!file.write(Buffer.from(value))) {
        await new Promise<void>((resolve) => file.once('drain', resolve))
      }
      if (total > 0) onProgress(Math.max(0, Math.min(100, (received / total) * 100)))
    }
  } finally {
    await new Promise<void>((resolve, reject) => {
      file.end(() => resolve())
      file.on('error', reject)
    })
  }
  if (offer.kind === 'appimage') {
    await chmod(dest, 0o755)
  }
  return dest
}

export async function launchNativeInstaller(path: string, kind: NativeUpdateOffer['kind']): Promise<void> {
  if (kind === 'appimage') {
    spawn(path, [], { detached: true, stdio: 'ignore' }).unref()
    return
  }
  const opened = await shell.openPath(path)
  if (opened) {
    throw new Error(opened)
  }
}

export function quitAfterNativeLaunch(): void {
  setTimeout(() => app.quit(), 400)
}
