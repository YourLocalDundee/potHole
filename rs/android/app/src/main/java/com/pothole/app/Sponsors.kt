package com.pothole.app

import android.content.Context
import org.json.JSONArray
import java.net.HttpURLConnection
import java.net.URL
import java.time.LocalDate

/**
 * Stores that pay for a sponsored spot (Joseph's ads plan, 2026-11-17: he sells the spots to dispensaries himself).
 * The download page's sponsors.json lists them: `[{"storeId": 273, "name": "Elite, Denver", "until": "2026-12-31"}]`.
 * A search shows the best offer of one sponsored store in its results at the top, labeled "Sponsored"; nothing else
 * about the results changes. No accounts: Joseph adds a store to the file when it pays.
 */
object Sponsors {
    private const val URL_SPONSORS = "https://pothole.minijoe.dev/sponsors.json"
    private const val PREFS = "sponsors"
    private const val EVERY_MS = 6 * 3_600_000L

    @Volatile private var active: Set<Int> = emptySet()

    /** The sponsored store ids still within their dates. */
    fun ids(): Set<Int> = active

    /** Parses the file: store ids whose "until" (a date, inclusive) hasn't passed; no "until" means no end. */
    fun parse(text: String, today: LocalDate): Set<Int> = runCatching {
        val a = JSONArray(text)
        (0 until a.length()).mapNotNull { i ->
            val o = a.getJSONObject(i)
            val until = o.optString("until", "").takeIf { it.isNotBlank() }?.let { runCatching { LocalDate.parse(it) }.getOrNull() }
            if (until != null && until.isBefore(today)) null else o.optInt("storeId", -1).takeIf { it >= 0 }
        }.toSet()
    }.getOrDefault(emptySet())

    /** Loads the last copy at once, and fetches a new one every 6 hours. Off the screen's thread. */
    fun refresh(context: Context) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val today = LocalDate.now()
        active = parse(prefs.getString("file", "[]") ?: "[]", today)
        if (System.currentTimeMillis() - prefs.getLong("at", 0) < EVERY_MS) return
        runCatching {
            val c = URL(URL_SPONSORS).openConnection() as HttpURLConnection
            c.connectTimeout = 5000; c.readTimeout = 5000
            val code = c.responseCode
            // No file yet (404) means no sponsors.
            val text = if (code == 200) c.inputStream.use { it.reader().readText() } else if (code == 404) "[]" else return
            c.disconnect()
            prefs.edit().putString("file", text).putLong("at", System.currentTimeMillis()).apply()
            active = parse(text, today)
        }
    }

    /** Counts a sponsored spot shown (or tapped) for the sponsor's numbers; sent with the next check-in. */
    fun count(context: Context, storeId: Int, tapped: Boolean) {
        val p = context.getSharedPreferences("sponsor-counts", Context.MODE_PRIVATE)
        val k = (if (tapped) "t-" else "s-") + storeId
        p.edit().putInt(k, p.getInt(k, 0) + 1).apply()
    }

    /** The counts waiting to go up, as the check-in's "sponsor" JSON ({"273":[12,1]}), or null for none. */
    fun pending(context: Context): String? {
        val all = context.getSharedPreferences("sponsor-counts", Context.MODE_PRIVATE).all
        val ids = all.keys.mapNotNull { it.substring(2).toIntOrNull() }.toSet()
        if (ids.isEmpty()) return null
        return ids.joinToString(",", "{", "}") { id -> "\"$id\":[${all["s-$id"] as? Int ?: 0},${all["t-$id"] as? Int ?: 0}]" }
    }

    fun sent(context: Context) = context.getSharedPreferences("sponsor-counts", Context.MODE_PRIVATE).edit().clear().apply()

    /** The results with one sponsored store's best row moved to the top (the first of its rows, in the search's own
     *  order), and that row's index there; the rows unchanged and -1 when none of the stores pays. */
    fun arrange(rows: List<Row>, ids: Set<Int> = active): Pair<List<Row>, Int> {
        if (ids.isEmpty()) return rows to -1
        val i = rows.indexOfFirst { it.storeId in ids }
        if (i < 0) return rows to -1
        return (listOf(rows[i]) + rows.filterIndexed { j, _ -> j != i }) to 0
    }
}
