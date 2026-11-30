// AI › LLM (the Qt app's pages/ai/LlmPage): a bar LOCAL MODELS | INTEGRATION above the part it shows. A part is created on
// first view and kept; the choice is saved (settings ai.llm.part). Test hook DW_AI_LLM_PART=<0|1>.
import { useState } from 'react'
import '../ai.css'
import { hook } from '../../../core/page'
import { get, set } from '../../../core/settings'
import { PillBar } from '../../../kit'
import { tr } from '../common'
import LocalModels from './LocalModels'
import Integration from './Integration'

export default function LlmPage() {
  const [part, setPart] = useState(() => {
    const h = hook('DW_AI_LLM_PART')
    return Math.max(0, Math.min(1, h != null ? Number(h) || 0 : get<number>('ai.llm.part', 0)))
  })
  const [seen, setSeen] = useState<boolean[]>(() => [part === 0, part === 1])
  const pick = (i: number) => { set('ai.llm.part', i); setPart(i); setSeen((s) => s.map((v, k) => v || k === i)) }
  return (
    <div className="ai-page">
      <div className="ai-bar"><PillBar items={[tr('LOCAL MODELS'), tr('INTEGRATION')]} current={part} onChange={pick} variant="underline" px={12} /></div>
      <div className="ai-part">
        {seen[0] ? <div style={{ display: part === 0 ? 'contents' : 'none' }}><LocalModels shown={part === 0} /></div> : null}
        {seen[1] ? <div style={{ display: part === 1 ? 'contents' : 'none' }}><Integration shown={part === 1} /></div> : null}
      </div>
    </div>
  )
}
