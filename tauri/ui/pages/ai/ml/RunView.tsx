// AI › ML › Runs: one training's result (the Qt app's MlPage::showRun, showUnsupervised, showSelf, showRl, showSemiBlock
// and addTrading): what it learned from, metrics against no skill and persistence, the volatility references, the test
// predictions traded after costs, walk-forward and cross-validation, the latest row, and the charts.
import { useEffect, useState, type CSSProperties, type ReactNode } from 'react'
import { pal } from '../../../core/theme'
import { mlChart, type Algo, type Chart, type Run } from '../../../api/ml'
import { T, Micro, fixed, jnum, pct, ret, roundInt, stateName, transformLabel, groupColor, groupName } from './common'
import { EquityChart, ImportanceBars, KScan, LossChart, PredChart, RegimeStrip, RlCurve, ScatterMap, ScoreLine } from './charts'
import { Zone } from '../../../kit'

const L = ({ children, f = 'mono10', c, b, style }: { children: ReactNode; f?: 'mono10' | 'mono11' | 'mono12' | 'sans10' | 'sans11' | 'sans12'; c?: string; b?: boolean; style?: CSSProperties }) =>
  <div className={'ml-t ' + f + (b ? ' b' : '')} style={{ color: c, ...style }}>{children}</div>
const Gap = ({ h }: { h: number }) => <div style={{ height: h, flex: 'none' }} />

/** a QGridLayout of labels: the first column stretches, the others are right-aligned */
function Grid({ heads, rows, gap = 16, firstLeft = true }: { heads: string[]; rows: { cells: ReactNode[] }[]; gap?: number; firstLeft?: boolean }) {
  const n = heads.length
  return (
    <div className="ml-grid" style={{ gridTemplateColumns: `minmax(0, 1fr) repeat(${n - 1}, auto)`, columnGap: gap }}>
      {heads.map((h, k) => <div key={'h' + k} className="ml-micro" style={{ textAlign: k || !firstLeft ? 'right' : 'left' }}>{h}</div>)}
      {rows.map((r, i) => r.cells.map((c, k) => <div key={i + '-' + k} style={{ textAlign: k ? 'right' : 'left', minWidth: 0 }}>{c}</div>))}
    </div>
  )
}
const cell = (s: string, color: string, bold = false, sans = false) => <span className={sans ? 'ml-t sans11' : 'ml-t mono11' + (bold ? ' b' : '')} style={{ color }}>{s}</span>

function useChart(r: Run): Chart | null {
  const [c, setC] = useState<Chart | null>(null)
  useEffect(() => {
    setC(null)
    if (r.state !== 'done') return
    let live = true
    mlChart(r.id, 20000).then((x) => { if (live) setC(x) }).catch(() => {})
    return () => { live = false }
  }, [r.id, r.state])
  return c
}

function Pending({ r }: { r: Run }) {
  const p = pal()
  if (r.state === 'running') return <L f="mono11" c={p.warn}>{T('Training: %1 (%2%)', r.stage, roundInt(r.pct))}</L>
  return <L f="mono11" c={r.state === 'failed' ? p.down : p.textDim} style={{ whiteSpace: 'pre-wrap' }}>{r.error || stateName(r.state)}</L>
}

/** the test predictions traded after costs (train.py trading_eval): money, not only accuracy */
function Trading({ trd }: { trd: any }) {
  const p = pal()
  if (!trd || !Object.keys(trd).length) return null
  const mo = trd.model ?? {}
  const lines: [string, any][] = [
    [T('Model, after costs'), mo.x1 ?? {}], [T('Model, before costs'), mo.x0 ?? {}], [T('Model, costs × 2'), mo.x2 ?? {}], [T('Model, costs × 3'), mo.x3 ?? {}],
    [T('Buy & hold'), trd.buy_hold ?? {}], [T('Trend (20-row average)'), trd.trend ?? {}], [T('Constant exposure'), trd.constant ?? {}],
  ]
  const vc = trd.vs_constant ?? {}
  const pv = jnum(vc.p), pw = jnum(vc.p_worse)
  return (<>
    <Gap h={6} />
    <Zone name="ml.trading">
    <Micro>{T('TRADED AFTER COSTS (TEST ROWS)')}</Micro>
    <Grid heads={['', T('NET'), T('SHARPE'), T('MAX DRAWDOWN'), T('TRADES')]} rows={lines.map(([label, o], i) => {
      const net = jnum(o.total_return)
      const nc = !Number.isFinite(net) ? p.textMute : net >= 0 ? p.up : p.down
      return { cells: [cell(label, i === 0 ? p.text : p.textDim, false, true), cell((net >= 0 ? '+' : '') + pct(net, 2), nc, i === 0), cell(fixed(jnum(o.sharpe), 2), p.textDim),
        cell(pct(-jnum(o.max_drawdown)), p.textDim), cell(String(o.trades ?? 0), p.textDim)] }
    })} />
    </Zone>
    <L f="sans11" c={p.textMute}>{T('%1, %2 bp a side; in the market %3 of the time. Constant exposure: that share held all along. Against it: %4 bp a row after costs, p %5: %6',
      trd.side === 'long_short' ? T('Long when the model says up, short otherwise') : T('Long when the model says up, flat otherwise'),
      jnum(trd.cost_bp).toFixed(1), pct(jnum(mo.x1?.exposure), 0), fixed(jnum(vc.mean_diff_bp), 2), fixed(pv, 3),
      pv < 0.05 ? T('the timing earns more than simply being in the market that much.')
        : pw < 0.05 ? T('the timing loses against simply being in the market that much, and not by chance.')
          : T('the timing is not distinguishable from simply being in the market that much.'))}</L>
  </>)
}

