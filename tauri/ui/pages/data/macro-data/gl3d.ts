// Shared 3D pieces of the Macro data views (the Qt app's pages/data/Gl3d): thousands of boxes drawn in one instanced call
// (WebGL 2 here, OpenGL 3.3 core in Qt), simple directional light, an opaque and a see-through pass, an optional
// "slice" that keeps one plane of cells bright and fades the others, and an orbit camera with picking rays.

/** px, py, pz (base centre), sx, sy, sz, r, g, b, a, gi, gj, gk (grid coordinates the slice tests), span */
export const INSTANCE_FLOATS = 14

const VERT = `#version 300 es
precision highp float;
layout(location = 0) in vec3 aPos;
layout(location = 1) in vec3 aNormal;
layout(location = 2) in vec3 iPos;
layout(location = 3) in vec3 iSize;
layout(location = 4) in vec4 iColor;
layout(location = 5) in vec3 iGrid;
layout(location = 6) in float iSpan;
uniform mat4 uVP;
uniform vec4 uSlice;
out vec4 vColor;
void main() {
  vec3 p = iPos + aPos * iSize;
  gl_Position = uVP * vec4(p, 1.0);
  vec3 L = normalize(vec3(-0.45, 0.85, -0.35));
  float diff = max(dot(aNormal, L), 0.0);
  float shade = 0.42 + 0.58 * diff;
  vec4 c = vec4(iColor.rgb * shade, iColor.a);
  if (uSlice.x > -0.5) {
    bool inside;
    if (uSlice.x < 0.5) inside = uSlice.y >= iGrid.x && uSlice.y < iGrid.x + max(iSpan, 1.0);
    else if (uSlice.x < 1.5) inside = abs(iGrid.y - uSlice.y) < 0.5;
    else inside = abs(iGrid.z - uSlice.y) < 0.5;
    float g = uSlice.x < 0.5 ? iGrid.x : (uSlice.x < 1.5 ? iGrid.y : iGrid.z);
    if (inside) c.rgb = min(c.rgb * 1.30 + 0.06, vec3(1.0));
    else if (uSlice.w > 0.5 && g > uSlice.y) c.a = 0.0;
    else c.a *= uSlice.z;
  }
  vColor = c;
}`
const FRAG = `#version 300 es
precision highp float;
in vec4 vColor;
uniform int uPass;
out vec4 frag;
void main() {
  if (vColor.a < 0.004) discard;
  if (uPass == 0 && vColor.a < 0.9) discard;
  if (uPass == 1 && vColor.a >= 0.9) discard;
  frag = vColor;
}`

// unit box: x, z in [-0.5, 0.5], y in [0, 1]; 6 faces × 2 triangles, position + normal
function boxMesh(): Float32Array {
  const v: number[] = []
  const quad = (a: number[], b: number[], c: number[], d: number[], n: number[]) => { for (const p of [a, b, c, a, c, d]) v.push(...p, ...n) }
  const l = -0.5, r = 0.5, bo = 0, t = 1, f = 0.5, k = -0.5
  quad([l, bo, f], [r, bo, f], [r, t, f], [l, t, f], [0, 0, 1])
  quad([r, bo, k], [l, bo, k], [l, t, k], [r, t, k], [0, 0, -1])
  quad([r, bo, f], [r, bo, k], [r, t, k], [r, t, f], [1, 0, 0])
  quad([l, bo, k], [l, bo, f], [l, t, f], [l, t, k], [-1, 0, 0])
  quad([l, t, f], [r, t, f], [r, t, k], [l, t, k], [0, 1, 0])
  quad([l, bo, k], [r, bo, k], [r, bo, f], [l, bo, f], [0, -1, 0])
  return new Float32Array(v)
}

