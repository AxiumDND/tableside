import { readFile } from 'node:fs/promises'

export async function readImageSize(path: string): Promise<{ w: number; h: number } | null> {
  try {
    const buf = await readFile(path)
    return imageSizeFromBuffer(buf)
  } catch {
    return null
  }
}

export function imageSizeFromBuffer(buf: Buffer): { w: number; h: number } | null {
  if (buf.length >= 24 && buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4e && buf[3] === 0x47) {
    return { w: buf.readUInt32BE(16), h: buf.readUInt32BE(20) }
  }
  if (buf.length >= 10 && buf[0] === 0x47 && buf[1] === 0x49 && buf[2] === 0x46) {
    return { w: buf.readUInt16LE(6), h: buf.readUInt16LE(8) }
  }
  if (buf.length >= 4 && buf[0] === 0xff && buf[1] === 0xd8) {
    return jpegSize(buf)
  }
  if (buf.length >= 16 && buf.toString('ascii', 0, 4) === 'RIFF' && buf.toString('ascii', 8, 12) === 'WEBP') {
    return webpSize(buf)
  }
  return null
}

function jpegSize(buf: Buffer): { w: number; h: number } | null {
  let i = 2
  while (i + 9 < buf.length) {
    if (buf[i] !== 0xff) {
      i += 1
      continue
    }
    const marker = buf[i + 1]
    if (marker === 0xd8 || marker === 0xd9) {
      i += 2
      continue
    }
    const len = buf.readUInt16BE(i + 2)
    if (marker >= 0xc0 && marker <= 0xc3) {
      return { h: buf.readUInt16BE(i + 5), w: buf.readUInt16BE(i + 7) }
    }
    i += 2 + len
  }
  return null
}

function webpSize(buf: Buffer): { w: number; h: number } | null {
  const kind = buf.toString('ascii', 12, 16)
  if (kind === 'VP8X' && buf.length >= 30) {
    const w = 1 + buf[24] + (buf[25] << 8) + (buf[26] << 16)
    const h = 1 + buf[27] + (buf[28] << 8) + (buf[29] << 16)
    return { w, h }
  }
  if (kind === 'VP8L' && buf.length >= 25 && buf[20] === 0x2f) {
    const bits = buf[21] | (buf[22] << 8) | (buf[23] << 16) | (buf[24] << 24)
    return { w: (bits & 0x3fff) + 1, h: ((bits >> 14) & 0x3fff) + 1 }
  }
  if (kind === 'VP8 ' && buf.length >= 30) {
    const start = buf.indexOf(Buffer.from([0x9d, 0x01, 0x2a]), 20)
    if (start >= 0 && start + 7 < buf.length) {
      return { w: buf.readUInt16LE(start + 3) & 0x3fff, h: buf.readUInt16LE(start + 5) & 0x3fff }
    }
  }
  return null
}
