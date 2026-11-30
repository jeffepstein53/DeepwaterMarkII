// The environment cube of AI › Agents (the Qt app's pages/ai/VoxelCube), after the reference picture: a 13×13×13 block
// of small steel cubes in isometric view, hollowed by stepped square tunnels on its two front faces, with a core voxel at
// the centre. Rendered once per size into two layers:
//   metal — the steel cube, unlit (what an empty environment shows);
//   glow  — the light of a loaded environment (lit tunnel walls, glowing tiles, core halo), drawn over the metal with
//           additive blending ('lighter') at the current intensity (0 = off, 1 = fully lit).
import { parse } from '../../../core/theme'

const N = 13
const C = (N - 1) / 2

// deterministic hash → [0,1) (the Qt code's, on 32-bit unsigned arithmetic)
function h01(x: number, y: number, z: number, salt: number): number {
  let v = (Math.imul(x >>> 0, 73856093) ^ Math.imul(y >>> 0, 19349663) ^ Math.imul(z >>> 0, 83492791) ^ Math.imul(salt >>> 0, 2654435761 | 0)) >>> 0
  v = (v ^ (v >>> 13)) >>> 0
  v = Math.imul(v, 0x5bd1e995) >>> 0
  v = (v ^ (v >>> 15)) >>> 0
  return (v & 0xffffff) / 0x1000000
}

// Solid voxel? Full block minus two stepped tunnels opening on the front faces (+x and +y), meeting at the core, minus a
// few surface voxels (the reference's broken, irregular skin).
function solid(x: number, y: number, z: number): boolean {
  if (x < 0 || y < 0 || z < 0 || x >= N || y >= N || z >= N) return false
  const tunnel = (depth: number, u: number, v: number) => {
    if (depth > Math.trunc(N * 0.55)) return false
    const r = N * 0.36 - depth * 0.62
    return Math.abs(u - C) <= r && Math.abs(v - C) <= r
  }
  if (tunnel(N - 1 - y, x, z) || tunnel(N - 1 - x, y, z)) return Math.abs(x - C) <= 0.6 && Math.abs(y - C) <= 0.6 && Math.abs(z - C) <= 0.6
  const surface = x === N - 1 || y === N - 1 || z === N - 1
  if (surface && h01(x, y, z, 7) < 0.07) return false
  return true
}

interface Face { poly: [number, number][]; kind: number; shade: number; inner: boolean; lit: boolean; depth: number }
type RGB = [number, number, number]
const rgb = (c: RGB, a = 1) => `rgba(${Math.round(Math.max(0, Math.min(255, c[0])))},${Math.round(Math.max(0, Math.min(255, c[1])))},${Math.round(Math.max(0, Math.min(255, c[2])))},${a})`
/** QColor::lighter / darker on the value (HSV), saturation eased when it overflows. */
function lighter(c: RGB, f: number): RGB {
  const k = f / 100
  let r = c[0] * k, g = c[1] * k, b = c[2] * k
  const m = Math.max(r, g, b)
  if (m > 255) { const over = m - 255; r = Math.min(255, r + over * 0.5); g = Math.min(255, g + over * 0.5); b = Math.min(255, b + over * 0.5) }
  return [r, g, b]
}

export interface VoxelLayers { metal: HTMLCanvasElement; glow: HTMLCanvasElement; w: number; h: number }

function bounds(p: [number, number][]) {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity
  for (const [x, y] of p) { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y) }
  return { x0, y0, x1, y1, w: x1 - x0, h: y1 - y0, cx: (x0 + x1) / 2, cy: (y0 + y1) / 2 }
}

