import type { PlayerMapToken } from '../../../shared/types'
import { headingId, splitMarkdownSections } from './notes'
import { campaignFileUrl, portraitForNote, resolveImageRef, srdPortraitUrl, type CampaignImage } from './images'
import { extractStatblock } from './statblock'
import {
  MAP_FENCE,
  extractMapNote,
  parseCreatureSpace,
  tokenDiameter,
  type CreatureSpace,
  type MapToken
} from '../../../shared/mapNoteFence'

export {
  MAP_FENCE,
  SPACE_SQUARES,
  TOKEN_SCALE_DEFAULT,
  TOKEN_SCALE_MAX,
  TOKEN_SCALE_MIN,
  clamp01,
  clampTokenScale,
  extractMapNote,
  isBattleMap,
  isMapNote,
  mapShowsPinsToPlayers,
  nextPinLabel,
  parseCreatureSpace,
  parseMapKind,
  parseMapYaml,
  pinDisplayTitle,
  replaceMapFence,
  serializeMapYaml,
  tokenDiameter,
  uniquePinId,
  type CreatureSpace,
  type MapKind,
  type MapNoteData,
  type MapPin,
  type MapToken
} from '../../../shared/mapNoteFence'

export function creatureSpaceFromMarkdown(markdown: string): CreatureSpace {
  return parseCreatureSpace(extractStatblock(markdown)?.block.size)
}

export function mapOverviewMarkdown(markdown: string): string {
  const withoutFence = markdown.replace(MAP_FENCE, '').trim()
  const sections = splitMarkdownSections(withoutFence)
  const overview = sections.filter((section) => section.level <= 1)
  return overview.map((section) => section.markdown).join('\n\n').trim()
}

export function mapRoomMarkdown(markdown: string, heading: string): string | null {
  if (!heading.trim()) return null
  const want = headingId(heading)
  const withoutFence = markdown.replace(MAP_FENCE, '')
  const sections = splitMarkdownSections(withoutFence)
  const exact = sections.find((section) => headingId(section.heading) === want)
  if (exact) return exact.markdown.trim()
  const loose = sections.find(
    (section) =>
      headingId(section.heading).includes(want) || want.includes(headingId(section.heading))
  )
  return loose?.markdown.trim() ?? null
}

export function mapHeadings(markdown: string): string[] {
  const withoutFence = markdown.replace(MAP_FENCE, '')
  return splitMarkdownSections(withoutFence)
    .filter((section) => section.level === 2 && section.heading)
    .map((section) => section.heading.replace(/^\*+|\*+$/g, '').trim())
}

export function ensureHeading(markdown: string, heading: string): string {
  const name = heading.trim()
  if (!name) return markdown
  if (mapRoomMarkdown(markdown, name)) return markdown
  return `${markdown.trimEnd()}\n\n## ${name}\n\nRoom notes.\n`
}

export function mapImagePath(
  markdown: string,
  notePath: string,
  images: CampaignImage[]
): string | null {
  const data = extractMapNote(markdown)
  if (!data?.image) return null
  return resolveImageRef(data.image, notePath, images)
}

export function tokenPortraitPath(token: MapToken, images: CampaignImage[]): string | null {
  if (token.image) {
    const override = resolveImageRef(token.image, token.source || '', images)
    if (override) return override
  }
  if (token.source) {
    const fromSource = portraitForNote(token.source, images)
    if (fromSource) return fromSource
  }
  if (token.label) {
    const fromLabel = resolveImageRef(token.label, token.source || '', images)
    if (fromLabel) return fromLabel
  }
  return null
}

export function toPlayerMapToken(
  token: MapToken,
  images: CampaignImage[],
  tokenScale: number,
  hideBundled = false,
  overlayTags?: PlayerMapToken['overlayTags']
): PlayerMapToken {
  const path = tokenPortraitPath(token, images)
  const imageSrc = path
    ? campaignFileUrl(path)
    : token.kind === 'monster' && !hideBundled
      ? srdPortraitUrl(token.label)
      : null
  return {
    id: token.id,
    x: token.x,
    y: token.y,
    size: tokenDiameter(tokenScale, token.space),
    label: token.label,
    kind: token.kind,
    imageSrc,
    ...(overlayTags && overlayTags.length > 0 ? { overlayTags } : {})
  }
}
