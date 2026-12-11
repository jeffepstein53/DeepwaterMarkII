// The background daemon on Android (src-tauri/crates/dw-daemon): no process may stay, so WorkManager runs this job
// about every 30 minutes, on a network and a battery that is not low, when Android allows it. Each run loads the app's
// Rust library (the process may have been started for this job alone, with no activity) and does one refresh pass:
// the calendar and its actuals, the wire, the news feed, the central banks, risk sentiment… into the files and cache the
// app reads, so it opens on up-to-date data. Scheduled or cancelled by the switch of Options › Data (DeepwaterPlugin's
// backgroundRefresh, from Rust). The results of high-impact releases the run brings are alerts (Options › Alerts): with
// no activity in the process, Rust keeps them and this job posts them; a tap opens the app on their page.
package com.deepwater_terminal.Deepwater

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit

class RefreshWorker(context: Context, params: WorkerParameters) : Worker(context, params) {
  override fun doWork(): Result {
    try {
      System.loadLibrary("deepwater_lib")
      // within WorkManager's 10 minutes, far less: a pass ends after 60 s whatever is left
      refresh(applicationContext, 60_000L)
      post(applicationContext, alerts())
    } catch (_: Throwable) {
      // a failed pass waits for the next period (no retry storm)
    }
    return Result.success()
  }

  /** src-tauri/src/lib.rs (android): one refresh pass of `budgetMs` at most; true when everything was refreshed. */
  private external fun refresh(context: Context, budgetMs: Long): Boolean

  /** src-tauri/src/lib.rs (android): the alerts kept since the last call, a JSON array of {title, text, page}. */
  private external fun alerts(): String

  /** The alerts as notifications, like the app's own (tauri-plugin-notification: its "default" channel, the globe icon,
   *  and a tap intent it reads when the app opens, so the page named in `extra` opens). Nothing when the user has not
   *  allowed notifications. */
  private fun post(context: Context, json: String) {
    val list = org.json.JSONArray(json)
    if (list.length() == 0) return
    val nm = NotificationManagerCompat.from(context)
    if (!nm.areNotificationsEnabled()) return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && nm.getNotificationChannel(CHANNEL) == null) {
      nm.createNotificationChannel(NotificationChannel(CHANNEL, "Default", NotificationManager.IMPORTANCE_DEFAULT))
    }
    for (i in 0 until list.length()) {
      val a = list.getJSONObject(i)
      val id = (System.currentTimeMillis() + i).toInt() and 0x7fffffff
      val title = a.optString("title")
      val text = a.optString("text").ifBlank { " " }
      val source = org.json.JSONObject()
        .put("id", id).put("title", title).put("body", text)
        .put("extra", org.json.JSONObject().put("page", a.optString("page")))
      // the notification plugin's tap intent (TauriNotificationManager.buildIntent): MAIN, its extras
      val tap = Intent(context, MainActivity::class.java)
        .setAction(Intent.ACTION_MAIN)
        .addCategory(Intent.CATEGORY_LAUNCHER)
        .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        .putExtra("NotificationId", id)
        .putExtra("NotificationUserAction", "tap")
        .putExtra("LocalNotficationObject", source.toString())
      val pi = PendingIntent.getActivity(context, id, tap, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
      val n = NotificationCompat.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.ic_stat_deepwater)
        .setContentTitle(title)
        .setContentText(text)
        .setStyle(NotificationCompat.BigTextStyle().bigText(text))
        .setAutoCancel(true)
        .setContentIntent(pi)
        .build()
      try {
        nm.notify(id, n)
      } catch (_: SecurityException) {
        return // the permission was taken back meanwhile
      }
    }
  }

  companion object {
    private const val NAME = "deepwater-refresh"
    // tauri-plugin-notification's channel (DEFAULT_NOTIFICATION_CHANNEL_ID): the user's settings for it apply here too
    private const val CHANNEL = "default"

    fun schedule(context: Context, on: Boolean) {
      val wm = WorkManager.getInstance(context)
      if (!on) {
        wm.cancelUniqueWork(NAME)
        return
      }
      val constraints = Constraints.Builder()
        .setRequiredNetworkType(NetworkType.CONNECTED)
        .setRequiresBatteryNotLow(true)
        .build()
      val req = PeriodicWorkRequestBuilder<RefreshWorker>(30, TimeUnit.MINUTES).setConstraints(constraints).build()
      // KEEP: an already scheduled job keeps its rhythm (the app opening does not push it back)
      wm.enqueueUniquePeriodicWork(NAME, ExistingPeriodicWorkPolicy.KEEP, req)
    }
  }
}
