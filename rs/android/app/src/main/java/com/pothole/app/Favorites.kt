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

/**
 * Favorite stores: starred on a store's page, listed on the Saved screen. After each background update, a favorite's
 * deals are compared with the ones seen last time, and new ones come as a notification ("Elite: new deal: ...").
 * Kept on the phone only (no accounts).
 */
object Favorites {
    private const val PREFS = "favorites"
    private const val CHANNEL = "favorite-deals"

    class Fav(val id: Int, val name: String)

    fun all(context: Context): List<Fav> = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getStringSet("stores", emptySet()).orEmpty()
        .mapNotNull { s -> s.substringBefore('|').toIntOrNull()?.let { Fav(it, s.substringAfter('|')) } }.sortedBy { it.name }

    fun has(context: Context, id: Int) = all(context).any { it.id == id }

    fun toggle(context: Context, id: Int, name: String): Boolean {
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val set = p.getStringSet("stores", emptySet()).orEmpty().toMutableSet()
        val had = set.removeAll { it.substringBefore('|') == id.toString() }
        if (!had) set += "$id|$name"
        p.edit().putStringSet("stores", set).remove("seen-$id").apply()
        if (!had) deals(id)?.let { p.edit().putStringSet("seen-$id", it.toSet()).apply() }
        return !had
    }

    /** A store's deal titles from its page (`Core.store`), or null when it isn't in a state on the phone. */
    private fun deals(id: Int): List<String>? = runCatching {
        val r = answer(Core.store(WireOut().u32(id).bytes())).getOrNull() ?: return null
        // As StoreActivity reads it: name, place, phone, website, open, status, the week, license, services, flags,
        // the sources, then the deals.
        repeat(4) { r.text() }
        r.u8(); r.text()
        repeat(r.u32()) { r.text() }
        r.text(); r.text()
        repeat(r.u32()) { r.text() }
        repeat(r.u32()) { r.text(); r.text(); r.text(); r.i64(); r.text(); r.text() }
        List(r.u32()) {
            val title = r.text()
            repeat(5) { r.text() }
            r.i64()
            title
        }
    }.getOrNull()

    /** From the update job: new deals at favorite stores since last time, one notification each store. */
    fun check(context: Context) {
        val favs = all(context)
        if (favs.isEmpty()) return
        if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "New deals at favorite stores", NotificationManager.IMPORTANCE_DEFAULT))
        for (f in favs) {
            val now = deals(f.id) ?: continue
            val seen = p.getStringSet("seen-${f.id}", null)
            p.edit().putStringSet("seen-${f.id}", now.toSet()).apply()
            val new = if (seen == null) emptyList() else now.filter { it !in seen }
            if (new.isEmpty()) continue
            val open = PendingIntent.getActivity(context, 1000 + f.id, Intent(context, StoreActivity::class.java).putExtra("store", f.id)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE)
            nm.notify(
                1000 + f.id,
                Notification.Builder(context, CHANNEL)
                    .setSmallIcon(android.R.drawable.stat_notify_more)
                    .setContentTitle("${f.name}: ${new.size} new deal${if (new.size == 1) "" else "s"}")
                    .setContentText(new.first())
                    .setStyle(Notification.BigTextStyle().bigText(new.joinToString("\n")))
                    .setContentIntent(open)
                    .setAutoCancel(true)
                    .build(),
            )
        }
    }
}