export function renderVoxel(w: number, h: number, dpr: number, glowColour: string): VoxelLayers {
  const mk = () => { const c = document.createElement('canvas'); c.width = Math.max(1, Math.round(w * dpr)); c.height = Math.max(1, Math.round(h * dpr)); return c }
  const metal = mk(), glow = mk()
  if (w <= 0 || h <= 0) return { metal, glow, w, h }
  // isometric basis: x goes down-right, y goes down-left, z goes up
  const s = Math.min(w / (2 * N * 0.866), h / (2 * N)) * 0.98
  const ax = 0.866 * s, ay = 0.5 * s, az = s
  const ox = w / 2, oy = h / 2 - N * az / 2 + N * ay / 2 - N * ay / 2
  const P = (x: number, y: number, z: number): [number, number] => [ox + (x - y) * ax, oy + (x + y) * ay - z * az + N * az * 0.5 - N * ay * 0.5]
  const top = P(0, 0, N), bottom = P(N, N, 0)
  const shiftY = h / 2 - (top[1] + bottom[1]) / 2
  const Q = (x: number, y: number, z: number): [number, number] => { const p = P(x, y, z); return [p[0], p[1] + shiftY] }

  const faces: Face[] = []
  for (let z = 0; z < N; z++)
    for (let y = 0; y < N; y++)
      for (let x = 0; x < N; x++) {
        if (!solid(x, y, z)) continue
        const core = Math.abs(x - C) <= 0.6 && Math.abs(y - C) <= 0.6 && Math.abs(z - C) <= 0.6
        const near = (!solid(x + 1, y, z) && x < N - 1) || (!solid(x, y + 1, z) && y < N - 1) || (!solid(x, y, z + 1) && z < N - 1)
        const jitter = (h01(x, y, z, 1) - 0.5) * 0.10
        const order = x + y + z
        if (!solid(x, y, z + 1)) faces.push({ poly: [Q(x, y, z + 1), Q(x + 1, y, z + 1), Q(x + 1, y + 1, z + 1), Q(x, y + 1, z + 1)], kind: 0, shade: 0.80 + jitter, inner: near || core, lit: core || h01(x, y, z, 3) < 0.10, depth: order + 0.3 })
        if (!solid(x + 1, y, z)) faces.push({ poly: [Q(x + 1, y, z), Q(x + 1, y + 1, z), Q(x + 1, y + 1, z + 1), Q(x + 1, y, z + 1)], kind: 1, shade: 0.40 + jitter, inner: near || core, lit: core || h01(x, y, z, 4) < 0.13, depth: order + 0.2 })
        if (!solid(x, y + 1, z)) faces.push({ poly: [Q(x, y + 1, z), Q(x + 1, y + 1, z), Q(x + 1, y + 1, z + 1), Q(x, y + 1, z + 1)], kind: 2, shade: 0.58 + jitter, inner: near || core, lit: core || h01(x, y, z, 5) < 0.13, depth: order + 0.1 })
      }
  faces.sort((a, b) => a.depth - b.depth)
  const path = (g: CanvasRenderingContext2D, p: [number, number][]) => { g.beginPath(); g.moveTo(p[0][0], p[0][1]); for (let i = 1; i < p.length; i++) g.lineTo(p[i][0], p[i][1]); g.closePath() }

  // ---- metal layer: brushed steel, darker inside the cavity, thin dark seams between voxels
  {
    const g = metal.getContext('2d')!
    g.scale(dpr, dpr)
    const steel: RGB = [138, 150, 168]
    g.strokeStyle = 'rgba(10,12,16,0.824)'
    g.lineWidth = Math.max(0.5, s * 0.06)
    g.lineJoin = 'miter'
    for (const f of faces) {
      const k = f.shade * (f.inner ? 0.55 : 1.0)
      const col: RGB = [steel[0] * k, steel[1] * k, steel[2] * k]
      const b = bounds(f.poly)
      const sheen = 1.0 + 0.18 * Math.max(0, Math.min(1, 1.0 - (b.cx / w) * 1.3))
      const gr = g.createLinearGradient(b.x0, b.y0, b.x0, b.y1)
      gr.addColorStop(0, rgb(lighter(col, Math.trunc((f.kind === 0 ? 112 : 118) * sheen))))
      gr.addColorStop(1, rgb(lighter(col, 100 / 1.12)))
      g.fillStyle = gr
      path(g, f.poly)
      g.fill()
      g.stroke()
    }
    // contact shadow under the block
    const b = Q(N, N, 0)
    const sh = g.createRadialGradient(b[0], b[1] + s * 0.6, 0, b[0], b[1] + s * 0.6, s * N * 0.9)
    sh.addColorStop(0, 'rgba(0,0,0,0.353)'); sh.addColorStop(1, 'rgba(0,0,0,0)')
    g.globalCompositeOperation = 'destination-over'
    g.fillStyle = sh
    g.beginPath(); g.ellipse(b[0], b[1] + s * 0.4, s * N * 0.9, s * N * 0.28, 0, 0, Math.PI * 2); g.fill()
  }

  // ---- glow layer: lit cavity walls, scattered glowing tiles, core halo
  {
    const g = glow.getContext('2d')!
    g.scale(dpr, dpr)
    const gc = parse(glowColour)
    const G: RGB = [gc.r * 255, gc.g * 255, gc.b * 255]
    const coreP = Q(C + 0.5, C + 0.5, C + 0.5)
    for (const f of faces) {
      if (!f.inner && !f.lit) continue
      const b = bounds(f.poly)
      const dist = Math.hypot(b.cx - coreP[0], b.cy - coreP[1]) / (s * N * 0.7)
      let a = f.inner ? Math.max(0, Math.min(1, 1.05 - dist)) : 0.45 + 0.4 * h01(Math.trunc(b.cx), Math.trunc(b.cy), 0, 9)
      if (f.kind === 1) a *= 0.8
      const al = Math.max(0, Math.min(1, a * 0.85))
      const gr = g.createRadialGradient(b.cx, b.cy, 0, b.cx, b.cy, Math.max(0.1, b.w * 0.75))
      gr.addColorStop(0, rgb(lighter(G, 130), al)); gr.addColorStop(1, rgb(G, al))
      g.fillStyle = gr
      path(g, f.poly)
      g.fill()
    }
    // core halo
    const R = s * N * 0.42
    const halo = g.createRadialGradient(coreP[0], coreP[1], 0, coreP[0], coreP[1], R)
    halo.addColorStop(0, 'rgba(255,255,255,0.863)'); halo.addColorStop(0.12, rgb(G, 230 / 255)); halo.addColorStop(0.45, rgb(G, 110 / 255)); halo.addColorStop(1, rgb(G, 0))
    g.fillStyle = halo
    g.beginPath(); g.arc(coreP[0], coreP[1], R, 0, Math.PI * 2); g.fill()
    // light spilling under the block
    const b = Q(N, N, 0)
    const sp = g.createRadialGradient(b[0], b[1] + s, 0, b[0], b[1] + s, s * N * 0.8)
    sp.addColorStop(0, rgb(G, 60 / 255)); sp.addColorStop(1, rgb(G, 0))
    g.fillStyle = sp
    g.beginPath(); g.ellipse(b[0], b[1] + s * 0.6, s * N * 0.8, s * N * 0.22, 0, 0, Math.PI * 2); g.fill()
  }
  return { metal, glow, w, h }
}

