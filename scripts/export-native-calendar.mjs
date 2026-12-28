// Export calendar presets and Quick links reference data for the native app.
// Usage: node scripts/export-native-calendar.mjs
import { build } from 'esbuild'
import { writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const entry = `
export { calendarPreset, CALENDAR_TYPE_OPTIONS } from './src/shared/calendarPresets'
export { lookupConditions, lookupSkills, DND5E_QUICK_SKILLS } from './src/renderer/src/lib/quickLinks'
`
const result = await build({
  stdin: { contents: entry, resolveDir: root, loader: 'ts' },
  bundle: true,
  write: false,
  platform: 'node',
  format: 'cjs',
  loader: { '.json': 'json' },
  logLevel: 'error'
})
const module = { exports: {} }
new Function('module', 'exports', 'require', result.outputFiles[0].text)(
  module,
  module.exports,
  (await import('node:module')).createRequire(import.meta.url)
)
const m = module.exports
const presets = {}
for (const option of m.CALENDAR_TYPE_OPTIONS) presets[option.id] = m.calendarPreset(option.id)
// Gregorian defaults to the local civil date when the native app runs.
presets.gregorian.now = { year: 1, unitIndex: 0, day: 1, hour: 9 }
const conditions = {}
for (const id of ['dnd5e', 'pf2e', 'v5']) conditions[id] = m.lookupConditions(id)
const dest = resolve(root, 'native/crates/tableside-core/data/calendar.json')
writeFileSync(
  dest,
  JSON.stringify({ presets, options: m.CALENDAR_TYPE_OPTIONS, conditions, skills: m.DND5E_QUICK_SKILLS }, null, 2) + '\n'
)
console.log(`Wrote ${dest}`)
