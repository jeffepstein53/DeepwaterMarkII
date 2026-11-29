// Module hooks (synchronous, module.registerHooks) for the interface's unit tests (node --test, no test framework): TypeScript files of tauri/ui are
// transpiled with the project's own typescript package, extensionless relative imports find their .ts file, and the
// modules that need a browser (the Charts tab's style.ts: the theme, the DOM) are replaced by stubs.
import { createRequire } from 'node:module'
import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath, pathToFileURL } from 'node:url'
import path from 'node:path'

const here = path.dirname(fileURLToPath(import.meta.url))
const tauri = path.resolve(here, '../../../../..')
const ts = createRequire(path.join(tauri, 'package.json'))('typescript')

const STUBS = {
  [path.join(tauri, 'ui/pages/charts/style.ts')]:
    'export const v = () => ({}); export const withAlpha = (c) => c; export const revision = () => 0; export const SANS = "sans-serif";',
}

export function resolve(specifier, context, next) {
  if ((specifier.startsWith('./') || specifier.startsWith('../')) && context.parentURL?.endsWith('.ts') && !path.extname(specifier)) {
    const p = path.resolve(path.dirname(fileURLToPath(context.parentURL)), specifier)
    for (const f of [p + '.ts', p + '.tsx', path.join(p, 'index.ts')]) if (existsSync(f) || STUBS[f]) return { url: pathToFileURL(f).href, shortCircuit: true }
  }
  return next(specifier, context)
}

export function load(url, context, next) {
  if (url.startsWith('file:') && (url.endsWith('.ts') || url.endsWith('.tsx'))) {
    const file = fileURLToPath(url)
    const source = STUBS[file] ?? ts.transpileModule(readFileSync(file, 'utf8'), {
      compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX, verbatimModuleSyntax: false },
      fileName: file,
    }).outputText
    return { format: 'module', source, shortCircuit: true }
  }
  return next(url, context)
}
