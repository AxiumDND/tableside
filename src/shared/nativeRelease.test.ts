import { describe, expect, it } from 'vitest'
import {
  isNativeDmAsset,
  nativeUpdateOffer,
  pickNativeRelease,
  type NativeRelease
} from './nativeRelease'

function release(
  tag: string,
  assets: string[],
  extra: Partial<NativeRelease> = {}
): NativeRelease {
  return {
    tag_name: tag,
    assets: assets.map((name) => ({
      name,
      browser_download_url: `https://example.test/${name}`,
      size: 10
    })),
    ...extra
  }
}

describe('native release handoff', () => {
  it('recognises cargo-packager DM packages and ignores Electron installers', () => {
    expect(isNativeDmAsset('Tableside_1.9.0_x64-setup.exe')).toBe(true)
    expect(isNativeDmAsset('Tableside_1.9.0_amd64.deb')).toBe(true)
    expect(isNativeDmAsset('Tableside_1.9.0_x86_64.AppImage')).toBe(true)
    expect(isNativeDmAsset('Tableside-Setup-1.8.44.exe')).toBe(false)
    expect(isNativeDmAsset('Tableside-1.8.44.AppImage')).toBe(false)
    expect(isNativeDmAsset('Tableside-Player_1.9.0_x64-setup.exe')).toBe(false)
  })

  it('keeps stable copies on Latest and lets beta see a native Pre-release', () => {
    const releases = [
      release('v1.9.0', ['Tableside_1.9.0_x64-setup.exe'], { prerelease: true }),
      release('v1.8.44', ['Tableside-Setup-1.8.44.exe', 'latest.yml'])
    ]
    expect(pickNativeRelease(releases, 'stable')).toBeNull()
    expect(pickNativeRelease(releases, 'beta')?.tag_name).toBe('v1.9.0')
  })

  it('offers the matching native package when it is newer than this Electron copy', () => {
    const rust = release('v1.9.0', [
      'Tableside_1.9.0_x64-setup.exe',
      'Tableside_1.9.0_amd64.deb',
      'Tableside_1.9.0_x86_64.AppImage',
      'Tableside-Player_1.9.0_x64-setup.exe'
    ])
    expect(nativeUpdateOffer(rust, 'win32', 'deb', '1.8.44')?.assetName).toBe(
      'Tableside_1.9.0_x64-setup.exe'
    )
    expect(nativeUpdateOffer(rust, 'linux', 'appimage', '1.8.44')?.assetName).toBe(
      'Tableside_1.9.0_x86_64.AppImage'
    )
    expect(nativeUpdateOffer(rust, 'linux', 'deb', '1.8.44')?.assetName).toBe(
      'Tableside_1.9.0_amd64.deb'
    )
    expect(nativeUpdateOffer(rust, 'win32', 'deb', '1.9.0')).toBeNull()
  })
})