function SemiBlock({ res }: { res: any }) {
  const p = pal()
  const sm = res.semi ?? {}
  let t = T('Labels kept: %1 training rows (%2); %3 labels hidden', sm.labelled ?? 0, pct(jnum(sm.share), 1), sm.hidden ?? 0)
  if ((sm.blank ?? 0) > 0) t += ' · ' + T('%1 rows without a label in the file', sm.blank)
  if (sm.pseudo_labelled != null) t += ' · ' + T('it labelled %1 rows itself in %2 round(s)', sm.pseudo_labelled, sm.iterations ?? 0)
  const rows: [string, any][] = [[T('This model: kept labels + unlabelled rows'), res.test ?? {}], [T('Same model, kept labels only'), sm.labels_only ?? {}],
    [T('Same model, every label (upper bound)'), sm.all_labels ?? {}], [T('No skill'), res.baseline ?? {}]]
  return (<>
    <L c={p.textDim}>{t}</L>
    <Grid heads={[T('ON THE SAME TEST ROWS'), T('BALANCED ACC.'), 'ROC AUC']} rows={rows.map(([label, o], i) => ({
      cells: [cell(label, i === 0 ? p.text : p.textDim, false, true), cell(pct(jnum(o.balanced_accuracy)), i === 0 ? p.text : p.textDim, i === 0),
        cell(o.roc_auc != null ? pct(jnum(o.roc_auc)) : '—', p.textDim)],
    }))} />
    <L f="sans11" c={p.textMute}>{T('The unlabelled rows help when this model beats "kept labels only"; the closer it gets to "every label", the more they gave back.')}</L>
    <Gap h={6} />
  </>)
}

