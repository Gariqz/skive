import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const DEFAULT_OUT = path.resolve(__dirname, '../assets/brand/dmg-background.png');

// Retina 2x canvas for a 660x420 Finder window
const WIDTH = 1320;
const HEIGHT = 840;
const SCALE = 2;
// 144 DPI = 5669 pixels per meter so macOS Finder maps 1320x840 px -> 660x420 pt
const PPM_144_DPI = 5669;

function parseArgs(argv) {
  let outPath = DEFAULT_OUT;
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--out' && argv[i + 1]) {
      outPath = path.resolve(argv[i + 1]);
      i += 1;
    } else if (argv[i] === '-h' || argv[i] === '--help') {
      console.log('Usage: node scripts/generate-dmg-bg.mjs [--out <path>]');
      process.exit(0);
    } else {
      console.error(`Unknown argument: ${argv[i]}`);
      process.exit(1);
    }
  }
  return outPath;
}

const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);
const lerp = (a, b, t) => a + (b - a) * t;
const smoothstep = (edge0, edge1, x) => {
  const t = clamp((x - edge0) / (edge1 - edge0), 0, 1);
  return t * t * (3 - 2 * t);
};

// Analytical SDF primitives in 2x pixel space
function sdRoundedRect(px, py, cx, cy, halfW, halfH, r) {
  const dx = Math.abs(px - cx) - (halfW - r);
  const dy = Math.abs(py - cy) - (halfH - r);
  return Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) + Math.min(Math.max(dx, dy), 0) - r;
}

function sdSegment(px, py, ax, ay, bx, by) {
  const pax = px - ax;
  const pay = py - ay;
  const bax = bx - ax;
  const bay = by - ay;
  const lenSq = bax * bax + bay * bay;
  const h = lenSq > 0 ? clamp((pax * bax + pay * bay) / lenSq, 0, 1) : 0;
  return Math.hypot(pax - bax * h, pay - bay * h);
}

// Signed distance to Skive trapezoid (xL..xR(y), y0..y1) with slope -0.5
function sdTrapezoid(x, y, s) {
  const invLen = 1 / Math.hypot(2, 1);
  const dLeft = s.xL - x;
  const dTop = s.y0 - y;
  const dBot = y - s.y1;
  const dRight = ((x - s.xR0) * 2 + (y - s.y0)) * invLen;
  const insideMax = Math.max(dLeft, dTop, dBot, dRight);
  if (insideMax <= 0) return insideMax;
  const cy = clamp(y, s.y0, s.y1);
  const cx = clamp(x, s.xL, 62 - 0.5 * cy);
  const d1 = Math.hypot(x - cx, y - cy);
  const ex = s.xR1 - s.xR0;
  const ey = s.y1 - s.y0;
  const t = clamp(((x - s.xR0) * ex + (y - s.y0) * ey) / (ex * ex + ey * ey), 0, 1);
  const d2 = Math.hypot(x - (s.xR0 + t * ex), y - (s.y0 + t * ey));
  return Math.min(d1, d2);
}

// Clean architectural geometric vector strokes (normalized 0..1 width x 0..1 height)
function sdArcOpen(px, py, cx, cy, r, angStart, angEnd) {
  const dx = px - cx;
  const dy = py - cy;
  let ang = Math.atan2(dy, dx);
  // Normalize relative to angStart
  while (ang < angStart) ang += Math.PI * 2;
  while (ang > angStart + Math.PI * 2) ang -= Math.PI * 2;
  const span = angEnd - angStart;
  if (ang <= angEnd) {
    return Math.abs(Math.hypot(dx, dy) - r);
  }
  const ex0 = cx + Math.cos(angStart) * r;
  const ey0 = cy + Math.sin(angStart) * r;
  const ex1 = cx + Math.cos(angStart + span) * r;
  const ey1 = cy + Math.sin(angStart + span) * r;
  return Math.min(Math.hypot(px - ex0, py - ey0), Math.hypot(px - ex1, py - ey1));
}

