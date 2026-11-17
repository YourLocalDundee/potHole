package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.Manifest
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/**
 * "A new version is available": the download page's version.json (written with each upload) names the newest APK.
 * The app checks it on opening (a dialog) and in the background update job (a notification, once per version). The
 * Play build is left to the Play Store.
 */
object AppUpdate {
    private const val URL_VERSION = "https://pothole.minijoe.dev/version.json"
    private const val SITE = "https://pothole.minijoe.dev/"
    private const val CHANNEL = "app-updates"
    private const val NOTE_ID = 2
    private const val PREFS = "app-update"

    class Newer(val code: Long, val name: String, val url: String)

    private fun mine(context: Context): Long {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        @Suppress("DEPRECATION")
        return if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()
    }

    /** The newer version on the download page, or null (none, the Play build, or no connection). Off the screen's thread. */
    fun newer(context: Context): Newer? = runCatching {
        if (!context.packageName.endsWith(".next")) return null
        val c = URL(URL_VERSION).openConnection() as HttpURLConnection
        c.connectTimeout = 5000; c.readTimeout = 5000
        val j = c.inputStream.use { JSONObject(it.reader().readText()) }
        c.disconnect()
        val code = j.getLong("versionCode")
        if (code <= mine(context)) return null
        // 64-bit phones take the main APK; older 32-bit ones the -32bit one.
        val file = if (Build.SUPPORTED_64_BIT_ABIS.isEmpty() && j.has("apk32")) j.getString("apk32") else j.getString("apk")
        Newer(code, j.optString("versionName", ""), SITE + file)
    }.getOrNull()

    private fun download(context: Context, n: Newer) =
        Intent(Intent.ACTION_VIEW, Uri.parse(n.url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    private fun mineName(context: Context) = context.packageManager.getPackageInfo(context.packageName, 0).versionName?.removeSuffix("-next") ?: ""

    /** On opening: asks once a day while a newer version is out ("Later" waits a day). */
    fun check(activity: Activity) = Thread {
        val n = newer(activity) ?: return@Thread
        val prefs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (System.currentTimeMillis() < prefs.getLong("later-${n.code}", 0)) return@Thread
        activity.runOnUiThread {
            if (activity.isFinishing) return@runOnUiThread
            AlertDialog.Builder(activity).setTitle("potHole ${n.name} is available")
                .setMessage("You have ${mineName(activity)}. Download the new version and open it to update; your states and saved searches stay.")
                .setPositiveButton("Download") { _, _ -> activity.startActivity(download(activity, n)) }
                .setNegativeButton("Later") { _, _ -> prefs.edit().putLong("later-${n.code}", System.currentTimeMillis() + 86_400_000L).apply() }
                .show()
        }
    }.start()

    /** From the background job: one notification per new version. */
    fun notifyIfNewer(context: Context) {
        val n = newer(context) ?: return
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (prefs.getLong("notified", 0) >= n.code) return
        if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "App updates", NotificationManager.IMPORTANCE_DEFAULT))
        val open = PendingIntent.getActivity(context, 1, download(context, n), PendingIntent.FLAG_IMMUTABLE)
        nm.notify(
            NOTE_ID,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download_done)
                .setContentTitle("potHole ${n.name} is available")
                .setContentText("Tap to download the new version.")
                .setContentIntent(open)
                .setAutoCancel(true)
                .build(),
        )
        prefs.edit().putLong("notified", n.code).apply()
    }
}