function Supervised({ r, algo }: { r: Run; algo: (id: string) => Algo | undefined }) {
  const p = pal()
  const chart = useChart(r)
  const job = r.job
  const a = algo(job.algorithm)
  const feats = (job.features ?? []).filter((f: string) => f !== job.target || (job.horizon ?? 0) > 0)
  const head = <L c={p.textDim}>{T('%1 · target: %2 of %3, %4 row(s) ahead · %5 feature(s)%6', a ? a.name : job.algorithm, transformLabel(job.target_transform ?? ''), job.target ?? '',
    job.horizon ?? 0, feats.length, job.lags ? ' + ' + T('%1 lag(s)', job.lags) : '')}</L>
  if (r.state !== 'done') return <>{head}<Pending r={r} /></>
  const res = r.result
  const cls = res.task === 'classification'
  const tp = res.test_period ?? [], trp = res.train_period ?? []
  const d10 = (s: any) => String(s ?? '').slice(0, 10)
  const te = res.test ?? {}, trn = res.train ?? {}, base = res.baseline ?? {}, pers = res.persistence ?? {}
  const hasPers = Object.keys(pers).length > 0
  const heads = [T('METRIC'), T('TEST'), T('TRAINING'), T('NO SKILL')]
  if (hasPers) heads.push(T('PERSISTENCE'))
  const metricRows: [string, string][] = cls
    ? [['balanced_accuracy', T('Balanced accuracy')], ['accuracy', T('Accuracy')], ['roc_auc', 'ROC AUC'], ['precision', T('Precision')], ['recall', T('Recall')], ['f1', 'F1']]
    : [['mae', T('Mean absolute error')], ['rmse', 'RMSE'], ['r2', 'R²'], ['direction_accuracy', T('Right direction')]]
  const rule = base.rule ?? ''
  const ruleText = rule === 'majority' ? T('always class %1, the most frequent in training', base.class ?? 0)
    : rule === 'mean' ? T('always the training mean')
      : rule === 'mean_direction' ? T('always the training mean (for the direction: always up when that mean is above 0)') : rule
  const refs = res.references ?? {}
  const key = cls ? 'balanced_accuracy' : 'mae'
  const score = (o: any) => (cls ? pct(jnum(o?.[key])) : fixed(jnum(o?.[key])))
  const wfr = res.walk_forward ?? {}
  const cv = res.cv ?? {}
  const latest = res.latest ?? {}
  const imp: [string, number][] = (res.importances?.items ?? []).map((v: any) => [v.feature, Number(v.share)])
  const how = res.importances?.method ?? ''
  const howText = how === 'model' ? T("the model's own measure") : how.startsWith('coefficients') ? T('size of the coefficients, features scaled') : how === 'permutation' ? T('loss when the feature is shuffled') : how
  const cm = res.confusion ?? {}
  const labels: number[] = cm.labels ?? [], mx: number[][] = cm.matrix ?? []
  let what = ''
  if (Object.keys(latest).length) {
    const pv = jnum(latest.prediction)
    what = cls && job.target_transform === 'direction'
      ? (pv > 0.5 ? T('UP') : T('NOT UP')) + (latest.probability != null ? '  ' + T('(probability of up %1)', pct(jnum(latest.probability))) : '')
      : cls ? T('class %1', Math.round(pv)) : fixed(pv)
  }
  return (<>
    {head}
    <L c={p.textMute}>{(res.walk_forward && typeof res.walk_forward === 'object'
      ? T('%1 · walk-forward: retrained before each test block, the last time on %2 rows (%3 → %4); tested on %5 rows (%6 → %7) · %8 s',
        cls ? T('classification') : T('regression'), res.train_rows ?? 0, d10(trp[0]), d10(trp[1]), res.test_rows ?? 0, d10(tp[0]), d10(tp[1]), jnum(res.seconds).toFixed(1))
      : T('%1 · trained on %2 rows (%3 → %4), tested on the next %5 rows (%6 → %7) · %8 s',
        cls ? T('classification') : T('regression'), res.train_rows ?? 0, d10(trp[0]), d10(trp[1]), res.test_rows ?? 0, d10(tp[0]), d10(tp[1]), jnum(res.seconds).toFixed(1)))}</L>
    {res.family === 'semi_supervised' ? <SemiBlock res={res} /> : null}
    <Zone name="ml.metrics" label={T('METRIC')}>
    <Grid heads={heads} rows={metricRows.filter(([k]) => te[k] != null).map(([k, label]) => {
      const asPct = cls || k === 'direction_accuracy'
      const f = (o: any) => (o[k] != null ? (asPct ? pct(jnum(o[k])) : fixed(jnum(o[k]))) : '—')
      const cells = [cell(label, p.textDim, false, true), cell(f(te), p.text, true), cell(f(trn), p.textDim), cell(f(base), p.textMute)]
      if (hasPers) cells.push(cell(f(pers), p.textMute))
      return { cells }
    })} />
    </Zone>
    <L f="sans11" c={p.textMute}>{T('No skill: %1. A model is only useful where TEST beats it; TRAINING far above TEST means it learned the past by heart.', ruleText)}</L>
    {hasPers ? <L f="sans11" c={p.textMute}>{T("Persistence: what was last seen happens again (the last change over the same horizon, the last direction, today's level). A second naive rule; on noisy returns the training mean is often the harder one.")}</L> : null}
    {Object.keys(refs).length ? (<>
      <Gap h={6} />
      <Micro>{T('AGAINST THE VOLATILITY REFERENCES (SAME TEST ROWS)')}</Micro>
      <L f="sans11" c={p.textDim}>{T('Model %1 = %2. %3. HAR: a regression on the volatility of the last h, 5h and 22h rows; EWMA: on the exponentially weighted volatility. Both fitted on the same training rows.',
        key, score(te), (['har', 'ewma'] as const).map((name) => {
          const vs = refs['vs_' + name] ?? {}
          const pp = jnum(vs.p), pw = jnum(vs.p_worse)
          return T('%1: %2 → the model %3 (p %4)', name.toUpperCase(), score(refs[name]),
            pp < 0.05 ? T('does better') : pw < 0.05 ? T('does worse') : T('is not distinguishable'), fixed(pp < 0.05 || pw >= 0.05 ? pp : pw, 3))
        }).join(' · ')) + (res.move_threshold_pct != null ? ' ' + T('Big move: beyond %1 %.', fixed(jnum(res.move_threshold_pct), 2)) : '')}</L>
    </>) : null}
    <Trading trd={res.trading} />
    {Object.keys(wfr).length ? <L c={p.textDim}>{T('Walk-forward: the test rows predicted in %1 blocks, each by a model retrained on every row before it (%2 row(s) left out before each block). TEST above is over all the blocks; %3 by block: %4',
      wfr.folds ?? 0, wfr.gap_rows ?? 0, wfr.metric ?? '', (wfr.blocks ?? []).map((b: any) => d10(b.from) + ' ' + (cls ? pct(jnum(b[wfr.metric])) : fixed(jnum(b[wfr.metric])))).join(' · '))}</L> : null}
    {Object.keys(cv).length ? <L c={p.textDim}>{T('Cross-validation on the training rows (%1 folds in time order): %2 = %3 ± %4', cv.folds ?? 0, cv.metric ?? '',
      cls ? pct(jnum(cv.mean)) : fixed(jnum(cv.mean)), cls ? pct(jnum(cv.std)) : fixed(jnum(cv.std)))}</L> : null}
    {what ? (<>
      <L f="mono11" b c={p.accentText}>{T('Latest row (%1), %2 row(s) ahead: %3', String(latest.date ?? '').slice(0, 16), job.horizon ?? 0, what)}</L>
      <L f="sans10" c={p.textMute}>{T("A model's output, not advice: check how it did on the test rows above before giving it any weight.")}</L>
    </>) : null}
    <Gap h={6} />
    <Zone name="ml.predictions">
    <Micro>{cls ? T('TEST PERIOD: HIT RATE') : T('TEST PERIOD: ACTUAL AND PREDICTED')}</Micro>
    <PredChart lines={chart?.pred ?? null} cls={cls} base={cls ? jnum(base.accuracy) : NaN} />
    </Zone>
    {imp.length ? (<>
      <Gap h={6} />
      <Zone name="ml.importance">
      <Micro>{T('WHAT IT RELIES ON (%1)', howText.toUpperCase())}</Micro>
      <ImportanceBars items={imp} />
      </Zone>
    </>) : null}
    {labels.length ? (<>
      <Gap h={6} />
      <Zone name="ml.confusion">
      <Micro>{T('CONFUSION ON THE TEST ROWS (ROWS: ACTUAL, COLUMNS: PREDICTED)')}</Micro>
      <div className="ml-grid" style={{ gridTemplateColumns: `auto repeat(${labels.length}, auto) 1fr`, columnGap: 18, rowGap: 2, justifyItems: 'end' }}>
        <div />{labels.map((l, k) => <span key={'c' + k} className="ml-t mono10 b" style={{ color: p.textMute }}>{String(l)}</span>)}<div />
        {labels.map((l, k) => [
          <span key={'r' + k} className="ml-t mono10 b" style={{ color: p.textMute, justifySelf: 'start' }}>{String(l)}</span>,
          ...(mx[k] ?? []).map((v, j) => <span key={k + '-' + j} className={'ml-t mono11' + (j === k ? ' b' : '')} style={{ color: j === k ? p.up : p.textDim }}>{String(v)}</span>),
          <div key={'e' + k} />,
        ])}
      </div>
      </Zone>
    </>) : null}
  </>)
}