// Smooth industrial geometric uppercase glyphs: "SKIVE" (box height H, width W per glyph)
function sdGlyph(glyph, u, v) {
  // u in [0, 1], v in [0, 1] (top=0, bottom=1)
  switch (glyph) {
    case 'S': {
      const topArc = sdArcOpen(u, v, 0.44, 0.27, 0.24, Math.PI * 0.5, Math.PI * 1.88);
      const botArc = sdArcOpen(u, v, 0.44, 0.73, 0.24, -Math.PI * 0.5, Math.PI * 0.88);
      const mid = sdSegment(u, v, 0.44, 0.51, 0.44, 0.49);
      return Math.min(topArc, botArc, mid);
    }
    case 'K':
      return Math.min(
        sdSegment(u, v, 0.14, 0.04, 0.14, 0.96),
        sdSegment(u, v, 0.16, 0.54, 0.82, 0.04),
        sdSegment(u, v, 0.36, 0.39, 0.84, 0.96),
      );
    case 'I':
      return sdSegment(u, v, 0.18, 0.04, 0.18, 0.96);
    case 'V':
      return Math.min(
        sdSegment(u, v, 0.08, 0.04, 0.46, 0.96),
        sdSegment(u, v, 0.84, 0.04, 0.46, 0.96),
      );
    case 'E':
      return Math.min(
        sdSegment(u, v, 0.14, 0.04, 0.14, 0.96),
        sdSegment(u, v, 0.14, 0.04, 0.78, 0.04),
        sdSegment(u, v, 0.14, 0.49, 0.68, 0.49),
        sdSegment(u, v, 0.14, 0.96, 0.78, 0.96),
      );
    default:
      return Infinity;
  }
}

function drawWordmark(buf, centerX1x, centerY1x) {
  const letters = [
    { ch: 'S', adv: 0.88 },
    { ch: 'K', adv: 0.94 },
    { ch: 'I', adv: 0.36 },
    { ch: 'V', adv: 0.92 },
    { ch: 'E', adv: 0.84 },
  ];
  const h = 18 * SCALE;
  const tracking = 5.5 * SCALE;
  const strokeHalf = 1.15 * SCALE;
  const totalW = letters.reduce((sum, l) => sum + l.adv * h, 0) + tracking * (letters.length - 1);
  let cursorX = centerX1x * SCALE;
  const topY = centerY1x * SCALE - h / 2;

  for (const item of letters) {
    const gw = item.adv * h;
    const x0 = Math.max(0, Math.floor(cursorX - 6));
    const x1 = Math.min(WIDTH - 1, Math.ceil(cursorX + gw + 6));
    const y0 = Math.max(0, Math.floor(topY - 6));
    const y1 = Math.min(HEIGHT - 1, Math.ceil(topY + h + 6));
    for (let y = y0; y <= y1; y += 1) {
      const v = (y + 0.5 - topY) / h;
      for (let x = x0; x <= x1; x += 1) {
        const u = (x + 0.5 - cursorX) / h;
        const d = sdGlyph(item.ch, u, v) * h - strokeHalf;
        const cov = smoothstep(0.75, -0.75, d);
        if (cov > 0) {
          blendOver(buf, (y * WIDTH + x) * 3, 244, 247, 250, 0.94 * cov);
        }
      }
    }
    cursorX += gw + tracking;
  }
  return totalW / SCALE;
}

function blendOver(buf, idx, r, g, b, a) {
  if (a <= 0.0005) return;
  const alpha = clamp(a, 0, 1);
  const inv = 1 - alpha;
  buf[idx] = buf[idx] * inv + r * alpha;
  buf[idx + 1] = buf[idx + 1] * inv + g * alpha;
  buf[idx + 2] = buf[idx + 2] * inv + b * alpha;
}

