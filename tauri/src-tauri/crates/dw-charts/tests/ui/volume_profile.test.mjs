// Port of tests/charts/core/volume_profile_tests.cpp (the two volume-profile cases of quant-terminal
// test/reference.test.js): the math of tauri/ui/pages/charts/vp.ts (VolumeProfile.profile, SessionVolumeProfile.sessions
// and periodFor) on the last bars of quant-terminal/test/fixtures/btc-1d.json.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import path from 'node:path'
import { VolumeProfile, SessionVolumeProfile } from '../../../../../ui/pages/charts/vp.ts'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../../../..')
const bars = JSON.parse(readFileSync(path.join(root, 'quant-terminal/test/fixtures/btc-1d.json'), 'utf8'))
const sum = (v, from = 0, to = v.length - 1) => v.slice(from, to + 1).reduce((s, x) => s + x, 0)
// lib/indicators.js periodKey for "month": the UTC year and month (0-based)
const monthKey = (t) => { const d = new Date(t * 1000); return `${d.getUTCFullYear()}-${d.getUTCMonth()}` }

test('volume profile conserves volume and its value area holds 70%', () => {
  assert.ok(bars.length > 200)
  const sample = bars.slice(bars.length - 200)
  const prof = VolumeProfile.profile(sample, 24, 70)
  assert.ok(prof)
  const total = sum(prof.total)
  const want = sample.reduce((s, b) => s + (Number.isNaN(b.volume) ? 0 : b.volume || 0), 0)
  assert.ok(Math.abs(total - want) / want < 1e-9) // no volume lost or invented
  assert.ok(sum(prof.total, prof.vaLow, prof.vaHigh) / total >= 0.7)
  assert.ok(prof.vaLow <= prof.poc && prof.poc <= prof.vaHigh)
  assert.equal(prof.total[prof.poc], Math.max(...prof.total))
})

test('session volume profile: one profile per session, each from that session’s bars only', () => {
  // Daily bars grouped by month: every session is one calendar month and they tile the bars with no gaps or overlaps.
  const sessions = SessionVolumeProfile.sessions(bars, 'month', (t) => monthKey(t))
  assert.ok(sessions.length > 12) // many monthly sessions
  sessions.forEach((s, i) => {
    assert.equal(monthKey(bars[s.from].time), monthKey(bars[s.to].time))
    if (i) assert.equal(s.from, sessions[i - 1].to + 1)
  })
  assert.equal(sessions[sessions.length - 1].to, bars.length - 1)
  // A session's profile is the same as a plain profile of just its bars: the POC sits inside the value area.
  const s = sessions[5]
  const prof = VolumeProfile.profile(bars.slice(s.from, s.to + 1), 24, 70)
  assert.ok(prof && prof.poc >= prof.vaLow && prof.poc <= prof.vaHigh)
  // Auto picks days for intraday charts, months on the daily chart, years on weekly and slower.
  assert.equal(SessionVolumeProfile.periodFor('Auto', 3600), 'day')
  assert.equal(SessionVolumeProfile.periodFor('Auto', 86400), 'month')
  assert.equal(SessionVolumeProfile.periodFor('Auto', 7 * 86400), 'year')
  assert.equal(SessionVolumeProfile.periodFor('Week', 3600), 'week')
})
