// AI › LLM › Local models (the Qt app's pages/ai/AiModelsPage): search the Hugging Face Hub for local models (GGUF by
// default), read a model's licence and files, download the files (resumable, checked against the Hub's SHA-256), manage
// the models on disk. Test hooks: DW_AI_SEARCH=<query>, DW_AI_OPEN=<owner/repo>, DW_AI_DOWNLOAD=<file> (with DW_AI_OPEN).
// Phones (< 920 px wide, or short): one column — search and results, the model's files, then downloads and installed
// models — at fixed heights, the page scrolling; the sort choice in a select.
import { useEffect, useRef, useState } from 'react'
import { openPath, openWebLink } from '../../../core/ipc'
import { hook, useEvent } from '../../../core/page'
import { mobileOs } from '../../../core/touch'
import { locale } from '../../../core/i18n'
import { Panel, PillBar, Tip } from '../../../kit'
import * as ai from '../../../api/ai'
import { bytes, count, tr, trn, useSize, compactWidth } from '../common'

// iOS and Android do not let an app start the model runner (deepwater-llm): nothing could load what would be downloaded
// there (the Qt app's AiModelsPage on iOS: no DOWNLOAD button, a warning instead)
const android = typeof navigator !== 'undefined' && /Android/.test(navigator.userAgent)
// (an iPad's webview says "Macintosh": mobileOs knows it by its touch points)
const noRunner = android || mobileOs()

export function Confirm({ title, text, onYes, onNo }: { title: string; text: string; onYes: () => void; onNo: () => void }) {
  return (
    <div className="dw-modal-back" onMouseDown={onNo}>
      <div className="dw-modal" onMouseDown={(e) => e.stopPropagation()}>
        <h2>{title}</h2>
        <p className="ai-text12" style={{ color: 'var(--text)' }}>{text}</p>
        <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 16 }}>
          <button className="dw-btn" onClick={onNo}>{tr('Cancel')}</button>
          <button className="dw-btn primary" onClick={onYes}>{tr('Yes')}</button>
        </div>
      </div>
    </div>
  )
}

function dlState(d: ai.Download): string {
  switch (d.state) {
    case 'Queued': return tr('QUEUED')
    case 'Running': {
      let s = tr('%1 / %2 · %3/s', bytes(d.received), bytes(d.total), bytes(d.bytesPerSec))
      if (d.bytesPerSec > 0 && d.total > d.received) s += ' · ' + tr('%1 min left', Math.max(1, Math.floor((d.total - d.received) / d.bytesPerSec / 60)))
      return s
    }
    case 'Paused': return tr('PAUSED at %1 / %2', bytes(d.received), bytes(d.total))
    case 'Verifying': return tr('CHECKING SHA-256…')
    case 'Failed': return tr('FAILED: %1', d.error)
  }
}

