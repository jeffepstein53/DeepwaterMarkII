// TERMINAL TV (Qt TvPane): the channels' own YouTube live streams in YouTube's embed player (muted by default). The
// player exists only while the page is visible. A channel with no live stream (player error) leaves a short message band
// and gives the height to the calendar.
// Origin: YouTube refuses a player whose page is not on an http(s) origin (error 153), and the app window runs under
// tauri://localhost on macOS, iOS and Linux. As the Qt app (WKWebView under https://deepwater-terminal.com/tv/, or the
// Charts local API's http://localhost:<port>/squawk-tv on Windows), the player page comes from a real http origin:
// dw-news serves it on 127.0.0.1 (squawk.tvPage) and it relays the player's messages ({dwTv: "ready" | "state:<n>" |
// "error:<n>"}). Without that page (Android: the window is already on http://tauri.localhost) the embed goes straight
// into the app page when it is http(s); otherwise the pane says the player cannot run here.
// DW_SQUAWK_TV_REPORT (test hook): each player message is reported to Rust (squawk.tvReport → stderr).
import { useEffect, useRef, useState } from 'react'
import { get, set } from '../../../core/settings'
import { call, openWebLink } from '../../../core/ipc'
import { hook, usePageActive } from '../../../core/page'
import { isDefault, onAccent, roles, map } from '../../../core/theme'
import { Canvas, Painted, useWidget } from '../kit/painted'
import { M, mono, cond, sans, W, textIn, textAt, tw, fill, rrect, elide, wrapLines, measureCtx, hit, type Rect } from '../kit/qt'
import { L, tw_ } from './widgets'

export const TITLE_H = 36, VIDEO_TOP = 40, CAPTION_H = 33
const CHANNELS = [
  { name: 'Bloomberg Television', shortName: 'Bloomberg', letter: 'B', id: 'UCIALMKvObZNtJ6AmdCLP7Lg' },
  { name: 'Yahoo Finance', shortName: 'Yahoo', letter: 'Y', id: 'UCEAZeUIeJs0IjQiqTCdVSIg' },
  { name: 'CNBC Television', shortName: 'CNBC', letter: 'C', id: 'UCrp_UI8XtuYfpiqluWLD7Lw' },
]
export const tvPreferredHeight = (w: number, pageH: number) => VIDEO_TOP + Math.max(100, Math.min(Math.round((w * 310) / 665), Math.max(310, Math.round(pageH * 0.42)))) + CAPTION_H
export const tvMinimumHeight = () => VIDEO_TOP + 100 + CAPTION_H
export const tvIdleHeight = () => VIDEO_TOP + 76 + CAPTION_H
const noTv = () => !!hook('DW_SQUAWK_NO_TV')
/** channels whose last load ended in a player error (kept across visits) */
const noLive = new Set<number>()
/** the player cannot run in this web view (no http origin for it, or YouTube refused the web view: errors 5, 152, 153) */
let unavailable = false
const httpPage = () => location.protocol === 'http:' || location.protocol === 'https:'
const report = (state: string, player: string) => { if (hook('DW_SQUAWK_TV_REPORT')) call('squawk.tvReport', { state, page: location.origin, player }).catch(() => {}) }

