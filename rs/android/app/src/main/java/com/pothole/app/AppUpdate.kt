package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.Manifest
import android.text.SpannableString
import android.text.Spanned
import android.text.method.LinkMovementMethod
import android.text.style.ClickableSpan
import android.view.View
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * "A new version is available": the download page's version.json (written with each upload) names the newest APK.
 * The app checks it on opening (a dialog) and in the background update job (a notification, once per version). The
 * Download button, the link in the message and the notification all download the APK inside the app and hand it to
 * Android's installer, which shows its own Install screen (a sideloaded app can't install silently; the first time,
 * Android asks to allow potHole to install apps). The Play build is left to the Play Store.
 */
object AppUpdate {
    private const val URL_VERSION = "https://pothole.minijoe.dev/version.json"
    private const val SITE = "https://pothole.minijoe.dev/"
    private const val CHANNEL = "app-updates"
    private const val NOTE_ID = 2
    private const val PREFS = "app-update"
    /** MainActivity's extra for "the notification was tapped: install the update". */
    const val EXTRA_INSTALL = "install-update"

    class Newer(val code: Long, val name: String, val url: String)

    /** An update waiting for "Allow from this source" in Android's settings; it goes on when the app comes back. */
    @Volatile private var waiting: Newer? = null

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

    private fun mineName(context: Context) = context.packageManager.getPackageInfo(context.packageName, 0).versionName?.removeSuffix("-next") ?: ""

    /** On opening: asks once a day while a newer version is out ("Later" waits a day). */
    fun check(activity: Activity) = Thread {
        val n = newer(activity) ?: return@Thread
        val prefs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (System.currentTimeMillis() < prefs.getLong("later-${n.code}", 0)) return@Thread
        activity.runOnUiThread {
            if (activity.isFinishing) return@runOnUiThread
            val text = "You have ${mineName(activity)}. Download installs the new version; your states and saved searches stay.\n\nDownload link:\n"
            val message = SpannableString(text + n.url)
            var dialog: AlertDialog? = null
            // The link starts the same download and install as the button.
            message.setSpan(object : ClickableSpan() {
                override fun onClick(v: View) { dialog?.dismiss(); install(activity, n) }
            }, text.length, message.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            dialog = AlertDialog.Builder(activity).setTitle("potHole ${n.name} is available")
                .setMessage(message)
                .setPositiveButton("Download") { _, _ -> install(activity, n) }
                .setNegativeButton("Later") { _, _ -> prefs.edit().putLong("later-${n.code}", System.currentTimeMillis() + 86_400_000L).apply() }
                .show()
            dialog.findViewById<TextView>(android.R.id.message)?.movementMethod = LinkMovementMethod.getInstance()
        }
    }.start()

    /** The notification was tapped: look up the newest version again and install it. */
    fun installFromNotice(activity: Activity) = Thread {
        val n = newer(activity)
        activity.runOnUiThread {
            if (n == null) Toast.makeText(activity, "potHole is up to date.", Toast.LENGTH_SHORT).show() else install(activity, n)
        }
    }.start()

    /** After Android's "Allow from this source" screen: carries on with the update that was waiting. */
    fun resume(activity: Activity) {
        val n = waiting ?: return
        if (Build.VERSION.SDK_INT >= 26 && !activity.packageManager.canRequestPackageInstalls()) return
        waiting = null
        install(activity, n)
    }

    /** Downloads [n] with a progress dialog and hands it to Android's installer. */
    fun install(activity: Activity, n: Newer) {
        if (Build.VERSION.SDK_INT >= 26 && !activity.packageManager.canRequestPackageInstalls()) {
            waiting = n
            AlertDialog.Builder(activity).setTitle("Allow updates")
                .setMessage("Android asks once: on the next screen, turn on \"Allow from this source\" for potHole, then come back and the update carries on.")
                .setPositiveButton("Open settings") { _, _ ->
                    activity.startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}")))
                }
                .setNegativeButton("Cancel") { _, _ -> waiting = null }
                .show()
            return
        }
        val progress = AlertDialog.Builder(activity).setTitle("Updating potHole").setMessage("Downloading ${n.name}…").setCancelable(false).show()
        Thread {
            val result = runCatching {
                val apk = File(activity.cacheDir, "update.apk")
                val c = URL(n.url).openConnection() as HttpURLConnection
                c.connectTimeout = 15000; c.readTimeout = 30000
                val total = c.contentLengthLong
                var last = -1
                c.inputStream.use { input ->
                    apk.outputStream().use { out ->
                        val buf = ByteArray(64 * 1024)
                        var got = 0L
                        while (true) {
                            val k = input.read(buf)
                            if (k < 0) break
                            out.write(buf, 0, k)
                            got += k
                            val pct = if (total > 0) (got * 100 / total).toInt() else -1
                            if (pct != last) {
                                last = pct
                                activity.runOnUiThread { progress.setMessage(if (pct >= 0) "Downloading ${n.name}… $pct%" else "Downloading ${n.name}…") }
                            }
                        }
                    }
                }
                c.disconnect()
                handToInstaller(activity, apk)
            }
            activity.runOnUiThread {
                progress.dismiss()
                result.onFailure {
                    // Anything wrong here: the browser can still fetch it.
                    Toast.makeText(activity, "Couldn't update in the app (${it.message}); opening the download in the browser.", Toast.LENGTH_LONG).show()
                    activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(n.url)))
                }
            }
        }.start()
    }

    private fun handToInstaller(context: Context, apk: File) {
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(context.packageName)
        val id = installer.createSession(params)
        installer.openSession(id).use { s ->
            s.openWrite("potHole.apk", 0, apk.length()).use { out ->
                apk.inputStream().use { it.copyTo(out) }
                s.fsync(out)
            }
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
            val answer = PendingIntent.getBroadcast(context, id, Intent(context, UpdateInstalled::class.java).setPackage(context.packageName), flags)
            s.commit(answer.intentSender)
        }
    }

    /** From the background job: one notification per new version; tapping it (or Download) installs it. */
    fun notifyIfNewer(context: Context) {
        val n = newer(context) ?: return
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (prefs.getLong("notified", 0) >= n.code) return
        if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "App updates", NotificationManager.IMPORTANCE_DEFAULT))
        val go = Intent(context, MainActivity::class.java).putExtra(EXTRA_INSTALL, true)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val open = PendingIntent.getActivity(context, 1, go, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        nm.notify(
            NOTE_ID,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download_done)
                .setContentTitle("potHole ${n.name} is available")
                .setContentText("Tap to download and install: ${n.url}")
                .setStyle(Notification.BigTextStyle().bigText("Tap to download and install the new version:\n${n.url}"))
                .addAction(Notification.Action.Builder(null as android.graphics.drawable.Icon?, "Download and install", open).build())
                .setContentIntent(open)
                .setAutoCancel(true)
                .build(),
        )
        prefs.edit().putLong("notified", n.code).apply()
    }
}

/** Android's answer to an update handed to its installer: shows the Install screen, or says what went wrong. */
class UpdateInstalled : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val confirm = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                else intent.getParcelableExtra(Intent.EXTRA_INTENT)
                confirm?.let { context.startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            }
            PackageInstaller.STATUS_SUCCESS -> Unit
            else -> Toast.makeText(context, "The update didn't install: ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "unknown reason"}", Toast.LENGTH_LONG).show()
        }
    }
}