// the model file's folder (SHOW); a Windows path ('C:\…\models\owner/repo\file.gguf': the repo id keeps its '/') with backslashes only
function folderOf(path: string) {
  const dir = path.replace(/[\\/][^\\/]*$/, '')
  return dir.includes('\\') ? dir.replace(/\//g, '\\') : dir
}
export default function LocalModels({ shown }: { shown: boolean }) {
  const [root, W, H] = useSize<HTMLDivElement>()
  const phone = compactWidth(W, 920) || (H > 0 && H < 420)
  const [query, setQuery] = useState(() => hook('DW_AI_SEARCH') ?? '')
  const [gguf, setGguf] = useState(0)
  const [sort, setSort] = useState(0)
  const [status, setStatus] = useState('')
  const [models, setModels] = useState<ai.HubModel[]>([])
  const [openRepo, setOpenRepo] = useState(() => hook('DW_AI_OPEN') ?? '')
  const [detail, setDetail] = useState<ai.ModelDetails | null>(null)
  const [hub, setHub] = useState<ai.HubState | null>(null)
  const [token, setToken] = useState('')
  const [ask, setAsk] = useState<{ title: string; text: string; yes: () => void } | null>(null)
  const [warn, setWarn] = useState<{ title: string; text: string } | null>(null)
  const seq = useRef(0)
  const hookUsed = useRef(false)
  const leftRef = useRef<HTMLDivElement>(null)
  const [shortLeft, setShortLeft] = useState(false)

  const refreshHub = () => ai.hubState().then(setHub).catch(() => {})
  useEffect(() => { if (shown) refreshHub() }, [shown])
  useEvent<{ kind: string }>('ai', (e) => {
    if (e.kind === 'downloads' || e.kind === 'installed' || e.kind === 'token') refreshHub()
    if (e.kind === 'installed' && openRepo) open(openRepo)
  })
  // search: debounced 400 ms on typing, at once on a choice
  const run = () => {
    const n = ++seq.current
    setStatus(tr('Searching…'))
    ai.hubSearch(query, gguf === 0, sort === 1 ? 'likes' : sort === 2 ? 'updated' : 'downloads').then((r) => {
      if (n !== seq.current) return
      if (r.error) { setStatus(tr('Hub unreachable: %1', r.error)); return }
      setStatus(r.models.length ? tr('%1 models (first 50)', r.models.length) : tr('No model found.'))
      setModels(r.models)
    }).catch((e) => { if (n === seq.current) setStatus(tr('Hub unreachable: %1', String(e?.message ?? e))) })
  }
  useEffect(() => { const h = setTimeout(run, 400); return () => clearTimeout(h) }, [query])
  useEffect(run, [gguf, sort])
  const open = (repo: string) => {
    setOpenRepo(repo)
    setDetail(null)
    ai.hubDetails(repo).then((d) => {
      setOpenRepo((cur) => { if (cur === repo) setDetail(d); return cur })
      // hook: start downloading that file once its details arrive
      const want = hook('DW_AI_DOWNLOAD')
      if (want && !hookUsed.current && !noRunner) {
        const f = d.files.find((x) => x.path === want)
        if (f) { hookUsed.current = true; ai.hubDownload(d.model.id, f, d.model.license).then(setHub) }
      }
    }).catch(() => {})
  }
  useEffect(() => { if (openRepo) open(openRepo) }, [])
  useEffect(() => {
    const el = leftRef.current
    if (!el) return
    const ro = new ResizeObserver(() => setShortLeft(el.clientHeight < 560))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  const installed = hub?.installed ?? []
  const isInstalled = (repo: string, f: string) => installed.some((m) => m.repo === repo && m.file === f)
  const used = installed.reduce((s, m) => s + m.size, 0)
  const disk = trn('%n model(s)', installed.length) + ' · ' + tr('%1 on disk · %2 free', bytes(used), bytes(hub?.free ?? 0))
  const hasToken = !!hub?.token
  const saveToken = () => { ai.hubSetToken(token).then(() => { setToken(''); refreshHub() }) }
  const note = tr('GGUF files run with llama.cpp-based apps (LM Studio, Ollama, llama.cpp). Q4_K_M is a good size / quality trade-off; a model needs about its file size in free memory to run.')
  const sorts = [tr('MOST DOWNLOADED'), tr('MOST LIKED'), tr('RECENTLY UPDATED')]

  const downloadFile = (repo: string, f: ai.HubFile, lic: string) => {
    if (hub && f.size > hub.free) { setWarn({ title: tr('Not enough space'), text: tr('%1 needs %2 and only %3 is free.', f.path, bytes(f.size), bytes(hub.free)) }); return }
    ai.hubDownload(repo, f, lic).then(setHub)
  }

  const d = detail
  const detailBody = !openRepo ? (
    <div className="ai-text12" style={{ color: 'var(--text-mute)' }}>{tr('Pick a model in the list to see its licence and files.')}</div>
  ) : !d ? (
    <div className="ai-mono10" style={{ fontSize: 11, color: 'var(--text-mute)' }}>{tr('Loading…')}</div>
  ) : d.error && !d.files.length ? (
    <div className="ai-text12 ai-down">{tr('Could not read this model: %1', d.error)}</div>
  ) : (
    <>
      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
        <span style={{ font: '500 11px var(--mono)', color: 'var(--text-dim)', flex: phone ? 1 : undefined, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{d.model.id}</span>
        <span className="ai-stretch" />
        <button className="ai-btn" onClick={() => openWebLink('https://huggingface.co/' + d.model.id)}>{tr('OPEN ON HUGGING FACE')}</button>
      </div>
      <div className="ai-text12" style={{ color: 'var(--text)', whiteSpace: 'pre-wrap' }}>
        {[tr('Licence: %1', d.model.license || tr('not stated')), ...(d.model.pipeline ? [d.model.pipeline] : []), tr('%1 downloads', count(d.model.downloads)),
          ...(d.model.lastModified ? [tr('updated %1', new Date(d.model.lastModified).toLocaleDateString(locale()))] : [])].join('  ·  ')}
      </div>
      {d.model.gated ? <div className="ai-text12 ai-warn">{tr('Gated model: accept its terms on huggingface.co with your account, then save your token above.')}</div> : null}
      <div className="ai-note">{tr('Read the licence before use: some models forbid commercial use or require attribution.')}</div>
      {(noRunner || hub?.noRunner) ? <div className="ai-text12 ai-warn">{android
        ? tr('Local models run on the Mac and on Windows: Android does not let Deepwater start the program that runs them, so they are not downloaded on this device.')
        : tr('Local models run on the Mac and on Windows: iOS does not let Deepwater start the program that runs them, so they are not downloaded on this device.')}</div> : null}
      {(() => {
        const files = d.files.filter((f) => f.gguf || gguf !== 0 || f.size >= 1_000_000) // GGUF view: skip README, config…
        if (!files.length) return <div className="ai-text12" style={{ color: 'var(--text-mute)' }}>{tr('No GGUF file in this repository: switch to ALL FORMATS to see every file.')}</div>
        return files.map((f) => (
          <div key={f.path} className="lm-file">
            <Tip text={f.sha256 ? `${f.path}\nSHA-256 ${f.sha256}` : f.path}><span className="f">{f.path}</span></Tip>
            {f.quant ? <span className="q">{f.quant}</span> : null}
            <span className="s">{bytes(f.size)}</span>
            {isInstalled(d.model.id, f.path) ? <span className="ok">{tr('✓ INSTALLED')}</span>
              : (noRunner || hub?.noRunner) ? null : <button className="ai-btn primary" onClick={() => downloadFile(d.model.id, f, d.model.license)}>{tr('DOWNLOAD')}</button>}
          </div>
        ))
      })()}
    </>
  )

  const dls = hub?.downloads ?? []
  const localBody = (
    <>
      {dls.map((x) => {
        const frac = x.total > 0 ? Math.max(0, Math.min(1, x.received / x.total)) : 0
        return (
          <div key={x.key} className="lm-dl">
            <span style={{ font: '500 11px var(--mono)', color: 'var(--text)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{x.file}</span>
            <div style={{ gridRow: '1 / 3', gridColumn: 2, display: 'flex', gap: 6, alignItems: 'center' }}>
              {x.state === 'Running' || x.state === 'Queued' ? <button className="ai-btn" onClick={() => ai.hubPause(x.key).then(setHub)}>{tr('PAUSE')}</button> : null}
              {x.state === 'Paused' || x.state === 'Failed' ? <button className="ai-btn primary" onClick={() => ai.hubResume(x.key).then(setHub)}>{tr('RESUME')}</button> : null}
              <button className="ai-btn" onClick={() => ai.hubCancel(x.key).then(setHub)}>{tr('CANCEL')}</button>
            </div>
            <span className="ai-mono10" style={{ color: x.state === 'Failed' ? 'var(--down)' : undefined }}>{dlState(x)}</span>
            <div className="bar"><i style={{ width: `${frac * 100}%` }} /></div>
          </div>
        )
      })}
      {installed.map((m) => (
        <div key={m.repo + '/' + m.file} className="lm-file">
          <div style={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column', gap: 2 }}>
            <span className="f">{m.file}</span>
            <Tip text={m.path}><span className="ai-mono10" style={{ color: 'var(--text-mute)', whiteSpace: phone ? 'pre-wrap' : 'pre', overflow: 'hidden', textOverflow: 'ellipsis' }}>
              {[m.repo, bytes(m.size), ...(m.license ? [m.license] : []), m.verified ? tr('SHA-256 verified') : tr('no checksum published')].join('  ·  ')}</span></Tip>
          </div>
          {noRunner ? null : <button className="ai-btn" onClick={() => openPath(folderOf(m.path))}>{tr('SHOW')}</button>}
          <button className="ai-btn" onClick={() => setAsk({ title: tr('Delete model'), text: tr('Delete %1 (%2) from this computer?', m.file, bytes(m.size)), yes: () => ai.hubRemove(m.repo, m.file).then(setHub) })}>{tr('DELETE')}</button>
        </div>
      ))}
      {!dls.length && !installed.length ? <div className="ai-text12" style={{ color: 'var(--text-mute)' }}>{tr('No model on this computer yet. Downloads resume where they stopped, even after a restart of the download.')}</div> : null}
    </>
  )

  const tokenField = (
    <input className="ai-edit" type="password" value={token} onChange={(e) => setToken(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') saveToken() }}
      placeholder={hasToken ? tr('Token saved (hidden) — type a new one, or save empty to remove') : tr('Optional: Hugging Face access token, needed only for gated models')}
      style={{ maxWidth: 420, flex: 1, minHeight: phone ? 34 : undefined }} />
  )
  const tokenState = <span className="ai-mono10" style={{ color: 'var(--text-mute)', flex: phone ? undefined : 1 }}>{hasToken ? tr('● TOKEN SAVED · sent to huggingface.co only') : tr('Public models download without a token.')}</span>
  // no folder opens on a phone or tablet (no file manager the app can show it in)
  const folder = noRunner ? null : <button className="ai-btn" style={{ minHeight: phone ? 34 : undefined }} onClick={() => hub && openPath(hub.dir)}>{tr('OPEN FOLDER')}</button>
  const diskEl = <Tip text={hub?.dir ?? ''}><span className="ai-mono10">{disk}</span></Tip>

  return (
    <div ref={root} className="ai-root" style={phone ? { overflowY: 'auto' } : undefined}>
      <div className="ai-head">
        <span className="ai-title">{tr('LOCAL MODELS')}</span>
        <span className="ai-sub">{tr('from the Hugging Face Hub')}</span>
        <span className="ai-stretch" />
        {!phone ? <>{diskEl}{folder}</> : null}
      </div>
      {phone ? <div className="ai-head">{diskEl}<span className="ai-stretch" />{folder}</div> : null}
      <div className="ai-head" style={{ gap: 8 }}>
        <span className="ai-micro">{tr('TOKEN')}</span>
        {tokenField}
        <button className="ai-btn" style={{ minHeight: phone ? 34 : undefined }} onClick={saveToken}>{tr('SAVE TOKEN')}</button>
        {!phone ? tokenState : null}
      </div>
      {phone ? tokenState : null}
      <div className="lm-body" style={phone ? { flexDirection: 'column', flex: 'none' } : undefined}>
        <div ref={leftRef} className="lm-left" style={phone ? { height: 600, flex: 'none' } : { display: 'flex' }}>
          <Panel title={tr('Search the Hub')} style={{ flex: 1, height: '100%' }}>
            <div style={{ display: 'flex', gap: 8, flexDirection: phone ? 'column' : 'row', alignItems: phone ? 'flex-start' : 'center' }}>
              <input className="ai-edit" style={{ flex: 1, alignSelf: 'stretch', minHeight: phone ? 34 : undefined }} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={tr('Model name: qwen, llama, mistral, phi…')} autoFocus />
              <PillBar items={[tr('GGUF ONLY'), tr('ALL FORMATS')]} current={gguf} onChange={setGguf} />
            </div>
            {phone ? <select className="ai-edit" style={{ minHeight: 34 }} value={sort} onChange={(e) => setSort(Number(e.target.value))}>{sorts.map((s, i) => <option key={i} value={i}>{s}</option>)}</select>
              : <PillBar items={sorts} current={sort} onChange={setSort} variant="underline" />}
            <span className="ai-mono10" style={{ color: 'var(--text-mute)' }}>{status}</span>
            <div className="lm-results">
              {models.map((m) => {
                const slash = m.id.indexOf('/')
                const owner = slash > 0 ? m.id.slice(0, slash) : '', name = slash > 0 ? m.id.slice(slash + 1) : m.id
                return (
                  <div key={m.id} className={'lm-row' + (m.id === openRepo ? ' sel' : '')} onClick={() => open(m.id)}>
                    <div className="n">{name}</div>
                    <div className="m">{[owner, ...(m.license ? [m.license] : []), ...(m.pipeline ? [m.pipeline] : [])].join('  ·  ')}</div>
                    <div className="c">{`↓ ${count(m.downloads)}  ♥ ${count(m.likes)}`}</div>
                    {m.gated ? <div className="g">{tr('GATED')}</div> : null}
                  </div>
                )
              })}
            </div>
            {shortLeft ? <Tip text={note}><div className="ai-note" style={{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{note}</div></Tip> : <div className="ai-note">{note}</div>}
          </Panel>
        </div>
        <div className="lm-right" style={phone ? { flex: 'none' } : undefined}>
          <Panel title={openRepo ? openRepo.split('/').slice(1).join('/') : tr('Model')} style={phone ? { height: 440, flex: 'none' } : { flex: 3 }}>
            <div className="ai-scroll lm-col" style={{ flex: 1 }}>{detailBody}</div>
          </Panel>
          <Panel title={tr('Downloads & installed models')} style={phone ? { height: 320, flex: 'none' } : { flex: 2 }}>
            <div className="ai-scroll lm-col" style={{ flex: 1 }}>{localBody}</div>
          </Panel>
        </div>
      </div>
      {ask ? <Confirm title={ask.title} text={ask.text} onNo={() => setAsk(null)} onYes={() => { ask.yes(); setAsk(null) }} /> : null}
      {warn ? <Confirm title={warn.title} text={warn.text} onNo={() => setWarn(null)} onYes={() => setWarn(null)} /> : null}
    </div>
  )
}