class TvHead extends Painted {
  cur = Math.max(0, Math.min(CHANNELS.length - 1, get<number>('news.squawk.tvChannel', 0)))
  hover = -1
  state = ''
  playing = false
  showPlayer = false
  onPick: (i: number) => void = () => {}
  titleRight() { return 25 + tw(measureCtx(), tw_('TERMINAL TV'), mono(12, W.ExtraBold, 1.9)) }
  openRect(): Rect {
    const narrow = this.w < 620
    const w = narrow ? 34 : tw(measureCtx(), tw_('Open on YouTube'), cond(12, W.Medium)) + 34
    return { x: this.w - 8 - w, y: 6, w, h: 25 }
  }
  buttons(): { rs: Rect[]; compact: boolean } {
    const g = measureCtx(), f = cond(12, W.DemiBold)
    const x0 = this.titleRight() + 12, gap = 7, right = this.openRect().x - 10
    for (let pass = 0; pass < 2; pass++) {
      const out: Rect[] = []
      let x = x0
      for (const c of CHANNELS) { const w = tw(g, pass === 0 ? c.name : c.shortName, f) + 30; out.push({ x, y: 6, w, h: 25 }); x += w + gap }
      if (out[out.length - 1].x + out[out.length - 1].w <= right || pass === 1) return { rs: out, compact: pass === 1 }
    }
    return { rs: [], compact: false }
  }
  videoArea(): Rect { return { x: 0, y: VIDEO_TOP, w: this.w, h: this.h - VIDEO_TOP - CAPTION_H } }
  paint(g: CanvasRenderingContext2D, Wd: number, H: number) {
    fill(g, 0, 0, Wd, H, L.page())
    fill(g, 0, 0, Wd, TITLE_H + 2, L.head())
    fill(g, 0, H - CAPTION_H, Wd, CAPTION_H, M('#0c0805'))
    const va = this.videoArea()
    fill(g, va.x, va.y, va.w, va.h, M('#000000'))
    g.strokeStyle = M('#9a7a22'); g.lineWidth = 1.3
    rrect(g, 7, 13, 12, 9, 1.5); g.stroke()
    g.beginPath(); g.moveTo(10, 10.5); g.lineTo(13, 13); g.moveTo(16, 10.5); g.lineTo(13, 13); g.stroke()
    textAt(g, tw_('TERMINAL TV'), 25, 23, mono(12, W.ExtraBold, 1.9), M('#d5d3cd'))
    const { rs, compact } = this.buttons()
    const f = cond(12, W.DemiBold)
    rs.forEach((r, i) => {
      const on = i === this.cur, hov = i === this.hover
      g.strokeStyle = on ? M('#6e5512') : hov ? M('#4a4030') : M('#2a2418'); g.lineWidth = 1
      g.fillStyle = on ? M('#3e2e02') : M('#0c0805')
      rrect(g, r.x + 0.5, r.y + 0.5, r.w - 1, r.h - 1, 2); g.fill(); g.stroke()
      const b = { x: r.x + 9, y: r.y + r.h / 2 - 6.5, w: 13, h: 13 }
      if (on) { g.fillStyle = M('#f2c418'); rrect(g, b.x, b.y, b.w, b.h, 2.5); g.fill() }
      textIn(g, CHANNELS[i].letter, b.x, b.y, b.w, b.h, mono(9, W.Bold), on ? (isDefault() ? '#3a2a00' : onAccent()) : M('#8d8a82'), 'center')
      textIn(g, compact ? CHANNELS[i].shortName : CHANNELS[i].name, r.x + 27, r.y, r.w - 27, r.h, f, on ? M('#e1bd4a') : hov ? M('#e6e4dc') : M('#bfbeb7'))
    })
    const o = this.openRect()
    g.strokeStyle = this.hover === 99 ? M('#4a4030') : M('#2a2418'); g.fillStyle = M('#0c0805'); g.lineWidth = 1
    rrect(g, o.x + 0.5, o.y + 0.5, o.w - 1, o.h - 1, 2); g.fill(); g.stroke()
    g.strokeStyle = M('#7b776f'); g.lineWidth = 1.1
    const ix = o.x + 14, iy = o.y + o.h / 2
    g.strokeRect(ix - 4.5, iy - 3, 7.5, 7.5)
    g.beginPath(); g.moveTo(ix - 0.5, iy + 0.5); g.lineTo(ix + 4.5, iy - 4.5); g.moveTo(ix + 1.5, iy - 4.5); g.lineTo(ix + 4.5, iy - 4.5); g.lineTo(ix + 4.5, iy - 1.5); g.stroke()
    if (o.w > 50) textIn(g, tw_('Open on YouTube'), o.x + 25, o.y, o.w - 25, o.h, cond(12, W.Medium), this.hover === 99 ? M('#b3afa5') : M('#7b776f'))
    if (!this.showPlayer) {
      let msg: string
      if (noTv()) msg = 'Player off (DW_SQUAWK_NO_TV)'
      else if (unavailable) msg = tw_('The live player cannot play in this web view.\nUse Open on YouTube.')
      else if (this.state.startsWith('error')) msg = tw_('%1 has no live stream on YouTube right now.\nTry another channel, or Open on YouTube.', CHANNELS[this.cur].name)
      else if (!this.playing) msg = tw_('Paused while the page is hidden')
      else msg = tw_('Connecting to %1…', CHANNELS[this.cur].name)
      const mf = mono(11, W.Normal, 1)
      const ls = msg.split('\n').flatMap((p) => wrapLines(g, p, mf, va.w - 40))
      const y0 = va.y + va.h / 2 - (ls.length * 15) / 2
      ls.forEach((l, i) => textIn(g, l, va.x + 20, y0 + i * 15, va.w - 40, 15, mf, M('#6d6a62'), 'center'))
    }
    const cap = tw_("Live when the network is broadcasting · powered by each channel's own YouTube stream, not hosted by this app.")
    const cf = sans(10)
    textIn(g, elide(g, cap, cf, Wd - 16), 8, H - CAPTION_H + 10, Wd - 16, 14, cf, isDefault() ? M('#3d382f') : roles().textFaint)
  }
  mouseMove(x: number, y: number) {
    let h = this.buttons().rs.findIndex((r) => hit(r, x, y))
    if (hit(this.openRect(), x, y)) h = 99
    if (h !== this.hover) { this.hover = h; this.update(); this.setCursor(h >= 0 ? 'pointer' : 'default') }
    if (h === 99) this.showTip(tw_('Open the live page of %1 in your browser', CHANNELS[this.cur].name))
    else if (y > this.h - CAPTION_H) this.showTip(tw_("Live when the network is broadcasting · powered by each channel's own YouTube stream, not hosted by this app."))
    else this.hideTip()
  }
  leave() { if (this.hover !== -1) { this.hover = -1; this.update() } }
  mousePress(x: number, y: number) {
    const rs = this.buttons().rs
    for (let i = 0; i < rs.length; i++) if (hit(rs[i], x, y) && i !== this.cur) { this.cur = i; set('news.squawk.tvChannel', i); this.onPick(i); this.update(); return }
    if (hit(this.openRect(), x, y)) openWebLink('https://www.youtube.com/channel/' + CHANNELS[this.cur].id + '/live')
  }
}