export class BoxRenderer {
  private gl: WebGL2RenderingContext
  private prog: WebGLProgram | null = null
  private vao: WebGLVertexArrayObject | null = null
  private inst: WebGLBuffer | null = null
  private count = 0
  constructor(gl: WebGL2RenderingContext) {
    this.gl = gl
    const sh = (type: number, src: string) => { const s = gl.createShader(type)!; gl.shaderSource(s, src); gl.compileShader(s); if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) console.warn('[facts3d]', gl.getShaderInfoLog(s)); return s }
    const p = gl.createProgram()!
    gl.attachShader(p, sh(gl.VERTEX_SHADER, VERT)); gl.attachShader(p, sh(gl.FRAGMENT_SHADER, FRAG)); gl.linkProgram(p)
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) { console.warn('[facts3d] shaders:', gl.getProgramInfoLog(p)); return }
    this.prog = p
    this.vao = gl.createVertexArray()
    gl.bindVertexArray(this.vao)
    const mesh = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, mesh); gl.bufferData(gl.ARRAY_BUFFER, boxMesh(), gl.STATIC_DRAW)
    gl.enableVertexAttribArray(0); gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0)
    gl.enableVertexAttribArray(1); gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12)
    this.inst = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, this.inst)
    const stride = INSTANCE_FLOATS * 4
    const attr = (loc: number, n: number, off: number) => { gl.enableVertexAttribArray(loc); gl.vertexAttribPointer(loc, n, gl.FLOAT, false, stride, off * 4); gl.vertexAttribDivisor(loc, 1) }
    attr(2, 3, 0); attr(3, 3, 3); attr(4, 4, 6); attr(5, 3, 10); attr(6, 1, 13)
    gl.bindVertexArray(null)
  }
  get ready() { return !!this.prog }
  setInstances(v: Float32Array) {
    if (!this.prog) return
    const gl = this.gl
    gl.bindBuffer(gl.ARRAY_BUFFER, this.inst); gl.bufferData(gl.ARRAY_BUFFER, v, gl.STATIC_DRAW)
    this.count = v.length / INSTANCE_FLOATS
  }
  /** slice: axis -1 none, 0 gi, 1 gj, 2 gk; ghost: alpha kept outside it; cut: cells beyond it (camera side) hidden */
  draw(vp: Float32Array, axis = -1, value = 0, ghost = 1, cut = false) {
    const gl = this.gl
    if (!this.prog || this.count === 0) return
    gl.useProgram(this.prog)
    gl.uniformMatrix4fv(gl.getUniformLocation(this.prog, 'uVP'), false, vp)
    gl.uniform4f(gl.getUniformLocation(this.prog, 'uSlice'), axis, value, ghost, cut ? 1 : 0)
    const pass = gl.getUniformLocation(this.prog, 'uPass')
    gl.bindVertexArray(this.vao)
    gl.enable(gl.DEPTH_TEST); gl.depthMask(true); gl.disable(gl.BLEND)
    gl.uniform1i(pass, 0); gl.drawArraysInstanced(gl.TRIANGLES, 0, 36, this.count)
    // see-through cells after the opaque ones, without writing depth
    gl.enable(gl.BLEND); gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA); gl.depthMask(false)
    gl.uniform1i(pass, 1); gl.drawArraysInstanced(gl.TRIANGLES, 0, 36, this.count)
    gl.depthMask(true); gl.disable(gl.BLEND)
    gl.bindVertexArray(null)
  }
}

// ------------------------------------------------------------------------------------------------ maths (column-major)
export type V3 = [number, number, number]
const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
export const norm = (a: V3): V3 => { const l = Math.hypot(a[0], a[1], a[2]) || 1; return [a[0] / l, a[1] / l, a[2] / l] }
function mul(a: Float32Array, b: Float32Array): Float32Array {
  const o = new Float32Array(16)
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) { let s = 0; for (let k = 0; k < 4; k++) s += a[k * 4 + r] * b[c * 4 + k]; o[c * 4 + r] = s }
  return o
}
function lookAt(eye: V3, target: V3, up: V3): Float32Array {
  const f = norm(sub(target, eye)), s = norm(cross(f, up)), u = cross(s, f)
  return new Float32Array([s[0], u[0], -f[0], 0, s[1], u[1], -f[1], 0, s[2], u[2], -f[2], 0, -dot(s, eye), -dot(u, eye), dot(f, eye), 1])
}
function perspective(fovDeg: number, aspect: number, near: number, far: number): Float32Array {
  const f = 1 / Math.tan((fovDeg * Math.PI) / 360)
  return new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, (2 * far * near) / (near - far), 0])
}
function invert(m: Float32Array): Float32Array {
  const inv = new Float32Array(16)
  const a = m
  inv[0] = a[5] * a[10] * a[15] - a[5] * a[11] * a[14] - a[9] * a[6] * a[15] + a[9] * a[7] * a[14] + a[13] * a[6] * a[11] - a[13] * a[7] * a[10]
  inv[4] = -a[4] * a[10] * a[15] + a[4] * a[11] * a[14] + a[8] * a[6] * a[15] - a[8] * a[7] * a[14] - a[12] * a[6] * a[11] + a[12] * a[7] * a[10]
  inv[8] = a[4] * a[9] * a[15] - a[4] * a[11] * a[13] - a[8] * a[5] * a[15] + a[8] * a[7] * a[13] + a[12] * a[5] * a[11] - a[12] * a[7] * a[9]
  inv[12] = -a[4] * a[9] * a[14] + a[4] * a[10] * a[13] + a[8] * a[5] * a[14] - a[8] * a[6] * a[13] - a[12] * a[5] * a[10] + a[12] * a[6] * a[9]
  inv[1] = -a[1] * a[10] * a[15] + a[1] * a[11] * a[14] + a[9] * a[2] * a[15] - a[9] * a[3] * a[14] - a[13] * a[2] * a[11] + a[13] * a[3] * a[10]
  inv[5] = a[0] * a[10] * a[15] - a[0] * a[11] * a[14] - a[8] * a[2] * a[15] + a[8] * a[3] * a[14] + a[12] * a[2] * a[11] - a[12] * a[3] * a[10]
  inv[9] = -a[0] * a[9] * a[15] + a[0] * a[11] * a[13] + a[8] * a[1] * a[15] - a[8] * a[3] * a[13] - a[12] * a[1] * a[11] + a[12] * a[3] * a[9]
  inv[13] = a[0] * a[9] * a[14] - a[0] * a[10] * a[13] - a[8] * a[1] * a[14] + a[8] * a[2] * a[13] + a[12] * a[1] * a[10] - a[12] * a[2] * a[9]
  inv[2] = a[1] * a[6] * a[15] - a[1] * a[7] * a[14] - a[5] * a[2] * a[15] + a[5] * a[3] * a[14] + a[13] * a[2] * a[7] - a[13] * a[3] * a[6]
  inv[6] = -a[0] * a[6] * a[15] + a[0] * a[7] * a[14] + a[4] * a[2] * a[15] - a[4] * a[3] * a[14] - a[12] * a[2] * a[7] + a[12] * a[3] * a[6]
  inv[10] = a[0] * a[5] * a[15] - a[0] * a[7] * a[13] - a[4] * a[1] * a[15] + a[4] * a[3] * a[13] + a[12] * a[1] * a[7] - a[12] * a[3] * a[5]
  inv[14] = -a[0] * a[5] * a[14] + a[0] * a[6] * a[13] + a[4] * a[1] * a[14] - a[4] * a[2] * a[13] - a[12] * a[1] * a[6] + a[12] * a[2] * a[5]
  inv[3] = -a[1] * a[6] * a[11] + a[1] * a[7] * a[10] + a[5] * a[2] * a[11] - a[5] * a[3] * a[10] - a[9] * a[2] * a[7] + a[9] * a[3] * a[6]
  inv[7] = a[0] * a[6] * a[11] - a[0] * a[7] * a[10] - a[4] * a[2] * a[11] + a[4] * a[3] * a[10] + a[8] * a[2] * a[7] - a[8] * a[3] * a[6]
  inv[11] = -a[0] * a[5] * a[11] + a[0] * a[7] * a[9] + a[4] * a[1] * a[11] - a[4] * a[3] * a[9] - a[8] * a[1] * a[7] + a[8] * a[3] * a[5]
  inv[15] = a[0] * a[5] * a[10] - a[0] * a[6] * a[9] - a[4] * a[1] * a[10] + a[4] * a[2] * a[9] + a[8] * a[1] * a[6] - a[8] * a[2] * a[5]
  let det = a[0] * inv[0] + a[1] * inv[4] + a[2] * inv[8] + a[3] * inv[12]
  det = det ? 1 / det : 0
  for (let i = 0; i < 16; i++) inv[i] *= det
  return inv
}
function apply(m: Float32Array, p: [number, number, number, number]): [number, number, number, number] {
  return [0, 1, 2, 3].map((r) => m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r] * p[3]) as [number, number, number, number]
}

