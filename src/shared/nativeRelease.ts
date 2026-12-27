import type { UpdateChannel } from './updateChannel'

export type NativeReleaseAsset = {
  name: string
  browser_download_url: string
  size?: number
}

export type NativeRelease = {
  tag_name: string
  draft?: boolean
  prerelease?: boolean
  assets: NativeReleaseAsset[]
}

export type NativePackageKind = 'nsis' | 'appimage' | 'deb'

export type NativeUpdateOffer = {
  version: string
  tag: string
  assetName: string
  downloadUrl: string
  size: number
  kind: NativePackageKind
}

const NATIVE_DM_ASSET =
  /^Tableside_(\d+\.\d+\.\d+)_(x64-setup\.exe|amd64\.deb|x86_64\.AppImage)$/

export function nativeReleaseVersion(tag: string): string {
  return tag.trim().replace(/^v/i, '')
}

export function compareVersions(left: string, right: string): number {
  const a = left.split('.').map((part) => Number.parseInt(part, 10) || 0)
  const b = right.split('.').map((part) => Number.parseInt(part, 10) || 0)
  const len = Math.max(a.length, b.length)
  for (let i = 0; i < len; i += 1) {
    const delta = (a[i] ?? 0) - (b[i] ?? 0)
    if (delta !== 0) return delta
  }
  return 0
}

export function isNativeDmAsset(name: string): boolean {
  return NATIVE_DM_ASSET.test(name)
}

export function nativePackageKind(name: string): NativePackageKind | null {
  if (name.endsWith('_x64-setup.exe')) return 'nsis'
  if (name.endsWith('_x86_64.AppImage')) return 'appimage'
  if (name.endsWith('_amd64.deb')) return 'deb'
  return null
}

export function preferredNativePackageKind(
  platform: NodeJS.Platform,
  linuxPackage: 'appimage' | 'deb'
): NativePackageKind {
  if (platform === 'win32') return 'nsis'
  return linuxPackage
}

export function pickNativeAsset(
  assets: NativeReleaseAsset[],
  kind: NativePackageKind
): NativeReleaseAsset | null {
  const match = assets.find((asset) => nativePackageKind(asset.name) === kind && isNativeDmAsset(asset.name))
  if (match) return match
  if (kind === 'deb') {
    return (
      assets.find(
        (asset) => nativePackageKind(asset.name) === 'appimage' && isNativeDmAsset(asset.name)
      ) ?? null
    )
  }
  return null
}

export function releaseHasNativeDm(release: NativeRelease): boolean {
  return release.assets.some((asset) => isNativeDmAsset(asset.name))
}

export function pickNativeRelease(
  releases: NativeRelease[],
  channel: UpdateChannel
): NativeRelease | null {
  const visible = releases.filter((release) => {
    if (release.draft) return false
    if (channel === 'stable' && release.prerelease) return false
    return releaseHasNativeDm(release)
  })
  visible.sort((left, right) =>
    compareVersions(nativeReleaseVersion(right.tag_name), nativeReleaseVersion(left.tag_name))
  )
  return visible[0] ?? null
}

export function nativeUpdateOffer(
  release: NativeRelease,
  platform: NodeJS.Platform,
  linuxPackage: 'appimage' | 'deb',
  currentVersion: string
): NativeUpdateOffer | null {
  const version = nativeReleaseVersion(release.tag_name)
  if (!version || compareVersions(version, currentVersion) <= 0) return null
  const asset = pickNativeAsset(release.assets, preferredNativePackageKind(platform, linuxPackage))
  const kind = asset ? nativePackageKind(asset.name) : null
  if (!asset || !kind) return null
  return {
    version,
    tag: release.tag_name,
    assetName: asset.name,
    downloadUrl: asset.browser_download_url,
    size: asset.size ?? 0,
    kind
  }
}
