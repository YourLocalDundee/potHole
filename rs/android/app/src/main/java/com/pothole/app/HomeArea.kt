package com.pothole.app

import android.content.Context
import java.io.File

/** The home area: a ZIP code's centre and the miles around it (Joseph, 2026-11-06), for the morning deals, the widget,
 *  the deals screen's order, demand refreshes and which state to offer first. */
class Home(val zip: String, val label: String, val lat: Double, val lon: Double, val miles: Double)

object HomeArea {
    /** Kept under the name it had when the home area came with the phone's road tiles, so a set home stays set. */
    private const val PREFS = "roads"

    /** Where state files and maps come from: the update server's states folder, minime's by default. */
    fun base(): String = updateInfo().getOrNull().let { i -> (i?.url?.takeIf { it.isNotBlank() } ?: i?.minime ?: "https://pothole.minijoe.dev/states/").trimEnd('/') + "/" }

    fun home(context: Context): Home? {
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val zip = p.getString("zip", null) ?: return null
        return Home(zip, p.getString("label", zip)!!, p.getFloat("lat", 0f).toDouble(), p.getFloat("lon", 0f).toDouble(), p.getFloat("miles", 35f).toDouble())
    }

    /** Whether the first launch's home question was asked (MainActivity.askHome). */
    fun asked(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("askedHome", false)

    fun markAsked(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("askedHome", true).apply()

    fun set(context: Context, home: Home) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString("zip", home.zip).putString("label", home.label)
            .putFloat("lat", home.lat.toFloat()).putFloat("lon", home.lon.toFloat()).putFloat("miles", home.miles.toFloat()).apply()
    }

    /** Road tiles an older version downloaded for routing with no signal (up to 0.6.12): nothing reads them now, so
     *  they're deleted, with their notes. Off the screen's thread; nothing to do once they're gone. */
    fun dropOldRoads(context: Context) {
        val dir = File(context.filesDir, "roads")
        if (!dir.exists()) return
        dir.deleteRecursively()
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove("local").remove("extra").apply()
    }
}
