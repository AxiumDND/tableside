#!/usr/bin/env node
// Confirm a Windows PE is a GUI binary with an embedded icon resource.
import assert from 'node:assert/strict'
import fs from 'node:fs'

const IMAGE_SUBSYSTEM_WINDOWS_GUI = 2
const RT_ICON = 3
const RT_GROUP_ICON = 14

function u16(buf, offset) {
  return buf.readUInt16LE(offset)
}
function u32(buf, offset) {
  return buf.readUInt32LE(offset)
}

function rvaToOffset(buf, peOffset, rva) {
  const coff = peOffset + 4
  const sectionCount = u16(buf, coff + 2)
  const optionalSize = u16(buf, coff + 16)
  const sectionTable = coff + 20 + optionalSize
  for (let i = 0; i < sectionCount; i++) {
    const entry = sectionTable + i * 40
    const virtualSize = u32(buf, entry + 8)
    const virtualAddress = u32(buf, entry + 12)
    const rawSize = u32(buf, entry + 16)
    const rawPointer = u32(buf, entry + 20)
    const span = Math.max(virtualSize, rawSize)
    if (rva >= virtualAddress && rva < virtualAddress + span) {
      return rawPointer + (rva - virtualAddress)
    }
  }
  throw new Error(`RVA 0x${rva.toString(16)} is not in any section`)
}

function resourceTypes(buf, resourceOffset) {
  const named = u16(buf, resourceOffset + 12)
  const ids = u16(buf, resourceOffset + 14)
  const types = []
  for (let i = 0; i < named + ids; i++) {
    const entry = resourceOffset + 16 + i * 8
    const name = u32(buf, entry)
    if ((name & 0x80000000) === 0) {
      types.push(name)
    }
  }
  return types
}

export function inspectWindowsApp(file) {
  const buf = fs.readFileSync(file)
  assert.equal(buf.toString('ascii', 0, 2), 'MZ', `${file} is not a PE executable`)
  const peOffset = u32(buf, 0x3c)
  assert.equal(buf.toString('ascii', peOffset, peOffset + 4), 'PE\0\0', `${file} has no PE header`)
  const optional = peOffset + 24
  const magic = u16(buf, optional)
  assert.ok(magic === 0x10b || magic === 0x20b, `${file} has unknown optional header magic`)
  const subsystem = u16(buf, optional + 68)
  const dataDirectory = optional + (magic === 0x20b ? 112 : 96)
  const resourceRva = u32(buf, dataDirectory + 2 * 8)
  const resourceSize = u32(buf, dataDirectory + 2 * 8 + 4)
  const types =
    resourceRva && resourceSize
      ? resourceTypes(buf, rvaToOffset(buf, peOffset, resourceRva))
      : []
  return { subsystem, resourceRva, resourceSize, types }
}

function check(file) {
  const info = inspectWindowsApp(file)
  assert.equal(
    info.subsystem,
    IMAGE_SUBSYSTEM_WINDOWS_GUI,
    `${file} subsystem is ${info.subsystem}, expected Windows GUI (2)`
  )
  assert.ok(info.resourceRva && info.resourceSize, `${file} has no resource directory`)
  assert.ok(info.types.includes(RT_GROUP_ICON), `${file} is missing RT_GROUP_ICON`)
  assert.ok(info.types.includes(RT_ICON), `${file} is missing RT_ICON`)
  console.log(
    `${file}: GUI subsystem, icon resources (types ${info.types.join(', ')})`
  )
}

const files = process.argv.slice(2)
if (files.length === 0) {
  console.error('usage: node scripts/verify-windows-app-icon.mjs <exe>...')
  process.exit(2)
}
for (const file of files) {
  check(file)
}