const cache = new Map<string, VoxelLayers>()
/** The layers for a size, cached (a few sizes live at once: the cards and the chat's small cube). */
export function voxel(w: number, h: number, dpr: number, glowColour: string): VoxelLayers {
  const k = `${Math.round(w)}x${Math.round(h)}@${dpr}|${glowColour}`
  let v = cache.get(k)
  if (!v) {
    if (cache.size > 16) cache.clear()
    v = renderVoxel(Math.round(w), Math.round(h), dpr, glowColour)
    cache.set(k, v)
  }
  return v
}

/** Draws the cube at (x, y) with light 0..1. */
export function drawVoxel(g: CanvasRenderingContext2D, layers: VoxelLayers, x: number, y: number, light: number) {
  g.drawImage(layers.metal, x, y, layers.w, layers.h)
  if (light > 0.001) {
    g.save()
    g.globalCompositeOperation = 'lighter'
    g.globalAlpha = Math.max(0, Math.min(1, light))
    g.drawImage(layers.glow, x, y, layers.w, layers.h)
    g.restore()
  }
}

/** The light of a lit cube now, by its engine's state (the Qt card's pulse). */
export function lightOf(state: string, t: number): number {
  switch (state) {
    case 'Busy': return 0.70 + 0.30 * (0.5 + 0.5 * Math.sin(t / 160))     // answering: the core works, quick strong pulse
    case 'Starting': return 0.45 + 0.40 * (0.5 + 0.5 * Math.sin(t / 380)) // loading the weights: slow rise and fall
    case 'Ready': return 0.86 + 0.14 * (0.5 + 0.5 * Math.sin(t / 900))    // in memory: gentle breathing
    case 'Failed': return 0.25
    default: return 1                                                      // standby: steady light
  }
}
