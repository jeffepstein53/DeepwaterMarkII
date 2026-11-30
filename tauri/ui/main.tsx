import { createRoot } from 'react-dom/client'
import './styles/base.css'
import './kit/kit.css'
import './shell/shell.css'
import { loadSettings, set } from './core/settings'
import { loadHooks } from './core/page'
import { applyTheme, setTheme } from './core/theme'
import { loadLang } from './core/i18n'
import './pages'
import { App } from './App'

async function start() {
  await loadSettings()
  await loadHooks()
  // tests: ?lang=fr&theme=glacier (saved, as from the Options dialog; the screenshot tool runs in a test profile)
  const q = new URLSearchParams(location.search)
  if (q.get('lang') === 'fr' || q.get('lang') === 'en') set('ui.language', q.get('lang'))
  if (q.get('theme')) setTheme(q.get('theme')!)
  applyTheme()
  await Promise.all([document.fonts.ready, loadLang()])
  createRoot(document.getElementById('root')!).render(<App />)
}
start()
