// Android's own services that the webview cannot reach (the Qt app's platform code, src/banks/Pdf.mm on iOS):
//   printPdf {path, name}   the system print dialog for a PDF file (a printer, or "Save as PDF"), as Qt's
//                           UIPrintInteractionController print sheet on iOS (AirPrint or Save to Files)
//   displayName {uri}       the name of a file the picker returned as a content:// URI (statement import)
//   backgroundRefresh {on}  schedules (or cancels) the background daemon's periodic job (RefreshWorker)
// Registered from Rust (src-tauri/src/lib.rs, cfg(target_os = "android")); reached through the rpc method
// `platform.printPdf`, never directly from the page.
package com.deepwater_terminal.Deepwater

import android.app.Activity
import android.content.Context
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintManager
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream

@InvokeArg
class PrintPdfArgs {
  lateinit var path: String
  var name: String? = null
}

@InvokeArg
class OnArgs {
  var on: Boolean = true
}

@InvokeArg
class UriArgs {
  lateinit var uri: String
}

@TauriPlugin
class DeepwaterPlugin(private val activity: Activity) : Plugin(activity) {
  /** The background daemon's periodic job on (scheduled, its rhythm kept) or off (cancelled). */
  @Command
  fun backgroundRefresh(invoke: Invoke) {
    val args = invoke.parseArgs(OnArgs::class.java)
    RefreshWorker.schedule(activity.applicationContext, args.on)
    invoke.resolve()
  }

  /** The name the picker showed for a content:// URI ("" when the provider gives none). */
  @Command
  fun displayName(invoke: Invoke) {
    val args = invoke.parseArgs(UriArgs::class.java)
    var name = ""
    try {
      activity.contentResolver.query(Uri.parse(args.uri), arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
        if (c.moveToFirst() && !c.isNull(0)) name = c.getString(0)
      }
    } catch (_: Exception) {
    }
    val r = JSObject()
    r.put("name", name)
    invoke.resolve(r)
  }

  @Command
  fun printPdf(invoke: Invoke) {
    val args = invoke.parseArgs(PrintPdfArgs::class.java)
    val file = File(args.path)
    if (!file.isFile) {
      invoke.reject("no such file")
      return
    }
    val name = args.name?.takeIf { it.isNotBlank() } ?: file.name
    activity.runOnUiThread {
      try {
        val pm = activity.getSystemService(Context.PRINT_SERVICE) as PrintManager
        pm.print(name, PdfFileAdapter(file, name), PrintAttributes.Builder().build())
        invoke.resolve()
      } catch (e: Exception) {
        invoke.reject(e.message ?: "print failed")
      }
    }
  }
}

/** Hands the PDF file as it is to the print service (it lays the pages out itself). */
private class PdfFileAdapter(private val file: File, private val name: String) : PrintDocumentAdapter() {
  override fun onLayout(oldAttributes: PrintAttributes?, newAttributes: PrintAttributes?, cancel: CancellationSignal?,
                        callback: LayoutResultCallback, extras: Bundle?) {
    if (cancel?.isCanceled == true) {
      callback.onLayoutCancelled()
      return
    }
    val info = PrintDocumentInfo.Builder(name)
      .setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT)
      .setPageCount(PrintDocumentInfo.PAGE_COUNT_UNKNOWN)
      .build()
    callback.onLayoutFinished(info, oldAttributes != newAttributes)
  }

  override fun onWrite(pages: Array<out PageRange>?, destination: ParcelFileDescriptor, cancel: CancellationSignal?,
                       callback: WriteResultCallback) {
    try {
      FileInputStream(file).use { input -> FileOutputStream(destination.fileDescriptor).use { output -> input.copyTo(output) } }
      if (cancel?.isCanceled == true) callback.onWriteCancelled() else callback.onWriteFinished(arrayOf(PageRange.ALL_PAGES))
    } catch (e: Exception) {
      callback.onWriteFailed(e.message)
    }
  }
}