function Unsupervised({ r, algo }: { r: Run; algo: (id: string) => Algo | undefined }) {
  const p = pal()
  const chart = useChart(r)
  const job = r.job, res = r.result ?? {}
  const a = algo(job.algorithm)
  let line = T('%1 · %2 feature(s)', a ? a.name : job.algorithm, (job.features ?? []).length)
  if (job.lags) line += ' + ' + T('%1 lag(s)', job.lags)
  const outcome = job.target ?? ''
  if (outcome) line += ' · ' + T('outcome: %1 of %2 over the next %3 row(s)', transformLabel(job.target_transform ?? ''), outcome, job.horizon ?? 0)
  if (r.state !== 'done') return <><L c={p.textDim}>{line}</L><Pending r={r} /></>
  const kind = res.kind ?? ''
  const per = res.period ?? []
  const tf = job.target_transform ?? ''
  const pctOutcome = tf === 'pct_change'
  const outcomeText = (o: any) => {
    if (!o || !Object.keys(o).length) return '—'
    const m = jnum(o.mean)
    let t = tf === 'direction' ? T('up %1 of the time', pct(m)) : (m >= 0 ? '+' : '') + m.toFixed(pctOutcome ? 3 : 4) + (pctOutcome ? '%' : '')
    if (tf !== 'direction' && typeof o.up_share === 'number') t += '  ·  ' + T('up %1', pct(o.up_share, 0))
    return t
  }
  const as = chart?.assign
  const z = (v: number) => `${v >= 0 ? '+' : '−'}${Math.abs(v).toFixed(1)}σ`
  return (<>
    <L c={p.textDim}>{line}</L>
    <L c={p.textMute}>{T('%1 rows (%2 → %3), all of them used: nothing is held out, nothing is predicted · %4 s', res.rows ?? 0, String(per[0] ?? '').slice(0, 10), String(per[1] ?? '').slice(0, 10), jnum(res.seconds).toFixed(1))}</L>
    {(res.clipped ?? 0) > 0 ? <L c={p.textMute}>{T('%1 extreme values (beyond ±%2σ: bad ticks, crashes) were brought back to ±%2σ so they do not form a group of their own.', res.clipped, jnum(res.clip_sigma).toFixed(0))}</L> : null}
    {kind === 'clustering' || kind === 'anomaly' ? (<>
      {res.quality && Object.keys(res.quality).length ? <L c={p.textDim}>{T('Silhouette %1 (from −1 to 1: above 0.5 well apart, near 0 groups that overlap)  ·  Davies-Bouldin %2 (lower is better)',
        jnum(res.quality.silhouette).toFixed(2), jnum(res.quality.davies_bouldin).toFixed(2))}</L> : null}
      {res.bic != null ? <L c={p.textDim}>{T('BIC %1 · AIC %2 (lower is better, to compare runs with another number of groups)', jnum(res.bic).toFixed(0), jnum(res.aic).toFixed(0))}</L> : null}
      {jnum(res.noise_share) > 0 ? <L c={p.textDim}>{T('%1 of the rows fit no group (noise).', pct(jnum(res.noise_share)))}</L> : null}
      {res.latest && Object.keys(res.latest).length ? (() => {
        const lab = Number(res.latest.label)
        const t = kind === 'anomaly'
          ? T('Latest row (%1): %2 · more unusual than %3 of the rows', String(res.latest.date ?? '').slice(0, 10), groupName(lab, kind), pct(jnum(res.latest.rank), 0))
          : T('Latest row (%1) is in %2', String(res.latest.date ?? '').slice(0, 10), groupName(lab, kind))
        return <L f="mono11" b c={kind === 'anomaly' ? (lab ? p.down : p.accentText) : groupColor(lab)}>{t}</L>
      })() : null}
      <Gap h={4} />
      <Zone name="ml.timeline">
      <Micro>{kind === 'anomaly' ? T('UNUSUAL ROWS ALONG TIME') : T('GROUPS ALONG TIME')}</Micro>
      {as ? <RegimeStrip a={as} anomaly={kind === 'anomaly'} /> : <div style={{ height: 46 }} />}
      {kind === 'anomaly' && as ? <ScoreLine a={as} /> : null}
      </Zone>
      <Gap h={4} />
      <Zone name="ml.groups">
      <Micro>{T('THE GROUPS')}</Micro>
      <div className="ml-grid groups" style={{ gridTemplateColumns: outcome ? 'auto auto auto auto minmax(0,1fr)' : 'auto auto auto minmax(0,1fr)', columnGap: 14, rowGap: 4 }}>
        <div className="ml-micro" />
        <div className="ml-micro">{T('ROWS')}</div>
        <div className="ml-micro">{T('LASTS')}</div>
        {outcome ? <div className="ml-micro">{T('WHAT FOLLOWED')}</div> : null}
        <div className="ml-micro">{T('WHAT SETS IT APART')}</div>
        {(res.groups ?? []).map((go: any, i: number) => {
          const lab = Number(go.label)
          const col = kind === 'anomaly' ? (lab ? p.down : p.textDim) : groupColor(lab)
          const why = (go.defining ?? []).slice(0, 3).map((o: any) => `${o.feature} ${z(Number(o.z))}`).join('  ')
          return [
            <span key={i + 'a'} className="ml-t mono10 b" style={{ color: col }}>■ {groupName(lab, kind)}</span>,
            <span key={i + 'b'} className="ml-t mono10" style={{ color: p.text }}>{`${go.size ?? 0}  (${pct(jnum(go.share), 0)})`}</span>,
            <span key={i + 'c'} className="ml-t mono10" style={{ color: p.textDim }}>{T('≈ %1 rows', jnum(go.avg_stretch).toFixed(1))}</span>,
            outcome ? <span key={i + 'd'} className="ml-t mono10" style={{ color: p.text }}>{outcomeText(go.outcome)}</span> : null,
            <span key={i + 'e'} className="ml-t mono10" style={{ color: p.textDim }}>{why}</span>,
          ]
        })}
      </div>
      </Zone>
      <L f="sans11" c={p.textMute}>{T('LASTS: how many rows in a row the group holds on average. WHAT SETS IT APART: the features furthest from their usual level in this group, in standard deviations (σ).%1',
        outcome ? ' ' + T('WHAT FOLLOWED: the outcome\'s average after the group\'s rows, in the past; groups that differ here are worth a closer look, not a rule.') : '')}</L>
      {(res.k_scan ?? []).length ? (<>
        <Gap h={4} />
        <Zone name="ml.k-scan">
        <Micro>{T('HOW MANY GROUPS? SILHOUETTE FOR EACH k (HIGHER = BETTER SEPARATED)')}</Micro>
        <KScan scan={res.k_scan} chosen={Number(job.params?.n_clusters ?? 0)} />
        </Zone>
      </>) : null}
      {kind === 'anomaly' ? (<>
        <Gap h={4} />
        <Micro>{T('THE MOST UNUSUAL ROWS, AND WHY')}</Micro>
        {(res.anomalies ?? []).slice(0, 12).map((o: any, i: number) => (
          <L key={i} c={p.textDim}>{String(o.date ?? '').slice(0, 10) + '   ' + (o.why ?? []).map((x: any) => `${x.feature} ${gfmt(Number(x.value))} (${z(Number(x.z))})`).join('  ·  ')}</L>
        ))}
      </>) : null}
      <Gap h={4} />
      <Zone name="ml.map">
      <Micro>{T('MAP OF THE ROWS (FIRST TWO PRINCIPAL AXES)')}</Micro>
      {as ? <ScatterMap a={as} mode={kind === 'anomaly' ? 'anomaly' : 'groups'} /> : <div style={{ height: 280 }} />}
      </Zone>
    </>) : (<>
      {(res.components ?? []).length ? (() => {
        const comps = res.components as any[]
        const ex: [string, number][] = comps.map((c, i) => [`PC${i + 1}`, Number(c.explained)])
        const sum = ex.reduce((s, x) => s + x[1], 0)
        return (<>
          <L f="mono11" b c={p.accentText}>{T('%1 axes keep %2 of the information (variance) of %3 features.', comps.length, pct(sum), (res.features ?? []).length)}</L>
          <Zone name="ml.variance">
          <Micro>{T('SHARE OF THE VARIANCE PER AXIS')}</Micro>
          <ImportanceBars items={ex} />
          </Zone>
          <Micro>{T('WHAT EACH AXIS IS MADE OF (LOADINGS)')}</Micro>
          {comps.map((c, i) => <L key={i} c={p.textDim}>{`PC${i + 1}   ` + (c.top ?? []).map((t: any) => `${t.feature} ${Number(t.loading) >= 0 ? '+' : '−'}${Math.abs(Number(t.loading)).toFixed(2)}`).join('  ')}</L>)}
        </>)
      })() : null}
      <Gap h={4} />
      <Zone name="ml.map">
      <Micro>{job.algorithm === 'tsne' ? T('t-SNE MAP: NEARBY DOTS ARE SIMILAR ROWS (DISTANCES BETWEEN FAR GROUPS MEAN LITTLE)') : T('MAP OF THE ROWS (FIRST TWO AXES)')}</Micro>
      {as ? <ScatterMap a={as} mode="time" /> : <div style={{ height: 280 }} />}
      </Zone>
    </>)}
  </>)
}
/** QString::arg(double, 0, 'g', 5) */
function gfmt(v: number): string {
  if (!Number.isFinite(v)) return String(v)
  const s = Number(v.toPrecision(5))
  const e = s === 0 ? 0 : Math.floor(Math.log10(Math.abs(s)))
  if (e < -4 || e >= 5) {
    const [m, x] = v.toExponential(4).split('e')
    return `${m.replace(/\.?0+$/, '')}e${Number(x) < 0 ? '-' : '+'}${String(Math.abs(Number(x))).padStart(2, '0')}`
  }
  return String(s)
}