function drawInstrumentSocket(buf, cx1x, wellCenterY1x, isPrimary) {
  const cx = cx1x * SCALE;
  const cyWell = wellCenterY1x * SCALE;

  // Concentric geometry: 16 pt wall + bottom tray for Finder icon label
  const padWall = 16 * SCALE;
  const wellHalf = (120 / 2) * SCALE;
  const wellRadius = 20 * SCALE;

  const halfW = wellHalf + padWall;
  const outerTop = cyWell - wellHalf - padWall;
  const outerBot = cyWell + wellHalf + 41 * SCALE;
  const cyOuter = (outerTop + outerBot) / 2;
  const halfH = (outerBot - outerTop) / 2;
  const radius = wellRadius + padWall;

  const pad = 20;
  const x0 = Math.max(0, Math.floor(cx - halfW - pad));
  const x1 = Math.min(WIDTH - 1, Math.ceil(cx + halfW + pad));
  const y0 = Math.max(0, Math.floor(cyOuter - halfH - pad));
  const y1 = Math.min(HEIGHT - 1, Math.ceil(cyOuter + halfH + pad));

  for (let y = y0; y <= y1; y += 1) {
    const ny = clamp((y - outerTop) / (2 * halfH), 0, 1);
    for (let x = x0; x <= x1; x += 1) {
      const idx = (y * WIDTH + x) * 3;
      const dOuter = sdRoundedRect(x, y, cx, cyOuter, halfW, halfH, radius);

      // Subtle flat neutral socket surface (#0F1319 -> #0C0F14)
      const fillCov = smoothstep(0.75, -0.75, dOuter);
      if (fillCov > 0) {
        const surfA = lerp(0.036, 0.018, ny) * fillCov;
        blendOver(buf, idx, 244, 247, 250, surfA);
      }

      // Recessed inner icon drop well
      const dWell = sdRoundedRect(x, y, cx, cyWell, wellHalf, wellHalf, wellRadius);
      const wellFillCov = smoothstep(0.75, -0.75, dWell);
      if (wellFillCov > 0) {
        blendOver(buf, idx, 5, 7, 10, 0.48 * wellFillCov);
      }
      const wellRingCov = smoothstep(1.15, 0.0, Math.abs(dWell + 0.5));
      if (wellRingCov > 0) {
        if (isPrimary) {
          blendOver(buf, idx, 34, 211, 238, 0.22 * wellRingCov);
        } else {
          blendOver(buf, idx, 244, 247, 250, 0.10 * wellRingCov);
        }
      }

      // Crisp 1px machined outer perimeter
      const rimCov = smoothstep(1.2, 0.0, Math.abs(dOuter));
      if (rimCov > 0) {
        const rimAlpha = ny < 0.35 ? lerp(0.18, 0.08, ny / 0.35) : 0.08;
        blendOver(buf, idx, 244, 247, 250, rimAlpha * rimCov);
      }
    }
  }
}

function drawSkiveMark(buf, centerX1x, centerY1x, size1x) {
  const shapes = [
    { y0: 10, y1: 22, role: 'primary' },
    { y0: 27, y1: 33, role: 'accent' },
    { y0: 38, y1: 44, role: 'mid' },
    { y0: 49, y1: 55, role: 'muted' },
  ].map((s) => ({
    ...s,
    xL: 13,
    xR0: 62 - 0.5 * s.y0,
    xR1: 62 - 0.5 * s.y1,
  }));

  const s = (size1x * SCALE) / 64;
  const ox = centerX1x * SCALE - 32 * s;
  const oy = centerY1x * SCALE - 32 * s;

  const x0 = Math.max(0, Math.floor(ox - 8));
  const x1 = Math.min(WIDTH - 1, Math.ceil(ox + 64 * s + 8));
  const y0 = Math.max(0, Math.floor(oy - 8));
  const y1 = Math.min(HEIGHT - 1, Math.ceil(oy + 64 * s + 8));

  for (let y = y0; y <= y1; y += 1) {
    for (let x = x0; x <= x1; x += 1) {
      const mx = (x + 0.5 - ox) / s;
      const my = (y + 0.5 - oy) / s;
      const idx = (y * WIDTH + x) * 3;
      for (const sh of shapes) {
        const dPx = sdTrapezoid(mx, my, sh) * s;
        const cov = smoothstep(0.65, -0.65, dPx);
        if (cov > 0) {
          if (sh.role === 'accent') {
            blendOver(buf, idx, 34, 211, 238, cov); // #22D3EE
          } else if (sh.role === 'mid') {
            blendOver(buf, idx, 244, 247, 250, 0.76 * cov);
          } else if (sh.role === 'muted') {
            blendOver(buf, idx, 244, 247, 250, 0.42 * cov);
          } else {
            blendOver(buf, idx, 244, 247, 250, cov);
          }
        }
      }
    }
  }
}

