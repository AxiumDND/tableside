import { inflateSync, deflateSync } from 'node:zlib'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

// Rebuilds the shipped Campaign Tome icons from the 512px master.
// Run: node scripts/make-app-icon.mjs

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const masterPath = join(root, 'scripts', 'campaign-tome-master.png')
const ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]

function crc32(buf) {
  let crc = 0xffffffff
  for (const byte of buf) {
    crc ^= byte
    for (let i = 0; i < 8; i += 1) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0)
  }
  return (crc ^ 0xffffffff) >>> 0
}

function pngChunk(type, data) {
  const tag = Buffer.from(type)
  const len = Buffer.alloc(4)
  len.writeUInt32BE(data.length)
  const crc = Buffer.alloc(4)
  crc.writeUInt32BE(crc32(Buffer.concat([tag, data])))
  return Buffer.concat([len, tag, data, crc])
}

function encodePng(width, height, rgba) {
  const stride = width * 4 + 1
  const raw = Buffer.alloc(stride * height)
  for (let y = 0; y < height; y += 1) {
    raw[y * stride] = 0
    rgba.copy(raw, y * stride + 1, y * width * 4, (y + 1) * width * 4)
  }
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(width, 0)
  ihdr.writeUInt32BE(height, 4)
  ihdr[8] = 8
  ihdr[9] = 6
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', deflateSync(raw, { level: 9 })),
    pngChunk('IEND', Buffer.alloc(0))
  ])
}

function paeth(a, b, c) {
  const p = a + b - c
  const pa = Math.abs(p - a)
  const pb = Math.abs(p - b)
  const pc = Math.abs(p - c)
  if (pa <= pb && pa <= pc) return a
  if (pb <= pc) return b
  return c
}

function decodePng(buf) {
  if (buf.subarray(0, 8).toString('binary') !== '\x89PNG\r\n\x1a\n') {
    throw new Error('campaign tome master is not a PNG')
  }
  let offset = 8
  let width = 0
  let height = 0
  let colorType = 0
  const idat = []
  while (offset + 8 <= buf.length) {
    const length = buf.readUInt32BE(offset)
    const type = buf.subarray(offset + 4, offset + 8).toString('ascii')
    const data = buf.subarray(offset + 8, offset + 8 + length)
    if (type === 'IHDR') {
      width = data.readUInt32BE(0)
      height = data.readUInt32BE(4)
      const bitDepth = data[8]
      colorType = data[9]
      const interlace = data[12]
      if (bitDepth !== 8 || (colorType !== 2 && colorType !== 6) || interlace !== 0) {
        throw new Error('campaign tome master must be an 8-bit RGB or RGBA PNG')
      }
    } else if (type === 'IDAT') {
      idat.push(data)
    } else if (type === 'IEND') {
      break
    }
    offset += 12 + length
  }
  const bpp = colorType === 6 ? 4 : 3
  const stride = width * bpp
  const inflated = inflateSync(Buffer.concat(idat))
  const rgba = Buffer.alloc(width * height * 4)
  let src = 0
  let prev = Buffer.alloc(stride)
  for (let y = 0; y < height; y += 1) {
    const filter = inflated[src]
    src += 1
    const row = Buffer.from(inflated.subarray(src, src + stride))
    src += stride
    for (let i = 0; i < stride; i += 1) {
      const a = i >= bpp ? row[i - bpp] : 0
      const b = prev[i]
      const c = i >= bpp ? prev[i - bpp] : 0
      if (filter === 1) row[i] = (row[i] + a) & 255
      else if (filter === 2) row[i] = (row[i] + b) & 255
      else if (filter === 3) row[i] = (row[i] + ((a + b) >> 1)) & 255
      else if (filter === 4) row[i] = (row[i] + paeth(a, b, c)) & 255
      else if (filter !== 0) throw new Error(`unsupported PNG filter ${filter}`)
    }
    for (let x = 0; x < width; x += 1) {
      const di = (y * width + x) * 4
      const si = x * bpp
      rgba[di] = row[si]
      rgba[di + 1] = row[si + 1]
      rgba[di + 2] = row[si + 2]
      rgba[di + 3] = bpp === 4 ? row[si + 3] : 255
    }
    prev = row
  }
  return { width, height, rgba }
}

