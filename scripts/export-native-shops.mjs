// Export shop catalogs from the original app for the native renderer.
// Usage: node scripts/export-native-shops.mjs
import { build } from 'esbuild'
import { writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const entry = `
export { SHOP_CATALOGS } from './src/shared/shopCatalogs'
export { shopHandPickOffers } from './src/shared/shopStock'
export { STOCK_ART } from './src/shared/stockArt'
export { AXIUM_GOODS } from './src/shared/tradeGoods'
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
new Function('module', 'exports', result.outputFiles[0].text)(module, module.exports)
const m = module.exports
const output = {
  catalogs: Object.entries(m.SHOP_CATALOGS).map(([id, catalog]) => ({
    ...catalog,
    id,
    picks: m.shopHandPickOffers(id)
  })),
  stockArt: m.STOCK_ART,
  tradeGoods: m.AXIUM_GOODS.map((item) => item.name)
}
const dest = resolve(root, 'native/crates/tableside-core/data/shops.json')
writeFileSync(dest, JSON.stringify(output) + '\n')
console.log(`Wrote ${dest}`)
