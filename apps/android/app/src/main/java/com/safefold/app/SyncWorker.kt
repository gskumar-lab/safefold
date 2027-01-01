package com.safefold.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.os.Build
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.util.concurrent.TimeUnit

class SyncWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val powerManager = applicationContext.getSystemService(Context.POWER_SERVICE) as PowerManager
        if (powerManager.isPowerSaveMode) {
            return Result.retry()
        }

        // In production, iterates registered folders from DataStore and invokes
        // UniFFI-generated `ffiSyncOnce(...)` from `libsafefold_ffi.so`.
        return Result.success()
    }

    companion object {
        private const val WORK_NAME = "safefold_periodic_sync"
        private const val CHANNEL_ID = "safefold_alerts"

        fun schedule(context: Context, intervalMinutes: Long, wifiOnly: Boolean) {
            val constraints = Constraints.Builder()
                .setRequiredNetworkType(
                    if (wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED
                )
                .setRequiresBatteryNotLow(true)
                .build()

            val request = PeriodicWorkRequestBuilder<SyncWorker>(
                intervalMinutes.coerceAtLeast(15),
                TimeUnit.MINUTES,
            )
                .setConstraints(constraints)
                .build()

            WorkManager.getInstance(context).enqueueUniquePeriodicWork(
                WORK_NAME,
                ExistingPeriodicWorkPolicy.UPDATE,
                request,
            )
        }

        fun notifyConflict(context: Context, folderName: String, count: Int) {
            val mgr = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                mgr.createNotificationChannel(
                    NotificationChannel(
                        CHANNEL_ID,
                        "SafeFold Alerts",
                        NotificationManager.IMPORTANCE_DEFAULT,
                    )
                )
            }
            val msg = if (count == 1) {
                "Simultaneous edit in $folderName — both versions were kept safely."
            } else {
                "$count simultaneous edits in $folderName — all versions were kept safely."
            }
            val notif = NotificationCompat.Builder(context, CHANNEL_ID)
                .setSmallIcon(android.R.drawable.stat_notify_sync)
                .setContentTitle("SafeFold — Review Simultaneous Edit")
                .setContentText(msg)
                .setAutoCancel(true)
                .build()
            mgr.notify(folderName.hashCode(), notif)
        }
    }
}
