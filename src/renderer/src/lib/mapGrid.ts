import { TOKEN_SCALE_DEFAULT, clampTokenScale } from './mapNote'
import { gridOrigin, gridStepY, imageAspect, snapTokenPoint } from '../../../shared/mapSnap'

export { gridOrigin, gridStepY, imageAspect, snapTokenPoint }

/** One combat square on the table. Token snap and Medium diameter use this. */
export const FEET_PER_SQUARE = 5

const GRID_LINE_CAP = 200
const GRID_STEP_MIN = 0.004

/** Width-fraction length of a span. Near-axis clicks ignore the short side (printed grids). */
export function spanWidthFraction(
  a: { x: number; y: number },
  b: { x: number; y: number },
  aspect: number
): number {
  const dx = b.x - a.x
  const dy = (b.y - a.y) * (aspect > 0 ? aspect : 1)
  const ax = Math.abs(dx)
  const ay = Math.abs(dy)
  if (ax < 1e-9 && ay < 1e-9) return 0
  const angle = Math.atan2(ay, ax)
  const snap = (12 * Math.PI) / 180
  if (angle < snap) return ax
  if (angle > Math.PI / 2 - snap) return ay
  return Math.hypot(dx, dy)
}

/**
 * Convert a two-point span into a 5 ft cell size (width fraction).
 * `feet` is how long that span is on the table (default 5 = one square).
 */
export function cellFromSpan(
  a: { x: number; y: number },
  b: { x: number; y: number },
  feet: number,
  aspect: number
): number {
  const dist = spanWidthFraction(a, b, aspect)
  const squares = Math.max(0.2, clampScaleFeet(feet) / FEET_PER_SQUARE)
  if (dist < 1e-6) return TOKEN_SCALE_DEFAULT
  return clampTokenScale(dist / squares)
}

export function clampScaleFeet(value: number): number {
  if (!Number.isFinite(value)) return FEET_PER_SQUARE
  return Math.min(200, Math.max(5, Math.round(value)))
}

export function gridLinePositions(
  cell: number,
  aspect: number,
  originX = 0,
  originY = 0
): { vertical: number[]; horizontal: number[] } {
  const stepX = clampTokenScale(cell)
  const stepY = gridStepY(cell, aspect)
  if (stepX < GRID_STEP_MIN || stepY < GRID_STEP_MIN) return { vertical: [], horizontal: [] }
  const vertical = stepsUntil(stepX, originX)
  const horizontal = stepsUntil(stepY, originY)
  if (vertical.length > GRID_LINE_CAP || horizontal.length > GRID_LINE_CAP) {
    return { vertical: [], horizontal: [] }
  }
  return { vertical, horizontal }
}

function stepsUntil(step: number, origin: number): number[] {
  const out: number[] = []
  for (let v = gridOrigin(origin, step); v < 1 - 1e-9; v += step) {
    if (v > 1e-9) out.push(v)
  }
  return out
}
