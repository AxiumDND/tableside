// Export the original Improvise, NPC, and Links panel data for the native app.
// Usage: node scripts/export-native-dm-tools.mjs
import { build } from 'esbuild'
import { mkdirSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const entry = `
export * from './src/shared/improviseRef'
export { NPC_NAME_CATALOGS } from './src/shared/npcNameLists'
export { NAME_FLAVOR_OPTIONS, NAME_FLAVOR_LISTS } from './src/shared/npcNameFlavors'
export { NPC_PORTRAIT_RACES } from './src/shared/npcPortraits'
export { NPC_STAT_OPTIONS } from './src/shared/npcQuickCreate'
export { statblockFenceForNpc } from './src/renderer/src/lib/npcCreate'
export { getSrd } from './src/renderer/src/lib/srd'
export { TABLE_LINK_CATEGORIES } from './src/shared/tableLinks'
`
const result = await build({
  stdin: { contents: entry, resolveDir: root, loader: 'ts' },
  bundle: true,
  write: false,
  platform: 'node',
  format: 'cjs',
  logLevel: 'error'
})
const module = { exports: {} }
new Function('module', 'exports', 'require', result.outputFiles[0].text)(
  module,
  module.exports,
  createRequire(import.meta.url)
)
const m = module.exports
const placeholder = 'ZZTABLESIDENPCNAMEZZ'
const stats = m.NPC_STAT_OPTIONS.map((option) => {
  const fence = m.statblockFenceForNpc(placeholder, option.id)
  const cr = m.getSrd(option.id)?.data?.cr
  return {
    ...option,
    fence: fence ? fence.replace(`name: ${placeholder}\n`, 'name: {{npc-name}}\n') : null,
    cr: cr != null && String(cr).trim() ? String(cr) : null
  }
})
const output = {
  improvise: {
    potions: m.HEALING_POTIONS,
    damage: m.IMPROVISED_DAMAGE,
    severity: m.DAMAGE_SEVERITY,
    fallingMax: m.FALLING_DAMAGE_MAX_DICE
  },
  npc: {
    catalogs: m.NPC_NAME_CATALOGS,
    flavorOptions: m.NAME_FLAVOR_OPTIONS,
    flavors: m.NAME_FLAVOR_LISTS,
    portraitRaces: m.NPC_PORTRAIT_RACES,
    stats
  },
  links: m.TABLE_LINK_CATEGORIES
}
const dest = resolve(root, 'native/crates/tableside-core/data/dm-tools.json')
mkdirSync(dirname(dest), { recursive: true })
writeFileSync(dest, JSON.stringify(output, null, 2) + '\n')
console.log(`Wrote ${dest}`)