function Reinforcement({ r, algo }: { r: Run; algo: (id: string) => Algo | undefined }) {
  const p = pal()
  const chart = useChart(r)
  const job = r.job, res = r.result ?? {}, prm = job.params ?? {}
  const a = algo(job.algorithm)
  const lo = prm.positions === 'long_only'
  const head = <L c={p.textDim}>{T('%1 · trades %2 · %3 · costs %4 bp · %5 feature(s) · %6 episodes', a ? a.name : job.algorithm, job.target ?? '',
    lo ? T('long or flat') : T('long, short or flat'), jnum(prm.cost_bp).toFixed(1), (job.features ?? []).length, prm.episodes ?? 0)}</L>
  if (r.state !== 'done') return <>{head}<Pending r={r} /></>
  const trp = res.train_period ?? [], tep = res.test_period ?? []
  const d10 = (s: any) => String(s ?? '').slice(0, 10)
  const te = res.test ?? {}, tr = res.train ?? {}, b = res.benchmarks ?? {}, rnd = b.random ?? {}
  const beaten = jnum(rnd.beaten)
  const beatsHold = jnum(te.total_return) > jnum(b.buy_hold?.total_return)
  const verdict = beaten < 0.95 || !Number.isFinite(beaten)
    ? T('On the test period it beats %1 of %2 random agents that trade as often: within what luck gives (below 95%).', pct(beaten, 0), rnd.runs ?? 0)
    : !beatsHold ? T('On the test period it beats %1 of %2 random agents that trade as often, but not buy & hold: it mostly rode the trend.', pct(beaten, 0), rnd.runs ?? 0)
      : T('On the test period it beats %1 of %2 random agents that trade as often, and buy & hold: more than luck or the trend would usually give.', pct(beaten, 0), rnd.runs ?? 0)
  const rows: [string, any][] = [[T('Agent, test period'), te], [T('Buy & hold, test period'), b.buy_hold ?? {}], [T('Flat, test period'), b.flat ?? {}], [T('Agent, training period'), tr]]
  const lt = res.latest ?? {}
  const act = lt.action
  return (<>
    {head}
    <L c={p.textMute}>{T('Learned on %1 → %2, judged on %3 → %4 (never seen while learning) · simulation, no order sent · %5 s', d10(trp[0]), d10(trp[1]), d10(tep[0]), d10(tep[1]), jnum(res.seconds).toFixed(1))}</L>
    <L f="mono11" b c={beaten >= 0.95 && beatsHold ? p.up : p.warn}>{verdict}</L>
    <Zone name="ml.results" label={T('RETURN')}>
    <div className="ml-grid" style={{ gridTemplateColumns: 'minmax(0,1fr) repeat(6, auto)', columnGap: 12 }}>
      {['', T('RETURN'), T('PER YEAR'), 'SHARPE', T('MAX DRAWDOWN'), T('TRADES'), T('IN MARKET')].map((h, k) => <div key={'h' + k} className="ml-micro" style={{ textAlign: k ? 'right' : 'left' }}>{h}</div>)}
      {rows.map(([label, o], i) => {
        const main = i === 0
        const c = (v: string) => cell(v, main ? p.text : p.textDim, main)
        return [<div key={i + 'l'}>{cell(label, main ? p.text : p.textDim, false, true)}</div>,
          <div key={i + 'a'} style={{ textAlign: 'right' }}>{c(ret(jnum(o.total_return)))}</div>,
          <div key={i + 'b'} style={{ textAlign: 'right' }}>{c(typeof o.annual_return === 'number' ? pct(o.annual_return) : '—')}</div>,
          <div key={i + 'c'} style={{ textAlign: 'right' }}>{c(typeof o.sharpe === 'number' ? o.sharpe.toFixed(2) : '—')}</div>,
          <div key={i + 'd'} style={{ textAlign: 'right' }}>{c(pct(jnum(o.max_drawdown)))}</div>,
          <div key={i + 'e'} style={{ textAlign: 'right' }}>{c(String(o.trades ?? 0))}</div>,
          <div key={i + 'f'} style={{ textAlign: 'right' }}>{c(pct(jnum(o.exposure), 0))}</div>]
      })}
      <div>{cell(T('Random agents, test period'), p.textDim, false, true)}</div>
      <div style={{ gridColumn: '2 / span 6' }}><span className="ml-t mono10" style={{ color: p.textDim }}>{T('mean %1 · 5–95%: %2 to %3', pct(jnum(rnd.mean)), pct(jnum(rnd.p05)), pct(jnum(rnd.p95)))}</span></div>
    </div>
    </Zone>
    <L f="sans11" c={p.textMute}>{T('A training result far above the test result means the agent learned the past by heart. Costs are paid on every position change; no slippage, no financing, no gaps: real trading would do worse.')}</L>
    {Object.keys(lt).length ? (<>
      <L f="mono11" b c={p.accentText}>{T('Its choice on the latest row (%1): %2', d10(lt.date), act === 'long' ? T('LONG') : act === 'short' ? T('SHORT') : T('FLAT'))}</L>
      <L f="sans10" c={p.textMute}>{T("A simulated agent's output, not advice: check the test period above first.")}</L>
    </>) : null}
    <Gap h={4} />
    <Zone name="ml.equity">
    <Micro>{T('TEST PERIOD: SIMULATED EQUITY')}</Micro>
    {chart?.equity ? <EquityChart e={chart.equity} /> : <div style={{ height: 200 }} />}
    </Zone>
    <Gap h={4} />
    <Zone name="ml.episodes">
    <Micro>{T('LEARNING: RESULT PER EPISODE')}</Micro>
    <RlCurve history={res.history ?? []} />
    </Zone>
  </>)
}

