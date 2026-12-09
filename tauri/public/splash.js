// The launch splash's colours (index.html's --sp-* variables), those of the theme last applied (ui/core/theme.ts
// splashColors, stored under 'dw.splash'): set before the first paint, so the splash opens in the user's theme.
// A file of its own because the page's CSP runs no inline script.
try {
  var v = JSON.parse(localStorage.getItem('dw.splash') || 'null')
  if (v) for (var k in v) if (k.indexOf('--sp-') === 0) document.documentElement.style.setProperty(k, String(v[k]))
} catch (e) { /* the default colours */ }
