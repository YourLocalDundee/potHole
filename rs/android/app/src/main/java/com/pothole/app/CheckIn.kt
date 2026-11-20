package com.pothole.app

import android.content.Context
import java.net.HttpURLConnection
import java.net.URL
import java.util.Locale
import java.util.UUID

/**
 * Refresh by demand (HANDOFF.md, stage 4): tells minime where home is and which pins were searched, so their menus
 * stay on the 12-hour cycle and a new pin's area is filled right away. Only a random id for this install, the home
 * point and its miles, and pins go up. Off the screen's thread; failures are ignored (the next one tries again).
 */
object CheckIn {
    private const val URL_CHECKIN = "https://pothole.minijoe.dev/checkin"
    private const val PREFS = "checkin"
    /** A pin's cell is sent at most this often. */
    private const val PIN_EVERY_MS = 3_600_000L
    /** Without a pin (the update job's check-in: home and sponsor counts), at most this often. The job ran every 3 h
     *  until 2026-11-19 and every 15 min since, so check-ins keep their old pace. */
    private const val HOME_EVERY_MS = 3 * 3_600_000L

    private fun profile(context: Context): String {
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        return p.getString("id", null) ?: UUID.randomUUID().toString().also { p.edit().putString("id", it).apply() }
    }

    /** The home area (when set), and [pin] when given. */
    fun send(context: Context, pin: Pair<Double, Double>? = null) {
        val parts = mutableListOf("\"profile\":\"${profile(context)}\"")
        HomeArea.home(context)?.let { h -> parts += String.format(Locale.US, "\"home\":{\"lat\":%.4f,\"lon\":%.4f,\"miles\":%.1f}", h.lat, h.lon, h.miles) }
        if (pin != null) {
            // About 5 miles a cell (store::DEMAND_CELL), so moving the pin a little doesn't send again.
            val cell = "${Math.floor(pin.first / 0.07).toInt()},${Math.floor(pin.second / 0.07).toInt()}"
            val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val now = System.currentTimeMillis()
            if (p.getString("pinCell", "") == cell && now - p.getLong("pinAt", 0) < PIN_EVERY_MS) return
            p.edit().putString("pinCell", cell).putLong("pinAt", now).apply()
            parts += String.format(Locale.US, "\"pins\":[{\"lat\":%.4f,\"lon\":%.4f}]", pin.first, pin.second)
        }
        // Sponsored spots shown and tapped since the last check-in (counts only).
        val sponsor = Sponsors.pending(context)
        if (sponsor != null) parts += "\"sponsor\":$sponsor"
        if (pin == null && HomeArea.home(context) == null && sponsor == null) return
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        if (pin == null && System.currentTimeMillis() - prefs.getLong("homeAt", 0) < HOME_EVERY_MS) return
        runCatching {
            val c = URL(URL_CHECKIN).openConnection() as HttpURLConnection
            c.requestMethod = "POST"
            c.connectTimeout = 10_000
            c.readTimeout = 10_000
            c.doOutput = true
            c.setRequestProperty("content-type", "application/json")
            c.outputStream.use { it.write("{${parts.joinToString(",")}}".toByteArray()) }
            val ok = c.responseCode == 200
            c.disconnect()
            if (ok && sponsor != null) Sponsors.sent(context)
            if (ok && pin == null) prefs.edit().putLong("homeAt", System.currentTimeMillis()).apply()
        }
    }
}
