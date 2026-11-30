// "Terminal Data · HH:MM:SS" footer with the static LIVE badge (31 px), shared by the News pages (Qt NewsFooter).
import { t } from '../../../core/i18n'
import { Painted } from './painted'
import { M, mono, W, textIn, tw, fill, frame, dot, qdate } from './qt'

export class NewsFooter extends Painted {
  time: string | null = null
  live = true
  setTime(t: string | null) { if (t !== this.time) { this.time = t; this.update() } }
  setLive(l: boolean) { if (l !== this.live) { this.live = l; this.update() } }
  paint(g: CanvasRenderingContext2D, w: number) {
    fill(g, 0, 0, w, 31, M('#060402'))
    fill(g, 0, 0, w, 1, M('#1a1806'))
    textIn(g, t('news', 'Terminal Data · %1', this.time ? qdate(this.time, 'HH:mm:ss') : '--:--:--'), 7, 1, 400, 30, mono(10), M('#51504a'))
    const liveText = this.live ? t('news', 'LIVE') : t('news', 'STALE')
    const bf = mono(10, W.Bold, 0.5)
    const bw = Math.max(50, tw(g, liveText, bf) + 22)
    const x = w - 6 - bw, y = 7
    fill(g, x, y, bw, 20, this.live ? M('#382e08') : M('#1c1a14'))
    frame(g, x, y, bw, 20, this.live ? M('#5c4d12') : M('#2c2a22'))
    dot(g, x + 8, y + 10, 2.5, this.live ? M('#a79711') : M('#55534c'))
    textIn(g, liveText, x + 14, y, bw - 14, 20, bf, this.live ? M('#e8d491') : M('#6b685f'))
  }
}
