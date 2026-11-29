// Converts the Qt Linguist files (../translations/*_fr.ts) into i18n/fr.json: { context: { english: french } }.
// The interface (ui/core/i18n.ts) and Rust (dw-core::i18n) read that file. Run: node scripts/i18n.mjs
// Once Qt is gone, i18n/fr.json is the source and translations/ can be removed.
import { readFileSync, readdirSync, writeFileSync, existsSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const dir = join(here, '..', '..', 'translations')
const out = {}
const plain = {}   // context → plain (uncommented) messages
const unescape = (s) => s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&apos;/g, "'")
  .replace(/&#x([0-9a-fA-F]+);/g, (_, h) => String.fromCodePoint(parseInt(h, 16)))
  .replace(/&#(\d+);/g, (_, d) => String.fromCodePoint(+d)).replace(/&amp;/g, '&')
if (existsSync(dir)) {
  for (const f of readdirSync(dir).filter((f) => f.endsWith('_fr.ts')).sort()) {
    const xml = readFileSync(join(dir, f), 'utf8')
    for (const ctx of xml.matchAll(/<context>\s*<name>([\s\S]*?)<\/name>([\s\S]*?)<\/context>/g)) {
      const name = unescape(ctx[1].trim())
      const map = (out[name] ??= {})
      for (const m of ctx[2].matchAll(/<message[^>]*>([\s\S]*?)<\/message>/g)) {
        const src = /<source>([\s\S]*?)<\/source>/.exec(m[1])
        const tr = /<translation(?:\s+type="([^"]*)")?\s*>([\s\S]*?)<\/translation>/.exec(m[1])
        if (!src || !tr || tr[1] === 'obsolete' || tr[1] === 'vanished') continue
        let t = tr[2]
        const num = [...t.matchAll(/<numerusform>([\s\S]*?)<\/numerusform>/g)]
        if (num.length) t = num[num.length - 1][1]
        t = unescape(t)
        if (!t) continue
        map[unescape(src[1])] = t
        // Qt's disambiguation (<comment>): also under "source\u0004comment", and a plain message also under "source\u0004"
        // (filled in below only where the source has a commented twin), so a page can tell "Market" from "Market" as an
        // order type; the plain keys stay as they were (last one wins)
        const cm = /<comment>([\s\S]*?)<\/comment>/.exec(m[1])
        if (cm) map[unescape(src[1]) + '\u0004' + unescape(cm[1])] = t
        else (plain[name] ??= {})[unescape(src[1])] = t
      }
    }
  }
}
for (const [name, map] of Object.entries(out))
  for (const k of Object.keys(map)) {
    const i = k.indexOf('\u0004')
    if (i > 0 && plain[name]?.[k.slice(0, i)] != null) map[k.slice(0, i) + '\u0004'] = plain[name][k.slice(0, i)]
  }
writeFileSync(join(here, '..', 'i18n', 'fr.json'), JSON.stringify(out, null, 0) + '\n')
console.log(`i18n/fr.json: ${Object.keys(out).length} contexts, ${Object.values(out).reduce((a, m) => a + Object.keys(m).length, 0)} messages`)
