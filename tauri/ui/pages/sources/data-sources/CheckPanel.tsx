// Sources › Data Sources, above the sources (the Qt app's CheckPanel): what is wrong with the data now (dw-app watchdog)
// and, unfolded, every key figure with the other sources that give it (the economy domain's `checks.items`, when it
// provides them).
import { useState } from 'react'
import { t, locale } from '../../../core/i18n'
import { pal, alpha } from '../../../core/theme'
import { useEvent, useRpc, hook } from '../../../core/page'
import { Tip } from '../../../kit'
import type { Figures, Issue } from '../../../api/app'

const HEAD = 38, PAD = 10

function hm(ms: number) {
  const d = new Date(ms)
  const p = (n: number) => String(n).padStart(2, '0')
  if (d.toDateString() === new Date().toDateString()) return `${p(d.getHours())}:${p(d.getMinutes())}`
  return `${d.getDate()} ${new Intl.DateTimeFormat(locale(), { month: 'short' }).format(d)} ${p(d.getHours())}:${p(d.getMinutes())}`
}

interface Line { mark: string; left: string; mid: string; right: string; tip: string; tone: number; head?: boolean }

export function CheckPanel({ phone }: { phone: boolean }) {
  const issuesR = useRpc<Issue[]>('checks.issues', null, [], 60_000)
  const figuresR = useRpc<Figures>('checks.figures', null, [], 60_000)
  useEvent('checks', () => issuesR.reload())
  useEvent('checks.figures', () => figuresR.reload())
  const [open, setOpen] = useState(!!hook('DW_CHECKS_OPEN'))
  const [hover, setHover] = useState(false)
  const c = pal()
  const lh = phone ? 40 : 24
  const issues: Line[] = (issuesR.data ?? []).map((i) => {
    const tone = i.kind === 'result' || i.kind === 'source' || i.kind === 'network' ? 3 : 2
    return { tone, mark: tone === 3 ? '!' : '≠', left: i.title, mid: i.detail, right: t('checks', 'seen at %1', hm(i.since)), tip: i.title + '\n' + i.detail }
  })
  const f = figuresR.data
  let summary: string
  const figures: Line[] = []
  // the Qt panel always shows a translated summary: no key-figures check yet reads as its first figures not read
  if (!f || !f.available) summary = f ? t('checks', 'The first figures are being read…') : ''
  else {
    const s = f.summary ?? {}
    if (!s.figures) summary = t('checks', 'The first figures are being read…')
    else {
      const parts = [t('checks', '%1 figures', s.figures), t('checks', '%1 confirmed by a second source', s.agree ?? 0)]
      if (s.differ) parts.push(t('checks', '%1 different', s.differ))
      if (s.late) parts.push(t('checks', '%1 late', s.late))
      if (s.missing) parts.push(t('checks', '%1 missing', s.missing))
      if (s.alone) parts.push(t('checks', '%1 with a single source', s.alone))
      summary = parts.join(' · ')
    }
    let ccy = ''
    for (const it of f.items) {
      if (it.ccy !== ccy) { ccy = it.ccy; figures.push({ head: true, left: ccy, mark: '', mid: '', right: '', tip: '', tone: 0 }) }
      const v = String(it.verdict ?? '').toLowerCase()
      const tone = v === 'agree' ? 1 : v === 'differ' ? 2 : v === 'alone' ? 0 : 3
      const left = it.figureName ?? it.figure ?? ''
      const mid = [it.valueText ?? it.value ?? '', it.periodText ?? '', it.sourceText ? '·  ' + it.sourceText : ''].filter(Boolean).join('  ')
      const right = it.othersText ?? (typeof it.others === 'string' ? it.others : '')
      figures.push({ tone, mark: it.verdictName ?? v.toUpperCase(), left, mid, right,
        tip: left + ': ' + mid + (right ? '\n' + t('checks', 'Other sources: %1', right) : '') + (it.line ? '\n' + it.line : '') })
    }
  }
  const toneCol = (x: number) => (x === 1 ? c.up : x === 2 ? c.accent : x === 3 ? c.down : c.textMute)
  const foldText = open ? t('checks', 'HIDE THE FIGURES') : t('checks', 'SHOW THE FIGURES')
  const ell: React.CSSProperties = { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }
  return (
    <div style={{ border: `1px solid ${issues.length ? alpha(c.accent, 140) : c.border}`, borderRadius: 3, background: c.panel, flex: 'none' }}>
      <div style={{ height: HEAD, display: 'flex', alignItems: 'center', gap: 16, padding: '0 10px 0 12px', cursor: phone ? 'pointer' : 'default' }}
        onClick={() => { if (phone) setOpen(!open) }}>
        <span style={{ font: '700 11px var(--mono)', letterSpacing: 1.4, color: c.accentText, whiteSpace: 'nowrap' }}>{t('checks', 'DATA CHECK')}</span>
        <span style={{ font: '12px var(--sans)', color: c.textDim, flex: 1, minWidth: 0, ...ell }}>{summary}</span>
        <button onClick={(e) => { e.stopPropagation(); setOpen(!open) }} onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}
          style={{ height: 22, padding: '0 10px', font: '700 10px var(--mono)', letterSpacing: 1, color: hover ? c.accent : c.textDim, background: hover ? c.panelAlt : 'transparent',
            border: `1px solid ${hover ? c.borderHi : c.border}`, borderRadius: 3, cursor: 'pointer', whiteSpace: 'nowrap' }}>{foldText}</button>
      </div>
      {issues.map((l, i) => (
        <Tip key={i} text={l.tip}>
          <div style={{ height: lh, borderTop: `1px solid ${c.border}`, display: 'flex', flexDirection: phone ? 'column' : 'row', alignItems: phone ? 'stretch' : 'center', padding: phone ? '2px 12px 0' : '0 12px', gap: phone ? 0 : 10 }}>
            <div style={{ display: 'flex', alignItems: 'center', minWidth: 0, height: phone ? lh / 2 - 2 : lh }}>
              <span style={{ width: 20, flex: 'none', font: '700 13px var(--mono)', color: toneCol(l.tone) }}>{l.mark}</span>
              <span style={{ font: '600 12px var(--sans)', color: c.text, width: phone ? undefined : 'clamp(250px, 26%, 380px)', flex: phone ? undefined : 'none', ...ell }}>{l.left}</span>
            </div>
            <span style={{ font: '12px var(--sans)', color: c.textDim, flex: 1, minWidth: 0, paddingLeft: phone ? 20 : 0, ...ell }}>{l.mid}</span>
            {phone ? null : <span style={{ width: 120, textAlign: 'right', font: '12px var(--sans)', color: c.textMute, ...ell }}>{l.right}</span>}
          </div>
        </Tip>
      ))}
      {issues.length ? <div style={{ height: PAD }} /> : null}
      {open ? <>
        {figures.map((l, i) => l.head ? (
          <div key={i} style={{ height: lh, borderTop: `1px solid ${alpha(c.border, 140)}`, padding: '0 12px', display: 'flex', alignItems: 'center', font: '700 12px var(--mono)', letterSpacing: 1, color: c.accentText }}>{l.left}</div>
        ) : (
          <Tip key={i} text={l.tip}>
            {phone ? (
              // phone: verdict and figure on the first line, the value (and its source) under them
              <div style={{ height: lh, borderTop: `1px solid ${alpha(c.border, 140)}`, padding: '0 12px', display: 'flex', flexDirection: 'column' }}>
                <div style={{ height: lh / 2, display: 'flex', alignItems: 'center' }}>
                  <span style={{ width: 118, flex: 'none', font: '700 9px var(--mono)', letterSpacing: 0.8, color: toneCol(l.tone), ...ell }}>{l.mark}</span>
                  <span style={{ flex: 1, minWidth: 0, font: '12px var(--sans)', color: c.textDim, ...ell }}>{l.left}</span>
                </div>
                <span style={{ height: lh / 2, lineHeight: `${lh / 2}px`, font: '12px var(--sans)', color: c.text, ...ell }}>{l.mid}</span>
              </div>
            ) : (
              <div style={{ height: lh, borderTop: `1px solid ${alpha(c.border, 140)}`, padding: '0 12px', display: 'flex', alignItems: 'center', gap: 0 }}>
                <span style={{ width: 118, flex: 'none', font: '700 9px var(--mono)', letterSpacing: 0.8, color: toneCol(l.tone), ...ell }}>{l.mark}</span>
                <span style={{ width: 220, flex: 'none', font: '12px var(--sans)', color: c.textDim, ...ell }}>{l.left}</span>
                <span style={{ flex: 46, minWidth: 0, font: '12px var(--sans)', color: c.text, ...ell }}>{l.mid}</span>
                <span style={{ flex: 54, minWidth: 0, paddingLeft: 12, font: '12px var(--sans)', color: c.textDim, ...ell }}>{l.right}</span>
              </div>
            )}
          </Tip>
        ))}
        <div style={{ height: PAD }} />
      </> : null}
    </div>
  )
}
