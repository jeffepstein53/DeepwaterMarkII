// Writes i18n/fr.json: { context: { english: french } }, read by the interface (ui/core/i18n.ts) and Rust (dw-core::i18n).
// Since the Qt app was removed (2026-11-29), i18n/fr.json itself is the source (its contexts are the Qt app's, so the
// French of identical texts still applies): add new French to i18n/fr-tauri.json (same shape; it wins) and run
// node scripts/i18n.mjs, which merges it in and keeps one message per line; node scripts/i18n-check.mjs lists the texts
// without French. While a ../translations folder of Qt Linguist files (*_fr.ts) exists, they are read first, as before.
import { readFileSync, readdirSync, writeFileSync, existsSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const dir = join(here, '..', '..', 'translations')
const out = {}
const plain = {}   // context → sources that have a plain (not disambiguated) message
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
        // a disambiguated message (Qt's <comment>, the third argument of translate()) gets its own key
        // "source\u0004comment" (Qt's own separator); the plain key keeps the plain message's translation and takes
        // a disambiguated one only when the context has no plain message of that source
        const cm = /<comment>([\s\S]*?)<\/comment>/.exec(m[1])
        if (!t) continue
        const s = unescape(src[1])
        if (cm) { map[s + '\u0004' + unescape(cm[1])] = t; if (!plain[name]?.[s]) map[s] = t }
        else { map[s] = t; (plain[name] ??= {})[s] = t }
        // a plural ("%n source(s)"): the key keeps the plural form, "source\u0005one" the singular (French: n <= 1),
        // read by tn() / trn() (ui/core/i18n.ts, dw-core i18n.rs)
        if (num.length > 1 && !cm && num[0][1]) map[s + '\u0005one'] = unescape(num[0][1])
      }
    }
  }
} else {
  // the Qt app is gone (2026-11-29): i18n/fr.json is the source; its French stays, fr-tauri.json is merged again below
  const cur = join(here, '..', 'i18n', 'fr.json')
  if (existsSync(cur)) for (const [c, m] of Object.entries(JSON.parse(readFileSync(cur, 'utf8')))) out[c] = { ...m }
}
// a plain message whose source also has a disambiguated twin is also kept under "source\u0004" (charts' tr/trc)
for (const [name, map] of Object.entries(out))
  for (const k of Object.keys(map)) {
    const i = k.indexOf('\u0004')
    if (i > 0 && plain[name]?.[k.slice(0, i)] != null) map[k.slice(0, i) + '\u0004'] = plain[name][k.slice(0, i)]
  }
// the French of texts only the Tauri app has (same shape; an entry there wins over the Qt one)
const extra = join(here, '..', 'i18n', 'fr-tauri.json')
if (existsSync(extra))
  for (const [c, m] of Object.entries(JSON.parse(readFileSync(extra, 'utf8')))) Object.assign((out[c] ??= {}), m)
// one message a line: several people add texts at once, a merge then touches only their lines
const lines = Object.keys(out).sort().map((c) => `${JSON.stringify(c)}: {\n` +
  Object.entries(out[c]).map(([en, fr]) => `  ${JSON.stringify(en)}: ${JSON.stringify(fr)}`).join(',\n') + '\n}')
writeFileSync(join(here, '..', 'i18n', 'fr.json'), `{\n${lines.join(',\n')}\n}\n`)
console.log(`i18n/fr.json: ${Object.keys(out).length} contexts, ${Object.values(out).reduce((a, m) => a + Object.keys(m).length, 0)} messages`)