function drawArrow(buf, startX1x, endX1x, centerY1x) {
  const xStart = startX1x * SCALE;
  const xEnd = endX1x * SCALE;
  const cy = centerY1x * SCALE;
  const tipX = xEnd - 4 * SCALE;
  const wingX = tipX - 11 * SCALE;
  const wingHalfY = 10 * SCALE;
  const strokeHalf = 1.2 * SCALE;

  const x0 = Math.max(0, Math.floor(xStart - 16));
  const x1 = Math.min(WIDTH - 1, Math.ceil(xEnd + 16));
  const y0 = Math.max(0, Math.floor(cy - wingHalfY - 16));
  const y1 = Math.min(HEIGHT - 1, Math.ceil(cy + wingHalfY + 16));

  for (let y = y0; y <= y1; y += 1) {
    for (let x = x0; x <= x1; x += 1) {
      const idx = (y * WIDTH + x) * 3;
      const dShaft = sdSegment(x, y, xStart, cy, tipX - 1.5 * SCALE, cy) - strokeHalf;
      const dHead = Math.min(
        sdSegment(x, y, wingX, cy - wingHalfY, tipX, cy),
        sdSegment(x, y, wingX, cy + wingHalfY, tipX, cy),
      ) - strokeHalf;
      const cov = smoothstep(0.75, -0.75, Math.min(dShaft, dHead));
      if (cov > 0) {
        const t = clamp((x - xStart) / (tipX - xStart), 0, 1);
        const r = lerp(120, 34, t);
        const g = lerp(132, 211, t);
        const b = lerp(148, 238, t);
        const a = lerp(0.32, 0.95, t) * cov;
        blendOver(buf, idx, r, g, b, a);
      }
    }
  }
}

function renderBackground() {
  const buf = new Float32Array(WIDTH * HEIGHT * 3);

  const frameCX = WIDTH / 2;
  const frameCY = HEIGHT / 2;
  const frameHW = WIDTH / 2 - 14 * SCALE;
  const frameHH = HEIGHT / 2 - 14 * SCALE;
  const frameR = 14 * SCALE;

  for (let y = 0; y < HEIGHT; y += 1) {
    const ny = y / (HEIGHT - 1);
    // Flat precision obsidian ramp (#090B0E -> #07090C), zero glow blobs
    const baseR = lerp(9, 7, ny);
    const baseG = lerp(11, 9, ny);
    const baseB = lerp(14, 12, ny);

    for (let x = 0; x < WIDTH; x += 1) {
      const idx = (y * WIDTH + x) * 3;
      buf[idx] = baseR;
      buf[idx + 1] = baseG;
      buf[idx + 2] = baseB;

      // Subtle 1px calibration grid ticks along top edge (every 22pt)
      const ptX = x / SCALE;
      const ptY = y / SCALE;
      if (ptY >= 14 && ptY <= 22 && Math.abs(ptX - Math.round(ptX / 22) * 22) < 0.5 && ptX > 36 && ptX < 624) {
        blendOver(buf, idx, 244, 247, 250, ptY <= 18 ? 0.08 : 0.04);
      }

      // Crisp 1px outer frame bezel
      const dFrame = sdRoundedRect(x, y, frameCX, frameCY, frameHW, frameHH, frameR);
      const frameRim = smoothstep(1.2, 0.0, Math.abs(dFrame));
      if (frameRim > 0) {
        blendOver(buf, idx, 38, 48, 61, 0.9 * frameRim);
      }

      // Precision horizontal datum hairline under header lockup (y = 88pt)
      if (Math.abs(ptY - 88) < 0.5 && ptX >= 52 && ptX <= 608) {
        blendOver(buf, idx, 38, 48, 61, 0.65);
      }
      // Small cyan datum tick centered on rule
      if (Math.abs(ptY - 88) < 0.75 && Math.abs(ptX - 330) <= 18) {
        blendOver(buf, idx, 34, 211, 238, 0.9);
      }
    }
  }

  // Left socket (Skive.app) at x=178, right socket (Applications) at x=482, icon well y=195 @1x
  drawInstrumentSocket(buf, 178, 195, true);
  drawInstrumentSocket(buf, 482, 195, false);

  // Header brand lockup: Skive diagonal-bevel mark + crisp geometric "SKIVE" wordmark
  drawSkiveMark(buf, 275, 52, 28);
  drawWordmark(buf, 299, 52);

  // Clean vector arrow bridging left -> right drop sockets (x = 278 -> 382 @1x)
  drawArrow(buf, 278, 382, 195);

  return buf;
}