function resizeArea(src, sw, sh, size) {
  const dst = Buffer.alloc(size * size * 4)
  for (let y = 0; y < size; y += 1) {
    const y0 = (y * sh) / size
    const y1 = ((y + 1) * sh) / size
    const iy0 = Math.floor(y0)
    const iy1 = Math.min(sh, Math.ceil(y1))
    for (let x = 0; x < size; x += 1) {
      const x0 = (x * sw) / size
      const x1 = ((x + 1) * sw) / size
      const ix0 = Math.floor(x0)
      const ix1 = Math.min(sw, Math.ceil(x1))
      let r = 0
      let g = 0
      let b = 0
      let a = 0
      let weight = 0
      for (let sy = iy0; sy < iy1; sy += 1) {
        const cy = Math.min(y1, sy + 1) - Math.max(y0, sy)
        if (cy <= 0) continue
        for (let sx = ix0; sx < ix1; sx += 1) {
          const cx = Math.min(x1, sx + 1) - Math.max(x0, sx)
          if (cx <= 0) continue
          const w = cx * cy
          const i = (sy * sw + sx) * 4
          r += src[i] * w
          g += src[i + 1] * w
          b += src[i + 2] * w
          a += src[i + 3] * w
          weight += w
        }
      }
      const di = (y * size + x) * 4
      dst[di] = Math.round(r / weight)
      dst[di + 1] = Math.round(g / weight)
      dst[di + 2] = Math.round(b / weight)
      dst[di + 3] = Math.round(a / weight)
    }
  }
  return dst
}

function dib32(size, rgba) {
  const header = Buffer.alloc(40)
  header.writeUInt32LE(40, 0)
  header.writeInt32LE(size, 4)
  header.writeInt32LE(size * 2, 8)
  header.writeUInt16LE(1, 12)
  header.writeUInt16LE(32, 14)
  const xor = Buffer.alloc(size * size * 4)
  for (let y = 0; y < size; y += 1) {
    const srcY = size - 1 - y
    for (let x = 0; x < size; x += 1) {
      const si = (srcY * size + x) * 4
      const di = (y * size + x) * 4
      xor[di] = rgba[si + 2]
      xor[di + 1] = rgba[si + 1]
      xor[di + 2] = rgba[si]
      xor[di + 3] = rgba[si + 3]
    }
  }
  const andRow = Math.ceil(size / 32) * 4
  const andMask = Buffer.alloc(andRow * size)
  return Buffer.concat([header, xor, andMask])
}

function encodeIco(images) {
  const count = images.length
  const header = Buffer.alloc(6)
  header.writeUInt16LE(0, 0)
  header.writeUInt16LE(1, 2)
  header.writeUInt16LE(count, 4)
  const entries = []
  const blobs = []
  let offset = 6 + 16 * count
  for (const image of images) {
    const entry = Buffer.alloc(16)
    entry.writeUInt8(image.size >= 256 ? 0 : image.size, 0)
    entry.writeUInt8(image.size >= 256 ? 0 : image.size, 1)
    entry.writeUInt16LE(1, 4)
    entry.writeUInt16LE(32, 6)
    entry.writeUInt32LE(image.data.length, 8)
    entry.writeUInt32LE(offset, 12)
    entries.push(entry)
    blobs.push(image.data)
    offset += image.data.length
  }
  return Buffer.concat([header, ...entries, ...blobs])
}

const master = decodePng(readFileSync(masterPath))
if (master.width !== master.height) {
  throw new Error('campaign tome master must be square')
}

const frames = new Map(
  ICO_SIZES.map((size) => [size, resizeArea(master.rgba, master.width, master.height, size)])
)
const png256 = encodePng(256, 256, frames.get(256))
const ico = encodeIco(
  ICO_SIZES.map((size) => ({
    size,
    data: size === 256 ? png256 : dib32(size, frames.get(size))
  }))
)

const targets = [
  join(root, 'resources', 'icon.png'),
  join(root, 'resources', 'icon.ico'),
  join(root, 'src', 'renderer', 'src', 'assets', 'icon.png')
]
mkdirSync(join(root, 'src', 'renderer', 'src', 'assets'), { recursive: true })
writeFileSync(targets[0], png256)
writeFileSync(targets[1], ico)
writeFileSync(targets[2], png256)
console.log(`wrote ${targets.join('\n')}`)
