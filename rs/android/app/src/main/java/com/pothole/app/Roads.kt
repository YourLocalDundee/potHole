package com.pothole.app

import android.content.Context
import com.valhalla.valhalla.Valhalla
import com.valhalla.valhalla.config.ValhallaConfigFactory
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.DigestInputStream
import java.security.MessageDigest
import java.util.zip.GZIPInputStream

/** A state's road tiles on minime (`states/roads/index.json`, deploy/minime/roads/state-tiles.py). */
class RoadFile(val state: String, val file: String, val bytes: Long, val sha256: String, val tarBytes: Long, val tarSha256: String, val builtAt: String)

/**
 * Routing on the phone with no signal (PLAN-REWRITE.md "Routing and navigation"): valhalla-mobile with each downloaded
 * state's road tiles, one Valhalla per state. Rust asks [call] before any routing server (`Core.useLocalRoads`), with
 * Valhalla's own JSON; null sends the request on to minime and the public server, as when no tiles are here.
 */
object Roads {
    private val open = linkedMapOf<String, Valhalla>()

    fun dir(context: Context) = File(context.filesDir, "roads")

    /** The states whose road tiles are on the phone, with their size in bytes. */
    fun onPhone(context: Context): Map<String, Long> =
        dir(context).listFiles { f -> f.name.endsWith(".tar") && !f.name.startsWith(".") }.orEmpty()
            .associate { it.name.removeSuffix(".tar") to it.length() }.toSortedMap()

    /** Opens every downloaded state's tiles and hands this object to Rust; with none, Rust uses the servers only. */
    @Synchronized
    fun load(context: Context) {
        open.values.forEach { runCatching { it.close() } }
        open.clear()
        for (st in onPhone(context).keys) {
            val tar = File(dir(context), "$st.tar")
            runCatching { Valhalla(context, ValhallaConfigFactory.usingTileExtract(tar.absolutePath)) }
                .onSuccess { open[st] = it }
        }
        Core.useLocalRoads(if (open.isEmpty()) null else this)
    }

    /** Called from Rust: `action` is "route" or "sources_to_targets". The first state whose roads answer wins. */
    @Synchronized
    fun call(action: String, body: String): String? {
        for (v in open.values) {
            val out = runCatching { if (action == "route") v.routeRaw(body) else v.matrixRaw(body) }.getOrNull() ?: continue
            if (runCatching { JSONObject(out).let { !it.has("error") && !it.has("error_code") } }.getOrDefault(false)) return out
        }
        return null
    }

    /** What the server offers, from `<base>roads/index.json`. */
    fun offered(base: String): List<RoadFile> {
        val c = fetch(base + "roads/index.json")
        val j = try { JSONObject(c.inputStream.use { it.readBytes().decodeToString() }) } finally { c.disconnect() }
        return j.keys().asSequence().sorted().map { st ->
            val e = j.getJSONObject(st)
            RoadFile(st, e.getString("file"), e.getLong("bytes"), e.getString("sha256"), e.getLong("tarBytes"), e.getString("tarSha256"), e.optString("builtAt"))
        }.toList()
    }

    /**
     * Downloads one state's tiles, unpacking as it goes (gzip), checks both hashes and swaps the file in, then opens
     * them. `progress` gets the megabytes so far. Runs on a background thread.
     */
    fun download(context: Context, base: String, road: RoadFile, progress: (Long) -> Unit) {
        val d = dir(context).apply { mkdirs() }
        val part = File(d, ".${road.state}.tar.part")
        val gz = MessageDigest.getInstance("SHA-256")
        val tar = MessageDigest.getInstance("SHA-256")
        val c = fetch(base + road.file)
        try {
            val counted = DigestInputStream(c.inputStream.buffered(1 shl 16), gz)
            GZIPInputStream(counted, 1 shl 16).use { input ->
                part.outputStream().buffered(1 shl 16).use { out ->
                    val buf = ByteArray(1 shl 16)
                    var total = 0L
                    var shown = 0L
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        tar.update(buf, 0, n)
                        total += n
                        if (total - shown >= 8 shl 20) { shown = total; progress(total shr 20) }
                    }
                }
            }
        } finally {
            c.disconnect()
        }
        val hex = { m: MessageDigest -> m.digest().joinToString("") { "%02x".format(it) } }
        val (gzHash, tarHash) = hex(gz) to hex(tar)
        if (gzHash != road.sha256 || tarHash != road.tarSha256) {
            part.delete()
            error("${road.state}'s road tiles didn't download whole (the check didn't match); try again")
        }
        synchronized(this) {
            open.remove(road.state)?.let { runCatching { it.close() } }
            if (!part.renameTo(File(d, "${road.state}.tar"))) error("Couldn't save ${road.state}'s road tiles")
        }
        load(context)
    }

    fun remove(context: Context, state: String) {
        synchronized(this) {
            open.remove(state)?.let { runCatching { it.close() } }
            File(dir(context), "$state.tar").delete()
        }
        load(context)
    }

    private fun fetch(url: String): HttpURLConnection {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 15_000
        c.readTimeout = 60_000
        c.setRequestProperty("User-Agent", "potHole")
        if (c.responseCode != 200) {
            c.disconnect()
            error("$url: HTTP ${c.responseCode}")
        }
        return c
    }
}
