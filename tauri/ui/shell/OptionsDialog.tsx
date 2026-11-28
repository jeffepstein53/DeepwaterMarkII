// Options (gear): theme and language. The app shell's full dialog (zoom, updates, backups…) grows from here.
import { t, lang, setLang } from '../core/i18n'
import { THEMES, current, setTheme, useThemeRevision } from '../core/theme'

export function OptionsDialog({ onClose }: { onClose: () => void }) {
  useThemeRevision()
  return (
    <div className="dw-modal-back" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="dw-modal">
        <h2>{t('app', 'Options')}</h2>
        <div className="dw-micro" style={{ marginBottom: 6 }}>{t('app', 'Language')}</div>
        <div style={{ display: 'flex', gap: 6, marginBottom: 16 }}>
          {(['en', 'fr'] as const).map((l) => (
            <button key={l} className={`dw-btn${lang() === l ? ' primary' : ''}`} onClick={() => setLang(l)}>{l === 'en' ? 'English' : 'Français'}</button>
          ))}
        </div>
        <div className="dw-micro" style={{ marginBottom: 6 }}>{t('app', 'Theme')}</div>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 6, marginBottom: 16 }}>
          {THEMES.map((th) => (
            <button key={th.id} className={`dw-btn${current().id === th.id ? ' primary' : ''}`} style={{ textAlign: 'left' }} onClick={() => setTheme(th.id)}
              title={t('theme', th.description)}>
              <span style={{ display: 'inline-block', width: 10, height: 10, background: th.roles.accent, marginRight: 8, verticalAlign: -1 }} />
              {t('theme', th.name)}
            </button>
          ))}
        </div>
        <div style={{ textAlign: 'right' }}><button className="dw-btn" onClick={onClose}>{t('app', 'Close')}</button></div>
      </div>
    </div>
  )
}