function ditherOffset(x, y) {
  let h = (x * 374761393 + y * 668265263) ^ 0x5bf03635;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  h ^= h >>> 16;
  return (h & 0xff) / 255 - 0.5;
}

const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n += 1) {
  let c = n;
  for (let k = 0; k < 8; k += 1) {
    c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  CRC_TABLE[n] = c >>> 0;
}

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i += 1) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function makeChunk(type, data) {
  const len = data.length;
  const chunk = Buffer.alloc(12 + len);
  chunk.writeUInt32BE(len, 0);
  chunk.write(type, 4, 4, 'ascii');
  if (len > 0) data.copy(chunk, 8);
  chunk.writeUInt32BE(crc32(chunk.subarray(4, 8 + len)), 8 + len);
  return chunk;
}

function encodePngRgb(floatBuf) {
  const rowBytes = 1 + WIDTH * 3;
  const raw = Buffer.alloc(HEIGHT * rowBytes);
  const rowQuant = new Uint8Array(WIDTH * 3);

  for (let y = 0; y < HEIGHT; y += 1) {
    const outRow = y * rowBytes;
    raw[outRow] = 1;
    for (let x = 0; x < WIDTH; x += 1) {
      const sIdx = (y * WIDTH + x) * 3;
      const d = ditherOffset(x, y);
      const qIdx = x * 3;
      const r = clamp(Math.round(floatBuf[sIdx] + d), 0, 255);
      const g = clamp(Math.round(floatBuf[sIdx + 1] + d), 0, 255);
      const b = clamp(Math.round(floatBuf[sIdx + 2] + d), 0, 255);
      rowQuant[qIdx] = r;
      rowQuant[qIdx + 1] = g;
      rowQuant[qIdx + 2] = b;

      const prevR = x > 0 ? rowQuant[qIdx - 3] : 0;
      const prevG = x > 0 ? rowQuant[qIdx - 2] : 0;
      const prevB = x > 0 ? rowQuant[qIdx - 1] : 0;
      raw[outRow + 1 + qIdx] = (r - prevR) & 0xff;
      raw[outRow + 2 + qIdx] = (g - prevG) & 0xff;
      raw[outRow + 3 + qIdx] = (b - prevB) & 0xff;
    }
  }

  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(WIDTH, 0);
  ihdr.writeUInt32BE(HEIGHT, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;

  const phys = Buffer.alloc(9);
  phys.writeUInt32BE(PPM_144_DPI, 0);
  phys.writeUInt32BE(PPM_144_DPI, 4);
  phys[8] = 1;

  const idat = zlib.deflateSync(raw, { level: 9 });
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

  return Buffer.concat([
    signature,
    makeChunk('IHDR', ihdr),
    makeChunk('pHYs', phys),
    makeChunk('IDAT', idat),
    makeChunk('IEND', Buffer.alloc(0)),
  ]);
}

const outPath = parseArgs(process.argv.slice(2));
const floatBuf = renderBackground();
const png = encodePngRgb(floatBuf);

fs.mkdirSync(path.dirname(outPath), { recursive: true });
fs.writeFileSync(outPath, png);
console.log(`Generated ${WIDTH}x${HEIGHT} (144 DPI) PNG -> ${outPath} (${png.length} bytes)`);
