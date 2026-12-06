// The background daemon on Android (src-tauri/crates/dw-daemon): no process may stay, so WorkManager runs this job
// about every 30 minutes, on a network and a battery that is not low, when Android allows it. Each run loads the app's
// Rust library (the process may have been started for this job alone, with no activity) and does one refresh pass:
// the calendar and its actuals, the wire, the news feed, the central banks, risk sentiment… into the files and cache the
// app reads, so it opens on up-to-date data. Scheduled or cancelled by the switch of Options › Data (DeepwaterPlugin's
// backgroundRefresh, from Rust).
package com.deepwater_terminal.Deepwater

import android.content.Context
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
    } catch (_: Throwable) {
      // a failed pass waits for the next period (no retry storm)
    }
    return Result.success()
  }

  /** src-tauri/src/lib.rs (android): one refresh pass of `budgetMs` at most; true when everything was refreshed. */
  private external fun refresh(context: Context, budgetMs: Long): Boolean

  companion object {
    private const val NAME = "deepwater-refresh"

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
