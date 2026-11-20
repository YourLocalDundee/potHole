package com.pothole.app

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import java.time.LocalDate
import java.time.LocalTime
import java.util.Locale

/**
 * Today's best deals near home: once a day, from 8 AM, the background update job searches 25 miles around the home
 * ZIP and notifies the three best deals (the search's deal score: most under the typical price nearby, on sale).
 * Settings turns it off. Nothing without a home ZIP.
 */
object Morning {
    private const val PREFS = "morning"
    private const val CHANNEL = "morning-deals"
    private const val NOTE_ID = 3

    fun on(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("on", true)
    fun set(context: Context, on: Boolean) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("on", on).apply()

    /** From the update job, after the states are open. */
    fun maybeNotify(context: Context) {
        if (!on(context) || LocalTime.now().hour < 8) return
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val today = LocalDate.now().toString()
        if (prefs.getString("day", "") == today) return
        val home = HomeArea.home(context) ?: return
        if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val req = Search.request("", Area.Point(home.lat, home.lon), Wants(25.0, 0, false, "", "deal_score:asc", mapOf("onSaleOnly" to Filter.Yes)), 20)
        val found = Search.read(Core.search(req)).getOrNull() ?: return
        val best = found.rows.distinctBy { it.name to it.store }.take(3)
        prefs.edit().putString("day", today).apply()
        if (best.isEmpty()) return
        fun money(x: Double) = String.format(Locale.US, "$%.2f", x)
        val lines = best.map { r ->
            val was = if (!r.original.isNaN() && r.original > r.effPrice) " (was ${money(r.original)})" else ""
            "${money(r.effPrice)}$was ${r.name} · ${r.store}, ${String.format(Locale.US, "%.1f", r.miles)} mi"
        }
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Today's best deals near home", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(context, 3, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE)
        nm.notify(
            NOTE_ID,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_notify_more)
                .setContentTitle("Today's best deals near ${home.label.substringBefore(',').ifEmpty { "home" }}")
                .setContentText(lines.first())
                .setStyle(Notification.BigTextStyle().bigText(lines.joinToString("\n")))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build(),
        )
    }
}