function SelfSupervised({ r, algo }: { r: Run; algo: (id: string) => Algo | undefined }) {
  const p = pal()
  const chart = useChart(r)
  const job = r.job, res = r.result ?? {}, prm = job.params ?? {}
  const a = algo(job.algorithm)
  const head = <L c={p.textDim}>{T('%1 · %2 feature(s) · windows of %3 rows · embedding of %4 · %5 epochs', a ? a.name : job.algorithm, (job.features ?? []).length, prm.window ?? 0, prm.embedding ?? 0, prm.epochs ?? 0)}</L>
  if (r.state !== 'done') return <>{head}<Pending r={r} /></>
  const per = res.period ?? [], pre = res.pretrain_period ?? []
  const pr = res.probe ?? {}
  const cls = pr.task === 'classification'
  const un = res.unusual ?? []
  return (<>
    {head}
    <L c={p.textMute}>{T('%1 windows (%2 → %3); learned on the windows up to %4 only, no target used · %5 s', res.windows ?? 0, String(per[0] ?? '').slice(0, 10), String(per[1] ?? '').slice(0, 10), String(pre[1] ?? '').slice(0, 10), jnum(res.seconds).toFixed(1))}</L>
    <Gap h={4} />
    <Zone name="ml.loss">
    <Micro>{T('LEARNING: PRETEXT LOSS PER EPOCH (LOWER = BETTER)')}</Micro>
    <LossChart history={res.history ?? []} />
    </Zone>
    {Object.keys(pr).length ? (<>
      <Gap h={4} />
      <Zone name="ml.probe">
      <Micro>{T('PROBE: %1 OF %2 OVER %3 ROW(S), LINEAR MODEL, %4 LATER WINDOWS', transformLabel(pr.transform ?? '').toUpperCase(), String(pr.target ?? '').toUpperCase(), pr.horizon ?? 0, pr.test_windows ?? 0)}</Micro>
      <Grid heads={cls ? ['', T('BALANCED ACC.'), 'ROC AUC'] : ['', T('MEAN ABS. ERROR'), T('RIGHT DIRECTION')]} rows={([
        [T('On what it learned (embeddings)'), 'embeddings'], [T('On the raw features of the last row'), 'raw_now'],
        [T('On the raw window (every row of it)'), 'raw_window'], [T('No skill'), 'no_skill']] as [string, string][]).map(([label, k], i) => {
        const o = pr[k] ?? {}
        const v1 = cls ? pct(jnum(o.balanced_accuracy)) : fixed(jnum(o.mae))
        const v2 = cls ? (o.roc_auc != null ? pct(jnum(o.roc_auc)) : '—') : (o.direction_accuracy != null ? pct(jnum(o.direction_accuracy)) : '—')
        return { cells: [cell(label, i === 0 ? p.text : p.textDim, false, true), cell(v1, i === 0 ? p.text : p.textDim, i === 0), cell(v2, p.textDim)] }
      })} />
      </Zone>
      <L f="sans11" c={p.textMute}>{T('What it learned is useful for this target when the first row beats the raw features; all of them must beat "no skill" to mean anything.')}</L>
      <Trading trd={pr.trading} />
    </>) : null}
    {un.length ? (<>
      <Gap h={4} />
      <Micro>{T('WINDOWS IT FOUND HARDEST TO REBUILD OR PREDICT (TYPICAL ERROR %1)', jnum(res.error_median).toFixed(3))}</Micro>
      <L c={p.textDim}>{un.slice(0, 12).map((x: any) => String(x.date ?? '').slice(0, 10) + '  ' + Number(x.error ?? 0).toFixed(2)).join('   ·   ')}</L>
    </>) : null}
    <Gap h={4} />
    <Zone name="ml.map">
    <Micro>{T('MAP OF THE EMBEDDINGS (FIRST TWO AXES)')}</Micro>
    {chart?.assign ? <ScatterMap a={chart.assign} mode="time" /> : <div style={{ height: 280 }} />}
    </Zone>
    <L f="sans11" c={p.textMute}>{T('Every window\'s embedding is in assignments.csv (emb_0, emb_1…), the encoder in encoder.pt: FOLDER, top right.')}</L>
  </>)
}

/** One run's result (its name first). */
export function RunView({ r, algo }: { r: Run; algo: (id: string) => Algo | undefined }) {
  const p = pal()
  const fam = r.job.family
  return (<>
    <L f="mono12" b c={p.text}>{r.name}</L>
    {fam === 'unsupervised' ? <Unsupervised r={r} algo={algo} />
      : fam === 'self_supervised' ? <SelfSupervised r={r} algo={algo} />
        : fam === 'reinforcement' ? <Reinforcement r={r} algo={algo} />
          : <Supervised r={r} algo={algo} />}
  </>)
}
