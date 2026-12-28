import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..')

function workflow(name: string): string {
  return readFileSync(resolve(ROOT, '.github/workflows', name), 'utf8')
}

/** Body of a top-level job (`  jobId:`) through the next job or EOF. */
function jobBody(yaml: string, jobId: string): string {
  const lines = yaml.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n')
  const start = lines.findIndex((line) => line === `  ${jobId}:`)
  if (start < 0) throw new Error(`missing job ${jobId}`)
  let end = lines.length
  for (let i = start + 1; i < lines.length; i += 1) {
    if (/^ {2}[A-Za-z0-9_-]+:\s*$/.test(lines[i])) {
      end = i
      break
    }
  }
  return lines.slice(start, end).join('\n')
}

function runCommands(job: string): string[] {
  return [...job.matchAll(/^[ \t]+- run: (.+)$/gm)].map((match) => match[1])
}

describe('CI workflows', () => {
  it('runs the same Ubuntu PR checks before tagged platform packages', () => {
    const prChecks = jobBody(workflow('build.yml'), 'checks')
    const releaseChecks = jobBody(workflow('release.yml'), 'checks')
    expect(runCommands(releaseChecks)).toEqual(runCommands(prChecks))
    expect(releaseChecks).toMatch(/node-version: 22/)
    expect(jobBody(workflow('release.yml'), 'windows')).toMatch(/needs: \[checks, release-type\]/)
    expect(jobBody(workflow('release.yml'), 'linux')).toMatch(/needs: \[checks, release-type\]/)
    expect(runCommands(jobBody(workflow('release.yml'), 'linux'))).toContain('npm run dist:linux')
  })

  it('finds jobs when workflow YAML uses CRLF line endings', () => {
    const crlf = workflow('release.yml').replace(/\n/g, '\r\n')
    expect(runCommands(jobBody(crlf, 'checks'))).toContain('npm run lint')
    expect(jobBody(crlf, 'windows')).toMatch(/needs: \[checks, release-type\]/)
    expect(jobBody(crlf, 'linux')).toMatch(/needs: \[checks, release-type\]/)
  })

  it('publishes every v* tag as a pre-release until it is promoted', () => {
    const publish = jobBody(workflow('release.yml'), 'publish')
    expect(publish).toMatch(/needs:\s*\[windows,\s*linux\]/)
    expect(publish).toMatch(/prerelease:\s*true/)
    expect(publish).toMatch(/make_latest:\s*false/)
  })

  it('publishes native DM and player packages only after verifying their signatures', () => {
    const yaml = workflow('release.yml')
    expect(jobBody(yaml, 'release-type')).toContain('native-release.mjs preflight')
    for (const platform of ['windows', 'linux']) {
      expect(jobBody(yaml, platform)).toContain("if: needs.release-type.outputs.kind == 'electron'")
      const native = jobBody(yaml, `native-${platform}`)
      expect(native).toMatch(/needs: \[checks, release-type\]/)
      expect(native).toContain("if: needs.release-type.outputs.kind == 'native'")
      expect(native).toContain('secrets.CARGO_PACKAGER_SIGN_PRIVATE_KEY')
      expect(native).toContain('secrets.CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD')
      expect(native).toContain('is required to publish a native release')
      const verify = native.indexOf(`native-release.mjs collect "$GITHUB_REF_NAME" ${platform}`)
      expect(verify).toBeGreaterThan(-1)
      expect(native.indexOf('actions/upload-artifact')).toBeGreaterThan(verify)
    }
    const publish = jobBody(yaml, 'publish-native')
    expect(publish).toMatch(/needs: \[release-type, native-windows, native-linux\]/)
    expect(publish).toMatch(/prerelease:\s*true/)
    expect(publish).toMatch(/make_latest:\s*false/)
    const verify = publish.indexOf('native-release.mjs verify')
    expect(verify).toBeGreaterThan(-1)
    expect(publish.indexOf('softprops/action-gh-release')).toBeGreaterThan(verify)

    const promote = workflow('promote-release.yml')
    expect(promote.indexOf('native-release.mjs verify')).toBeGreaterThan(-1)
    expect(promote.indexOf('gh release edit')).toBeGreaterThan(promote.indexOf('native-release.mjs verify'))
  })

  it('uses bash for every Windows release step that reads bash environment variables', () => {
    const yaml = workflow('release.yml')
    for (const id of ['windows', 'native-windows']) {
      const job = jobBody(yaml, id)
      const steps = job.split(/\n(?= {6}- )/)
      for (const step of steps) {
        if (/\$[A-Z_][A-Z0-9_]*/.test(step)) {
          expect(step, step).toMatch(/shell: bash/)
        }
      }
    }
  })

  it('promotes a chosen tag to GitHub Latest', () => {
    const yaml = workflow('promote-release.yml')
    expect(yaml).toMatch(/workflow_dispatch/)
    expect(yaml).toMatch(/gh release edit/)
    expect(yaml).toMatch(/--prerelease=false/)
    expect(yaml).toMatch(/--latest/)
  })
})
