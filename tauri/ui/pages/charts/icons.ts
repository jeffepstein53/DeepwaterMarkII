// Charts tab — the stroke icons of quant-terminal (index.html, app.js, chart.js, drawings.js; MIT, Copyright (c) 2026
// Lewis Jackson — docs/charts/NOTICE.md), as the Qt port's Icons.h lists them. Inner markup of <svg viewBox="0 0 24 24">.
export const ICON = {
  indicators: '<path d="M3 17l5-6 4 3 6-8 3 3" />',
  more: '<circle cx="5" cy="12" r="1.3" /><circle cx="12" cy="12" r="1.3" /><circle cx="19" cy="12" r="1.3" />',
  side: '<rect x="3" y="4" width="18" height="16" rx="2" /><path d="M15 4v16" />',
  compare: '<circle cx="12" cy="12" r="8" /><path d="M12 6v12M6 12h12" />',
  replay: '<path d="M4 12a8 8 0 1 0 3-6.2M4 4v4h4" />',
  alert: '<path d="M6 16V11a6 6 0 1 1 12 0v5l2 2H4zM10 20h4" />',
  camera: '<rect x="3" y="6" width="18" height="14" rx="2" /><circle cx="12" cy="13" r="3.5" /><path d="M8 6l2-3h4l2 3" />',
  download: '<path d="M12 4v11M7 10l5 5 5-5M5 20h14" />',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
  moon: '<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z" />',
  close: '<path d="M6 6l12 12M18 6L6 18"/>',
  trash: '<path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"/>',
  clearAll: '<path d="M5 5l14 14M19 5L5 19"/>',
  chevronUp: '<path d="M6 15l6-6 6 6" />',
  eye: '<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>',
  // chart.js ICON.gear (legend rows): the sun-like gear
  legendGear: '<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M4.2 4.2l2.1 2.1M17.7 17.7l2.1 2.1M2 12h3M19 12h3M4.2 19.8l2.1-2.1M17.7 6.3l2.1-2.1"/>',
}
export const svg = (inner: string, cls = 'i') => `<svg class="${cls}" viewBox="0 0 24 24">${inner}</svg>`
/** The topbar's brand square: rounded accent square with the chart path (index.html .brand). */
export const brand = () =>
  '<svg viewBox="0 0 32 32" width="22" height="22"><rect width="32" height="32" rx="7" fill="var(--c-accent)" /><path d="M7 21l6-7 5 4 7-9" stroke="var(--c-on-accent)" stroke-width="3" fill="none" stroke-linecap="round" stroke-linejoin="round"/></svg>'
