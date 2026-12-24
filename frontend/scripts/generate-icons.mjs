// Genera los iconos PWA (192, 512, maskable 512, apple-touch 180) sin
// dependencias: dibuja píxel a píxel y codifica PNG con zlib de Node.
// Uso: node scripts/generate-icons.mjs   (salida: public/icons/*.png)
import { deflateSync } from 'node:zlib'
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const outDir = join(dirname(fileURLToPath(import.meta.url)), '..', 'public', 'icons')
mkdirSync(outDir, { recursive: true })

// --- CRC32 para los chunks PNG ---
const crcTable = (() => {
  const t = new Uint32Array(256)
  for (let n = 0; n < 256; n++) {
    let c = n
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
    t[n] = c >>> 0
  }
  return t
})()
function crc32(buf) {
  let c = 0xffffffff
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8)
  return (c ^ 0xffffffff) >>> 0
}
function chunk(type, data) {
  const len = Buffer.alloc(4)
  len.writeUInt32BE(data.length)
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data])
  const crc = Buffer.alloc(4)
  crc.writeUInt32BE(crc32(body))
  return Buffer.concat([len, body, crc])
}
function png(width, height, rgba) {
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(width, 0)
  ihdr.writeUInt32BE(height, 4)
  ihdr[8] = 8 // bit depth
  ihdr[9] = 6 // color type RGBA
  const raw = Buffer.alloc((width * 4 + 1) * height)
  for (let y = 0; y < height; y++) {
    const rowStart = y * (width * 4 + 1)
    raw[rowStart] = 0 // filtro: ninguno
    rgba.copy(raw, rowStart + 1, y * width * 4, (y + 1) * width * 4)
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ])
}

// --- Dibujo: fondo azul con degradado vertical + letra M blanca ---
// La M se traza con segmentos (dos barras verticales y dos diagonales
// al centro) para que quede continua a cualquier tamaño.
function distToSegment(px, py, x1, y1, x2, y2) {
  const dx = x2 - x1
  const dy = y2 - y1
  const len2 = dx * dx + dy * dy || 1
  let t = ((px - x1) * dx + (py - y1) * dy) / len2
  t = Math.max(0, Math.min(1, t))
  const cx = x1 + t * dx
  const cy = y1 + t * dy
  return Math.hypot(px - cx, py - cy)
}
const TOP = [0x37, 0x63, 0xeb]
const BOTTOM = [0x1d, 0x4e, 0xd8]

function drawIcon(size, { maskable }) {
  const radius = maskable ? 0 : size * 0.18
  // Zona segura maskable: la letra en el 60% central.
  const boxW = size * (maskable ? 0.42 : 0.55)
  const boxH = boxW * (7 / 5)
  const x0 = (size - boxW) / 2
  const y0 = (size - boxH) / 2
  const out = Buffer.alloc(size * size * 4)
  for (let y = 0; y < size; y++) {
    const t = y / (size - 1)
    const [r, g, b] = TOP.map((c, i) => Math.round(c + (BOTTOM[i] - c) * t))
    for (let x = 0; x < size; x++) {
      const o = (y * size + x) * 4
      // Esquinas redondeadas (fuera = transparente), salvo maskable.
      if (!maskable) {
        const cx = x < radius ? radius - x : x > size - radius ? x - (size - radius) : 0
        const cy = y < radius ? radius - y : y > size - radius ? y - (size - radius) : 0
        if (cx > 0 && cy > 0 && cx * cx + cy * cy > radius * radius) continue
      }
      out[o] = r
      out[o + 1] = g
      out[o + 2] = b
      out[o + 3] = 255
      // ¿Dentro de la letra M? (trazos con grosor en píxeles del icono)
      const thick = boxW * 0.16
      const midX = x0 + boxW / 2
      const midY = y0 + boxH * 0.46
      if (
        distToSegment(x, y, x0, y0, x0, y0 + boxH) < thick ||
        distToSegment(x, y, x0 + boxW, y0, x0 + boxW, y0 + boxH) < thick ||
        distToSegment(x, y, x0, y0, midX, midY) < thick ||
        distToSegment(x, y, x0 + boxW, y0, midX, midY) < thick
      ) {
        out[o] = 255
        out[o + 1] = 255
        out[o + 2] = 255
      }
    }
  }
  return png(size, size, out)
}

const targets = [
  ['pwa-192.png', 192, false],
  ['pwa-512.png', 512, false],
  ['maskable-512.png', 512, true],
  ['apple-touch-icon.png', 180, false],
]
for (const [name, size, maskable] of targets) {
  const buf = drawIcon(size, { maskable })
  writeFileSync(join(outDir, name), buf)
  console.log(`${name}: ${size}x${size} (${buf.length} bytes)`)
}
