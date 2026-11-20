package com.pothole.app

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * The map with no signal (HANDOFF.md, plan E1): one PMTiles file per state (Protomaps' OpenStreetMap tiles to zoom 13,
 * cut on minime by deploy/minime/maps/state-maps.sh and served at `<states>/maps/<ST>.pmtiles`), drawn with the style,
 * fonts and icons in the APK (assets/map). With no file on the phone the map is OpenFreeMap's, online.
 */
object OfflineMap {
    private fun dir(context: Context) = File(context.filesDir, "maps").apply { mkdirs() }

    /** The states whose map is on the phone, with their size in bytes. */
    fun onPhone(context: Context): Map<String, Long> =
        dir(context).listFiles { f -> f.name.endsWith(".pmtiles") }.orEmpty().sortedBy { it.name }.associate { it.name.removeSuffix(".pmtiles") to it.length() }

    /**
     * The style for the maps on the phone, or null when there are none. Each state is its own source; every layer of the
     * Protomaps style is repeated once per state, side by side, so neighbouring states draw together.
     */
    fun style(context: Context): String? {
        val files = dir(context).listFiles { f -> f.name.endsWith(".pmtiles") }.orEmpty().sortedBy { it.name }
        if (files.isEmpty()) return null
        val base = JSONObject(context.assets.open("map/style.json").bufferedReader().use { it.readText() })
        val template = base.getJSONObject("sources").getJSONObject("protomaps")
        val sources = JSONObject()
        files.forEachIndexed { i, f ->
            sources.put("pm$i", JSONObject(template.toString()).put("url", "pmtiles://file://${f.absolutePath}"))
        }
        val layers = JSONArray()
        val old = base.getJSONArray("layers")
        for (n in 0 until old.length()) {
            val layer = old.getJSONObject(n)
            if (!layer.has("source")) {
                layers.put(layer)
                continue
            }
            for (i in files.indices) {
                layers.put(JSONObject(layer.toString()).put("id", "${layer.getString("id")}-$i").put("source", "pm$i"))
            }
        }
        return base.put("sources", sources).put("layers", layers).toString()
    }

    /** Downloads a state's map from minime (or the "Updates from" server), [say]ing the progress. Off the screen's thread. */
    fun download(context: Context, state: String, say: (String) -> Unit): Result<Long> = runCatching {
        val c = URL("${HomeArea.base()}maps/$state.pmtiles").openConnection() as HttpURLConnection
        c.connectTimeout = 15_000
        c.readTimeout = 60_000
        if (c.responseCode != 200) error("The server has no map for $state yet (HTTP ${c.responseCode})")
        val total = c.contentLengthLong
        val part = File(dir(context), "$state.pmtiles.part")
        var got = 0L
        var said = 0L
        c.inputStream.use { input ->
            part.outputStream().use { out ->
                val buf = ByteArray(1 shl 16)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                    got += n
                    if (got - said > 2_000_000) {
                        said = got
                        say(if (total > 0) "$state map: ${got / 1_000_000} of ${total / 1_000_000} MB" else "$state map: ${got / 1_000_000} MB")
                    }
                }
            }
        }
        if (total > 0 && got != total) error("The $state map download was cut off")
        if (!part.renameTo(File(dir(context), "$state.pmtiles"))) error("Couldn't keep the $state map")
        got
    }

    /** The server's maps (`maps/index.json`): state to bytes. Off the screen's thread. */
    fun offered(): Result<Map<String, Long>> = runCatching {
        val c = URL("${HomeArea.base()}maps/index.json").openConnection() as HttpURLConnection
        c.connectTimeout = 15_000
        c.readTimeout = 30_000
        if (c.responseCode != 200) error("The server has no maps yet (HTTP ${c.responseCode})")
        val o = JSONObject(c.inputStream.bufferedReader().use { it.readText() })
        o.keys().asSequence().associateWith { o.getLong(it) }
    }.recoverCatching { throw IllegalStateException("Couldn't get the list of maps: ${it.message}") }

    fun remove(context: Context) {
        dir(context).listFiles().orEmpty().forEach { it.delete() }
    }
}
