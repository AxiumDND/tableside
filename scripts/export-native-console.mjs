// Export the original console's templates and reference data for the native app.
// Usage: node scripts/export-native-console.mjs
import { build } from 'esbuild'
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const entry = `
export { packLookupRecords } from './src/renderer/src/lib/systemLookup'
export { SYSTEM_PACKS, overviewMarkdown } from './src/shared/systemPack'
export { templatesFor } from './src/shared/systemTemplates'
export { TEMPLATE_FILE_NAMES, TEMPLATE_PLACEHOLDERS } from './src/shared/sheetTemplates'
export { NIGHTSHEET_CRAWL_SAMPLE } from './src/shared/openingCrawl'
export { NIGHTSHEET_LEGEND_SAMPLE } from './src/shared/openingLegend'
export { STOCK_ART } from './src/shared/stockArt'
export { BOOKS_README } from './src/shared/books'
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
const systems = {}
for (const id of ['dnd5e', 'pf2e', 'v5']) {
  const pack = m.SYSTEM_PACKS[id]
  systems[id] = {
    label: pack.label,
    blurb: pack.blurb,
    attribution: pack.attribution,
    disclaimer: pack.officialDisclaimer,
    filters: pack.lookupFilters,
    sourceLabel: pack.lookupSourceLabel,
    overview: m.overviewMarkdown(id, '{{campaign}}'),
    templates: m.templatesFor(id),
    records: m.packLookupRecords(id)
  }
}
const output = {
  systems,
  templateFiles: m.TEMPLATE_FILE_NAMES,
  templatePlaceholders: m.TEMPLATE_PLACEHOLDERS,
  crawl: m.NIGHTSHEET_CRAWL_SAMPLE,
  legend: m.NIGHTSHEET_LEGEND_SAMPLE,
  stockArt: m.STOCK_ART,
  booksReadme: m.BOOKS_README
}
const dest = resolve(root, 'native/crates/tableside-core/data/console.json')
mkdirSync(dirname(dest), { recursive: true })
writeFileSync(dest, JSON.stringify(output) + '\n')
console.log(`Wrote ${dest}`)
