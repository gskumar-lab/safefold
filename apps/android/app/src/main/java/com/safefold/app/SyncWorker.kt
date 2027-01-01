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
import org.json.JSONArray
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

        val prefs = applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val rawFolders = prefs.getString(KEY_FOLDERS_JSON, "[]") ?: "[]"
        val arr = JSONArray(rawFolders)
        if (arr.length() == 0) {
            return Result.success()
        }

        val username = prefs.getString(KEY_USERNAME, null)
        val token = prefs.getString(KEY_TOKEN, null)
        val deviceName = Build.MODEL ?: "Android"

        return runCatching {
            for (i in 0 until arr.length()) {
                val obj = arr.getJSONObject(i)
                val name = obj.getString("name")
                val localPath = obj.getString("localPath")
                val remoteUrl = obj.optString("remoteUrl", "").ifEmpty { null }
                val recipe = obj.optString("recipe", "general")
                invokeNativeSync(
                    name = name,
                    localPath = localPath,
                    remoteUrl = remoteUrl,
                    recipe = recipe,
                    deviceName = deviceName,
                    username = username,
                    accessToken = token,
                )
            }
            Result.success()
        }.getOrElse {
            Result.retry()
        }
    }

    private fun invokeNativeSync(
        name: String,
        localPath: String,
        remoteUrl: String?,
        recipe: String,
        deviceName: String,
        username: String?,
        accessToken: String?,
    ) {
        // Calls UniFFI-generated `uniffi.safefold_ffi.ffiSyncOnce` once `build-ndk.sh`
        // generates the Kotlin bindings into `app/src/main/java/uniffi/`.
        val cls = runCatching { Class.forName("uniffi.safefold_ffi.Safefold_ffiKt") }.getOrNull()
            ?: return
        val method = cls.methods.firstOrNull { it.name == "ffiSyncOnce" } ?: return
        val recipeCls = Class.forName("uniffi.safefold_ffi.FfiFolderRecipe")
        val recipeEnum = when (recipe) {
            "notes" -> recipeCls.enumConstants?.get(0)
            "finance_ledgers" -> recipeCls.enumConstants?.get(1)
            "books_ebooks" -> recipeCls.enumConstants?.get(2)
            else -> recipeCls.enumConstants?.get(3)
        }
        method.invoke(
            null,
            name,
            localPath,
            remoteUrl,
            recipeEnum,
            deviceName,
            username ?: "SafeFold User",
            "safefold@users.noreply.local",
            username,
            accessToken,
        )
    }

    companion object {
        private const val WORK_NAME = "safefold_periodic_sync"
        private const val CHANNEL_ID = "safefold_alerts"
        const val PREFS_NAME = "safefold_prefs"
        const val KEY_FOLDERS_JSON = "safefold_folders_json"
        const val KEY_USERNAME = "github_username"
        const val KEY_TOKEN = "github_token"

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