export function tvIdle(cur?: number) { return noTv() || unavailable || noLive.has(cur ?? get<number>('news.squawk.tvChannel', 0)) }

export function TvPane({ w, h, onIdleChanged }: { w: number; h: number; onIdleChanged: () => void }) {
  const active = usePageActive()
  const head = useWidget(() => new TvHead())
  const frameRef = useRef<HTMLIFrameElement>(null)
  const [cur, setCur] = useState(head.cur)
  const [state, setState] = useState('')
  const [gen, setGen] = useState(0)
  const playing = active && !noTv()
  head.playing = playing
  head.state = state
  head.onPick = (i) => { const was = tvIdle(cur); setCur(i); setState(''); setGen((n) => n + 1); if (tvIdle(i) !== was) onIdleChanged() }
  // the player page on the local http origin (undefined while asked; null: none, see the header)
  const [page, setPage] = useState<{ key: string; url: string | null } | undefined>()
  const key = `${cur}-${gen}`
  useEffect(() => {
    if (!playing) return
    let live = true
    call<{ url: string | null }>('squawk.tvPage', { channel: CHANNELS[cur].id })
      .then((r) => { if (live) setPage({ key, url: r?.url ?? null }) })
      .catch(() => { if (live) setPage({ key, url: null }) })
    return () => { live = false }
  }, [playing, cur, gen, key])
  const pageUrl = page?.key === key ? page.url : undefined
  const direct = pageUrl === null && httpPage()
  useEffect(() => {
    if (pageUrl !== null || direct || unavailable) return
    unavailable = true
    report('unavailable', '')
    onIdleChanged()
    head.update()
  }, [pageUrl, direct, onIdleChanged, head])
  const showPlayer = playing && !unavailable && !state.startsWith('error') && (!!pageUrl || direct)
  head.showPlayer = showPlayer
  useEffect(() => { head.update() })
  const onMessage = (m: string) => {
    if (m.startsWith('error:')) {
      setState(m)
      const code = m.slice(6)
      const was = tvIdle(cur)
      // a web view YouTube refuses (no H.264: 5; origin / configuration: 152, 153) fails on every channel
      if (code === '5' || code === '152' || code === '153') unavailable = true
      else noLive.add(cur)
      if (!was) onIdleChanged()
    } else if (m === 'state:1') {
      setState('playing')
      if (noLive.has(cur)) { noLive.delete(cur); onIdleChanged() }
    }
  }
  const src = pageUrl ?? `https://www.youtube-nocookie.com/embed/live_stream?channel=${CHANNELS[cur].id}&autoplay=1&mute=1&playsinline=1&rel=0&enablejsapi=1&origin=${encodeURIComponent(location.origin)}`
  // the player's messages: the local page's {dwTv} relay, or (embed straight in the app page) the YouTube IFrame API
  // protocol without loading its script: "listening", then onStateChange / onError events
  useEffect(() => {
    if (!playing) return
    const f = (e: MessageEvent) => {
      if (!frameRef.current || e.source !== frameRef.current.contentWindow) return
      let d: any
      try { d = typeof e.data === 'string' ? JSON.parse(e.data) : e.data } catch { return }
      if (!d || typeof d !== 'object') return
      if (typeof d.dwTv === 'string') { report(d.dwTv, src); onMessage(d.dwTv); return }
      if (d.event === 'onError') { report('error:' + d.info, src); onMessage('error:' + d.info) }
      else if (d.event === 'onStateChange' || (d.event === 'infoDelivery' && d.info && typeof d.info.playerState === 'number')) {
        const s = d.event === 'onStateChange' ? d.info : d.info.playerState
        if (s === 1) { report('state:1', src); onMessage('state:1') }
      } else if (d.event === 'onReady') {
        report('ready', src)
        const post = (func: string, args: unknown[] = []) => frameRef.current?.contentWindow?.postMessage(JSON.stringify({ event: 'command', func, args, id: 1, channel: 'widget' }), '*')
        post('mute'); post('playVideo')
      }
    }
    window.addEventListener('message', f)
    return () => window.removeEventListener('message', f)
  })
  const onLoad = () => {
    if (pageUrl) return   // the local page talks by itself
    const win = frameRef.current?.contentWindow
    if (!win) return
    const hello = () => {
      win.postMessage(JSON.stringify({ event: 'listening', id: 1, channel: 'widget' }), '*')
      for (const ev of ['onReady', 'onStateChange', 'onError'])
        win.postMessage(JSON.stringify({ event: 'command', func: 'addEventListener', args: [ev], id: 1, channel: 'widget' }), '*')
    }
    hello()
    let n = 0
    const iv = setInterval(() => { if (++n > 8 || !frameRef.current) clearInterval(iv); else hello() }, 500)
  }
  const va = { x: 0, y: VIDEO_TOP, w, h: h - VIDEO_TOP - CAPTION_H }
  const pw = Math.min(va.w, va.h * 1.7)
  const ch = CHANNELS[cur]
  return (
    <div style={{ position: 'relative', width: w, height: h }}>
      <Canvas widget={head} style={{ position: 'absolute', inset: 0, width: '100%', height: '100%' }} />
      {showPlayer && va.h > 0 ? (
        <iframe key={key} ref={frameRef} src={src} title={ch.name} onLoad={onLoad}
          allow="autoplay; encrypted-media; picture-in-picture; fullscreen" allowFullScreen referrerPolicy="strict-origin-when-cross-origin"
          style={{ position: 'absolute', left: Math.round(va.w / 2 - pw / 2), top: va.y, width: Math.round(pw), height: va.h, border: 0, background: map('#000000') }} />
      ) : null}
    </div>
  )
}
