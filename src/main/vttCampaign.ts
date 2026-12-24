import { existsSync } from 'node:fs'
import { readdir, readFile, writeFile } from 'node:fs/promises'
import { extname, join, relative } from 'node:path'
import { extractMapNote, replaceMapFence, type MapNoteData, type MapToken } from '../shared/mapNoteFence'
import { imageAspect, snapTokenPoint } from '../shared/mapSnap'
import { IMAGE_EXT } from '../shared/imageExt'
import { safeJoin } from './campaignFolder'
import { readImageSize } from './vttImageSize'

export type LiveMapNote = {
  path: string
  markdown: string
  data: MapNoteData
  imagePath: string | null
}

const FILE_MIME: Record<string, string> = {
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.gif': 'image/gif',
  '.svg': 'image/svg+xml',
  '.bmp': 'image/bmp'
}

export function mimeForPath(path: string): string {
  return FILE_MIME[extname(path).toLowerCase()] ?? 'application/octet-stream'
}

export function parseTabledmSrc(src: string | null | undefined): {
  kind: 'file' | 'srd-portrait' | 'srd-item' | 'srd-school' | 'stock-art' | 'npc-portrait'
  path?: string
  name?: string
  race?: string
  gender?: string
  id?: string
} | null {
  if (!src || !src.startsWith('tabledm://')) return null
  try {
    const url = new URL(src)
    if (url.hostname === 'file' || url.hostname === 'media') {
      const path = url.searchParams.get('path')
      return path ? { kind: 'file', path } : null
    }
    if (url.hostname === 'npc-portrait') {
      return {
        kind: 'npc-portrait',
        race: url.searchParams.get('race') ?? '',
        gender: url.searchParams.get('gender') ?? '',
        id: url.searchParams.get('id') ?? ''
      }
    }
    if (
      url.hostname === 'srd-portrait' ||
      url.hostname === 'srd-item' ||
      url.hostname === 'srd-school' ||
      url.hostname === 'stock-art'
    ) {
      return { kind: url.hostname, name: url.searchParams.get('name') ?? '' }
    }
  } catch {
    return null
  }
  return null
}

export function resolveCampaignFile(campaignFolder: string, relativePath: string): string | null {
  try {
    const full = safeJoin(campaignFolder, relativePath)
    return existsSync(full) ? full : null
  } catch {
    return null
  }
}

export function resolveTabledmFile(
  campaignFolder: string | null,
  src: string | null | undefined,
  resolveBundled?: (src: string) => string | null
): string | null {
  const parsed = parseTabledmSrc(src)
  if (!parsed) return null
  if (parsed.kind === 'file') {
    if (!campaignFolder || !parsed.path) return null
    return resolveCampaignFile(campaignFolder, parsed.path)
  }
  return resolveBundled?.(src ?? '') ?? null
}

function fold(value: string): string {
  return value.replaceAll('\\', '/').replace(/^\.\//, '').toLowerCase()
}

function resolveMapImage(notePath: string, image: string, files: string[]): string | null {
  const cleaned = image.replace(/^\[\[|\]\]$/g, '').replaceAll('\\', '/').trim()
  if (!cleaned) return null
  const exact = files.find((file) => fold(file) === fold(cleaned))
  if (exact) return exact
  const parent = notePath.includes('/') ? notePath.slice(0, notePath.lastIndexOf('/')) : ''
  const beside = parent ? `${parent}/${cleaned}` : cleaned
  const fromNote = files.find((file) => fold(file) === fold(beside))
  if (fromNote) return fromNote
  const art = parent ? `${parent}/Art/${cleaned.split('/').pop()}` : `Art/${cleaned.split('/').pop()}`
  const fromArt = files.find((file) => fold(file) === fold(art))
  if (fromArt) return fromArt
  const base = fold(cleaned.split('/').pop() ?? cleaned)
  return files.find((file) => fold(file.split('/').pop() ?? file) === base) ?? null
}

async function walkFiles(root: string, dir = root, out: string[] = []): Promise<string[]> {
  const entries = await readdir(dir, { withFileTypes: true })
  for (const entry of entries) {
    if (entry.name.startsWith('.')) continue
    const full = join(dir, entry.name)
    if (entry.isDirectory()) {
      await walkFiles(root, full, out)
      continue
    }
    out.push(relative(root, full).replaceAll('\\', '/'))
  }
  return out
}

export async function findLiveMapNote(
  campaignFolder: string,
  imageSrc: string | null | undefined
): Promise<LiveMapNote | null> {
  const parsed = parseTabledmSrc(imageSrc)
  if (!parsed || parsed.kind !== 'file' || !parsed.path) return null
  const files = await walkFiles(campaignFolder)
  const images = files.filter((file) => IMAGE_EXT.has(extname(file).toLowerCase()))
  const notes = files.filter((file) => file.toLowerCase().endsWith('.md'))
  for (const notePath of notes) {
    const markdown = await readFile(safeJoin(campaignFolder, notePath), 'utf8')
    const data = extractMapNote(markdown)
    if (!data) continue
    const imagePath = resolveMapImage(notePath, data.image, images)
    if (imagePath && fold(imagePath) === fold(parsed.path)) {
      return { path: notePath, markdown, data, imagePath }
    }
  }
  return null
}

export async function persistAssignedTokenMove(opts: {
  campaignFolder: string
  mapPath: string
  tokenId: string
  x: number
  y: number
}): Promise<{ data: MapNoteData; token: MapToken; markdown: string } | null> {
  const full = safeJoin(opts.campaignFolder, opts.mapPath)
  const markdown = await readFile(full, 'utf8')
  const data = extractMapNote(markdown)
  if (!data) return null
  const token = data.tokens.find((item) => item.id === opts.tokenId)
  if (!token) return null
  const imageRel = resolveMapImage(
    opts.mapPath,
    data.image,
    (await walkFiles(opts.campaignFolder)).filter((file) => IMAGE_EXT.has(extname(file).toLowerCase()))
  )
  const imageFull = imageRel ? resolveCampaignFile(opts.campaignFolder, imageRel) : null
  const size = imageFull ? await readImageSize(imageFull) : null
  const snapped = snapTokenPoint(
    opts.x,
    opts.y,
    data.tokenScale,
    token.space,
    imageAspect(size),
    data.gridX,
    data.gridY
  )
  const nextData: MapNoteData = {
    ...data,
    tokens: data.tokens.map((item) => (item.id === token.id ? { ...item, x: snapped.x, y: snapped.y } : item))
  }
  const nextMarkdown = replaceMapFence(markdown, nextData)
  await writeFile(full, nextMarkdown, 'utf8')
  const nextToken = nextData.tokens.find((item) => item.id === token.id)
  if (!nextToken) return null
  return { data: nextData, token: nextToken, markdown: nextMarkdown }
}

export async function mapAspectForNote(campaignFolder: string, note: LiveMapNote): Promise<number> {
  if (!note.imagePath) return 1
  const full = resolveCampaignFile(campaignFolder, note.imagePath)
  if (!full) return 1
  return imageAspect(await readImageSize(full))
}
