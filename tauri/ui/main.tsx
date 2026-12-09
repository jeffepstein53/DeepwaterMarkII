import { startupMark, reportFirstPaint } from './shell/startup'
import { createRoot } from 'react-dom/client'
import './styles/base.css'
import './kit/kit.css'
import './shell/shell.css'
import { loadSettings, set } from './core/settings'
import { loadHooks } from './core/page'
import { applyTheme, setTheme } from './core/theme'
import { loadLang } from './core/i18n'
import { preloadPage } from './shell/registry'
import './pages'
import './widgets'
import { App, initialPage } from './App'
import { syncCustomTabs } from './shell/customtabs'

// the launch splash (index.html) ends by itself in 1.45 s (CSS); taken out of the page once it has
setTimeout(() => document.getElementById('dw-splash')?.remove(), 1500)

async function start() {
  startupMark('modules')
  // the page hooks and the settings at once (two independent calls); the first page's code as soon as the settings
  // say which page it is, so it mounts in the first render (a lazy page would suspend: React 19 holds the revealed
  // content up to 300 ms)
  const hooks = loadHooks().then(() => startupMark('hooks'))
  await loadSettings()
  startupMark('settings')
  // tests: ?lang=fr&theme=glacier (saved, as from the Options dialog; the screenshot tool runs in a test profile)
  const q = new URLSearchParams(location.search)
  if (q.get('lang') === 'fr' || q.get('lang') === 'en') set('ui.language', q.get('lang'))
  if (q.get('theme')) setTheme(q.get('theme')!)
  syncCustomTabs()   // the user's custom tabs, before the first page is picked (one may be it)
  const page = preloadPage(initialPage()).then(() => startupMark('page code'))
  applyTheme()
  await Promise.all([hooks, page, document.fonts.ready, loadLang()])
  startupMark('fonts')
  createRoot(document.getElementById('root')!).render(<App />)
  startupMark('render')
  reportFirstPaint()
}
start()