export class OrbitCamera {
  target: V3 = [0, 0, 0]
  yaw = -35; pitch = 32; dist = 120; fov = 40
  eye(): V3 {
    const y = (this.yaw * Math.PI) / 180, p = (this.pitch * Math.PI) / 180
    return [this.target[0] + this.dist * Math.cos(p) * Math.sin(y), this.target[1] + this.dist * Math.sin(p), this.target[2] + this.dist * Math.cos(p) * Math.cos(y)]
  }
  view() { return lookAt(this.eye(), this.target, [0, 1, 0]) }
  proj(w: number, h: number) { return perspective(this.fov, w / Math.max(1, h), Math.max(0.05, this.dist * 0.01), this.dist * 40 + 5000) }
  vp(w: number, h: number) { return mul(this.proj(w, h), this.view()) }
  /** ray through a canvas position: origin and normalised direction */
  ray(x: number, y: number, w: number, h: number): { o: V3; d: V3 } {
    const inv = invert(this.vp(w, h))
    const nx = (2 * x) / w - 1, ny = 1 - (2 * y) / h
    const a = apply(inv, [nx, ny, -1, 1]), b = apply(inv, [nx, ny, 1, 1])
    const A: V3 = [a[0] / a[3], a[1] / a[3], a[2] / a[3]], B: V3 = [b[0] / b[3], b[1] / b[3], b[2] / b[3]]
    return { o: A, d: norm(sub(B, A)) }
  }
  /** screen position of a world point (null when behind the camera) */
  project(p: V3, w: number, h: number): [number, number] | null {
    const c = apply(this.vp(w, h), [p[0], p[1], p[2], 1])
    if (c[3] <= 0.001) return null
    return [((c[0] / c[3] + 1) * 0.5) * w, ((1 - c[1] / c[3]) * 0.5) * h]
  }
}

/** '#rrggbb' → [r, g, b] 0..1 */
export function rgbOf(c: string): [number, number, number] {
  if (c.startsWith('#')) { const h = c.slice(1); return [parseInt(h.slice(0, 2), 16) / 255, parseInt(h.slice(2, 4), 16) / 255, parseInt(h.slice(4, 6), 16) / 255] }
  const m = /rgba?\(([^)]+)\)/.exec(c)
  if (m) { const p = m[1].split(',').map(parseFloat); return [p[0] / 255, p[1] / 255, p[2] / 255] }
  return [0.5, 0.5, 0.5]
}
