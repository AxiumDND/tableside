import {
  SPACE_SQUARES,
  clamp01,
  clampTokenScale,
  type CreatureSpace
} from './mapNoteFence'

/** Height / width of the map image. */
export function imageAspect(size: { w: number; h: number } | null | undefined): number {
  if (!size || size.w <= 0 || size.h <= 0) return 1
  return size.h / size.w
}

export function gridStepY(cell: number, aspect: number): number {
  const safe = clampTokenScale(cell)
  if (aspect <= 0) return safe
  return safe / aspect
}

export function gridOrigin(value: number, step: number): number {
  if (step <= 0) return 0
  const offset = ((value % step) + step) % step
  return offset < 1e-9 || Math.abs(offset - step) < 1e-9 ? 0 : offset
}

/**
 * Snap a token center onto the 5 ft grid.
 * Odd spaces land on cell centers; even spaces land on vertices.
 */
export function snapTokenPoint(
  x: number,
  y: number,
  cell: number,
  space: CreatureSpace,
  aspect: number,
  originX = 0,
  originY = 0
): { x: number; y: number } {
  const stepX = clampTokenScale(cell)
  const stepY = gridStepY(cell, aspect)
  if (stepX <= 0 || stepY <= 0) return { x: clamp01(x), y: clamp01(y) }
  const squares = SPACE_SQUARES[space] >= 1 ? SPACE_SQUARES[space] : 1
  const even = squares % 2 === 0
  const baseX = gridOrigin(originX, stepX)
  const baseY = gridOrigin(originY, stepY)
  const offsetX = even ? baseX : baseX + stepX / 2
  const offsetY = even ? baseY : baseY + stepY / 2
  return {
    x: clamp01(snapTo(x, stepX, offsetX)),
    y: clamp01(snapTo(y, stepY, offsetY))
  }
}

function snapTo(value: number, step: number, offset: number): number {
  return Math.round((value - offset) / step) * step + offset
}
