package com.deepwater_terminal.Deepwater

import android.graphics.Color
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var webView: WebView? = null

  // Deepwater's pages are one document (no history to go back in): the back gesture is handled below
  override val handleBackNavigation: Boolean = false

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    // light icons on the app's dark background, whatever the system's light or dark mode
    enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
    super.onCreate(savedInstanceState)
    // Android 15+ draws every app edge to edge: the page keeps clear of the status bar, the navigation bar, a camera
    // cutout and the keyboard (the window's dark background shows behind the bars), as the Qt app's window did on iOS
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      v.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
      WindowInsetsCompat.CONSUMED
    }
    // Back: closes what is open over the page (a dialog, the menu drawer, a sheet) as Escape or a tap outside it would;
    // with nothing open, Deepwater goes to the background and keeps running (it is not closed)
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val w = webView
        if (w == null) {
          moveTaskToBack(true)
          return
        }
        w.evaluateJavascript(BACK_JS) { closed -> if (closed != "true") moveTaskToBack(true) }
      }
    })
  }

  private companion object {
    // the outermost full-window layer above the app (.dw-app is the app itself): Escape to it, then, if it is still
    // there, a press on its backdrop (the dialogs and the drawer close on a press outside their panel)
    const val BACK_JS = """(function () {
      var W = innerWidth, H = innerHeight, list = [];
      document.body.querySelectorAll('*').forEach(function (e) {
        if (e.classList.contains('dw-app')) return;
        var s = getComputedStyle(e);
        if (s.position !== 'fixed' || s.display === 'none' || s.visibility === 'hidden') return;
        var r = e.getBoundingClientRect();
        if (r.width * r.height > W * H * 0.5) list.push(e);
      });
      if (!list.length) return false;
      var top = list[list.length - 1];
      for (var i = 0; i < list.length; i++) if (list[i].contains(top)) { top = list[i]; break; }
      var t = document.activeElement || document.body;
      t.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', keyCode: 27, bubbles: true, cancelable: true }));
      setTimeout(function () {
        if (!top.isConnected || getComputedStyle(top).display === 'none') return;
        ['mousedown', 'mouseup', 'click'].forEach(function (k) { top.dispatchEvent(new MouseEvent(k, { bubbles: true, cancelable: true })); });
      }, 150);
      return true;
    })()"""
  }
}
