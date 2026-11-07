package com.pothole.app

import android.content.Context
import com.valhalla.valhalla.Valhalla
import com.valhalla.valhalla.config.ValhallaConfigFactory
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.DigestInputStream
import java.security.MessageDigest
import java.util.zip.GZIPInputStream
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.floor

/** A state's main roads on minime (`states/roads/index.json`, deploy/minime/roads/state-tiles.py). */
class RoadFile(val state: String, val file: String, val bytes: Long, val sha256: String, val tarBytes: Long, val tarSha256: String, val builtAt: String)

/** What the server offers: each state's main roads, and every local-road tile ("2/000/751/618" to gz bytes and sha256). */
class RoadIndex(val states: List<RoadFile>, val local: Map<String, Pair<Long, String>>)

/** The home area: every road is kept within [miles] of it, main roads only elsewhere (Joseph, 2026-11-06). */
class Home(val zip: String, val label: String, val lat: Double, val lon: Double, val miles: Double)

/**
 * Routing on the phone with no signal (PLAN-REWRITE.md "Routing and navigation"): valhalla-mobile over one folder of
 * road tiles. Each downloaded state brings its highways and arterials (Valhalla's levels 0 and 1); local roads (level
 * 2, tiles a quarter degree square) are kept only around the home area, which keeps Michigan near 340 MB instead of
 * 2.2 GB. Rust asks [Caller.call] before any routing server (`Core.useLocalRoads`) when every place asked has its
 * local tile: around home, and at a trip's stores ([fetchFor]).
 */
object Roads {
    private var valhalla: Valhalla? = null
    private const val PREFS = "roads"
    /** Local tiles are fetched this far past the home area's edge, so a trip to its edge has its roads. */
    private const val EDGE_MILES = 5.0
    /** How long a local tile fetched for a trip's store (outside home) is kept. */
    private const val EXTRA_DAYS = 30L
    private var cached: Pair<Long, RoadIndex>? = null

    fun dir(context: Context) = File(context.filesDir, "roads")

    /** Where road tiles come from: the update server's states folder, minime's by default. */
    fun base(): String = updateInfo().getOrNull().let { i -> (i?.url?.takeIf { it.isNotBlank() } ?: i?.minime ?: "https://pothole.minijoe.dev/states/").trimEnd('/') + "/" }
    private fun tiles(context: Context) = File(dir(context), "tiles")
    private fun marker(context: Context, st: String) = File(dir(context), "$st.main")

    /** The states whose main roads are on the phone, with their size in bytes. */
    fun onPhone(context: Context): Map<String, Long> =
        dir(context).listFiles { f -> f.name.endsWith(".main") }.orEmpty()
            .associate { it.name.removeSuffix(".main") to (runCatching { JSONObject(it.readText()).getLong("bytes") }.getOrDefault(0L)) }.toSortedMap()

    /** The local-road tiles on the phone: how many, and their bytes. */
    fun localOnPhone(context: Context): Pair<Int, Long> {
        val files = File(tiles(context), "2").walkTopDown().filter { it.isFile && it.name.endsWith(".gph") }.toList()
        return files.size to files.sumOf { it.length() }
    }

    fun home(context: Context): Home? {
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val zip = p.getString("zip", null) ?: return null
        return Home(zip, p.getString("label", zip)!!, p.getFloat("lat", 0f).toDouble(), p.getFloat("lon", 0f).toDouble(), p.getFloat("miles", 35f).toDouble())
    }

    /** Whether the first launch's home question was asked (MainActivity.askHome). */
    fun askedHome(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("askedHome", false)

    fun markAskedHome(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("askedHome", true).apply()

    fun setHome(context: Context, home: Home) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString("zip", home.zip).putString("label", home.label)
            .putFloat("lat", home.lat.toFloat()).putFloat("lon", home.lon.toFloat()).putFloat("miles", home.miles.toFloat()).apply()
    }

    /** Opens the tile folder and hands this object to Rust; with no roads, Rust uses the servers only. */
    @Synchronized
    fun load(context: Context) {
        valhalla?.let { runCatching { it.close() } }
        valhalla = null
        // The first layout's whole-state tars (2026-11-06), which the main roads and local tiles replace.
        dir(context).listFiles { f -> f.name.endsWith(".tar") }?.forEach { it.delete() }
        if (onPhone(context).isNotEmpty() || localOnPhone(context).first > 0) {
            valhalla = runCatching {
                val cfg = ValhallaConfigFactory.usingTilesDir(tiles(context).absolutePath)
                // Loki's check that places are connected looks at the local-road level only, which the phone keeps
                // around home alone: without this, anywhere else is "in unconnected regions".
                Valhalla(context, cfg.copy(loki = cfg.loki?.copy(useConnectivity = false)))
            }.getOrNull()
        }
        Core.useLocalRoads(if (valhalla == null) null else Caller(tiles(context)))
    }

    /** What Rust calls (`route::Local`, before any server): `action` is "route" or "sources_to_targets"; null sends it on to the servers. */
    class Caller(private val tiles: File) {
        fun call(action: String, body: String): String? {
            // Each place needs its local tile (see fetchFor); the roads between can be main roads, which is how a long
            // drive goes anyway, so with them the answer is as good as minime's and is used before any server.
            if (!hasLocalRoads(body)) return null
            return answer(action, body)
        }

        /** Whether every place asked sits on a local-road tile the phone has. */
        private fun hasLocalRoads(body: String): Boolean = runCatching {
            val j = JSONObject(body)
            val places = listOf("locations", "sources", "targets").flatMap { k -> j.optJSONArray(k)?.let { a -> List(a.length()) { a.getJSONObject(it) } }.orEmpty() }
            places.isNotEmpty() && places.all { File(tiles, localKey(it.getDouble("lat"), it.getDouble("lon")) + ".gph").isFile }
        }.getOrDefault(false)
    }

    @Synchronized
    private fun answer(action: String, body: String): String? {
        val v = valhalla ?: return null
        val out = runCatching { if (action == "route") v.routeRaw(body) else v.matrixRaw(body) }
            .onFailure { android.util.Log.w("potHole", "roads on the phone: $action failed: ${it.message}") }.getOrNull() ?: return null
        val ok = runCatching { JSONObject(out).let { j -> !j.has("error") && !j.has("error_code") } }.getOrDefault(false)
        if (!ok) android.util.Log.w("potHole", "roads on the phone: $action: ${out.take(300)}")
        return out.takeIf { ok }
    }

    /** Valhalla's level-2 tile holding a point: tiles 0.25 degrees square, numbered by row from -90 and column from -180. */
    fun localKey(lat: Double, lon: Double): String {
        val id = floor((lat + 90) / 0.25).toLong() * 1440 + floor((lon + 180) / 0.25).toLong()
        val s = id.toString().padStart(9, '0')
        return "2/${s.substring(0, 3)}/${s.substring(3, 6)}/${s.substring(6)}"
    }

    /** The level-2 tiles a home area touches, with [EDGE_MILES] more around it. */
    fun homeKeys(home: Home): Set<String> {
        val miles = home.miles + EDGE_MILES
        val dLat = miles / 69.0
        val dLon = miles / (69.0 * cos(home.lat * PI / 180)).coerceAtLeast(1.0)
        val keys = mutableSetOf<String>()
        var lat = home.lat - dLat
        while (lat <= home.lat + dLat + 0.25) {
            var lon = home.lon - dLon
            while (lon <= home.lon + dLon + 0.25) {
                keys += localKey(lat.coerceAtMost(home.lat + dLat), lon.coerceAtMost(home.lon + dLon))
                lon += 0.25
            }
            lat += 0.25
        }
        return keys
    }

    /** What the server offers, from `<base>roads/index.json` (format 2). */
    fun offered(base: String): RoadIndex {
        val c = fetch(base + "roads/index.json")
        val j = try { JSONObject(c.inputStream.use { it.readBytes().decodeToString() }) } finally { c.disconnect() }
        if (j.optInt("format") != 2) error("The server's road tiles are an older kind; this version needs them rebuilt")
        val st = j.getJSONObject("states")
        val states = st.keys().asSequence().sorted().map { s ->
            val e = st.getJSONObject(s)
            RoadFile(s, e.getString("file"), e.getLong("bytes"), e.getString("sha256"), e.getLong("mainBytes"), e.getString("tarSha256"), e.optString("builtAt"))
        }.toList()
        val lo = j.getJSONObject("local")
        val local = lo.keys().asSequence().associateWith { k -> (lo.get(k) as JSONArray).let { it.getLong(0) to it.getString(1) } }
        return RoadIndex(states, local)
    }

    /**
     * Downloads one state's main roads, unpacking them into the tile folder as they come (gzip, then tar), checks both
     * hashes, then the home area's local roads. `progress` gets a line to show. Runs on a background thread.
     */
    fun download(context: Context, base: String, index: RoadIndex, road: RoadFile, progress: (String) -> Unit) {
        val stage = File(dir(context), ".${road.state}.stage").apply { deleteRecursively(); mkdirs() }
        val gz = MessageDigest.getInstance("SHA-256")
        val tar = MessageDigest.getInstance("SHA-256")
        val names = mutableListOf<String>()
        var total = 0L
        val c = fetch(base + road.file)
        try {
            val input = DigestInputStream(GZIPInputStream(DigestInputStream(c.inputStream.buffered(1 shl 16), gz), 1 shl 16), tar)
            untar(input) { name, data ->
                if (!Regex("[01]/\\d{3}/\\d{3}(/\\d{3})?\\.gph").matches(name)) return@untar
                File(stage, name).apply { parentFile!!.mkdirs() }.outputStream().use { o -> data.copyTo(o, 1 shl 16) }
                names += name
                total += File(stage, name).length()
                if (names.size % 8 == 0) progress("${road.state}: main roads, ${total shr 20} MB of ${road.tarBytes shr 20} MB")
            }
            input.readBytes() // the tar's end blocks, so its hash is whole
        } finally {
            c.disconnect()
        }
        val hex = { m: MessageDigest -> m.digest().joinToString("") { "%02x".format(it) } }
        if (hex(gz) != road.sha256 || hex(tar) != road.tarSha256) {
            stage.deleteRecursively()
            error("${road.state}'s roads didn't download whole (the check didn't match); try again")
        }
        synchronized(this) {
            for (n in names) File(stage, n).copyTo(File(tiles(context), n), overwrite = true)
            marker(context, road.state).writeText(JSONObject().put("bytes", total).put("sha256", road.sha256).put("builtAt", road.builtAt)
                .put("tiles", JSONArray(names)).toString())
        }
        stage.deleteRecursively()
        fillHome(context, base, index, progress)
    }

    /**
     * Brings the local roads in line with the home area: fetches the tiles it touches that the phone lacks or that
     * changed on the server, and deletes the ones outside it. Nothing without a home area. Then reopens the roads.
     */
    fun fillHome(context: Context, base: String, index: RoadIndex, progress: (String) -> Unit) {
        val home = home(context)
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val extra = JSONObject(p.getString("extra", "{}")!!)
        val fresh = System.currentTimeMillis() - EXTRA_DAYS * 86_400_000
        for (k in extra.keys().asSequence().toList()) if (extra.getLong(k) < fresh) extra.remove(k)
        p.edit().putString("extra", extra.toString()).apply()
        val homeKeys = home?.let { homeKeys(it) }.orEmpty().filter { it in index.local }.toSet()
        val keep = homeKeys + extra.keys().asSequence()
        val root = tiles(context)
        File(root, "2").walkTopDown().filter { it.isFile && it.name.endsWith(".gph") }.forEach { f ->
            val key = f.relativeTo(root).invariantSeparatorsPath.removeSuffix(".gph")
            if (key !in keep) synchronized(this) { f.delete() }
        }
        val todo = keep.filter { it in index.local && !current(context, it, index) }
        todo.forEachIndexed { i, key ->
            progress(if (home != null) "Local roads around ${home.label}: ${i + 1} of ${todo.size}" else "Local roads: ${i + 1} of ${todo.size}")
            getTile(context, base, key, index.local[key]!!.second)
        }
        load(context)
    }

    /**
     * The local roads at these places (a trip's stores outside the home area), when the phone has any state's roads:
     * Valhalla finds the road nearest a place through its local tile, even a highway, so a trip's every stop needs one.
     * Kept [EXTRA_DAYS] days. Needs the network; a background thread. Gives how many tiles it fetched.
     */
    fun fetchFor(context: Context, base: String, places: List<Pair<Double, Double>>): Int {
        if (onPhone(context).isEmpty()) return 0
        val index = cached?.takeIf { System.currentTimeMillis() - it.first < 3_600_000 }?.second ?: offered(base).also { cached = System.currentTimeMillis() to it }
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val extra = JSONObject(p.getString("extra", "{}")!!)
        val keys = places.map { (lat, lon) -> localKey(lat, lon) }.filter { it in index.local }.toSet()
        var got = 0
        for (key in keys) {
            if (!current(context, key, index)) { getTile(context, base, key, index.local[key]!!.second); got++ }
            extra.put(key, System.currentTimeMillis())
        }
        p.edit().putString("extra", extra.toString()).apply()
        if (got > 0) load(context)
        return got
    }

    private fun current(context: Context, key: String, index: RoadIndex): Boolean {
        val shas = JSONObject(context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("local", "{}")!!)
        return File(tiles(context), "$key.gph").isFile && shas.optString(key) == index.local[key]?.second
    }

    /** Downloads one local tile, checks it and puts it in place. */
    private fun getTile(context: Context, base: String, key: String, sha: String) {
        val root = tiles(context)
        val d = MessageDigest.getInstance("SHA-256")
        val part = File(root, "$key.gph.part").apply { parentFile!!.mkdirs() }
        val c = fetch("${base}roads/tiles/$key.gph.gz")
        try {
            GZIPInputStream(DigestInputStream(c.inputStream.buffered(1 shl 16), d)).use { input -> part.outputStream().use { input.copyTo(it, 1 shl 16) } }
        } finally {
            c.disconnect()
        }
        if (d.digest().joinToString("") { "%02x".format(it) } != sha) {
            part.delete()
            error("A local road tile didn't download whole (the check didn't match); try again")
        }
        synchronized(this) {
            part.renameTo(File(root, "$key.gph"))
            val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            p.edit().putString("local", JSONObject(p.getString("local", "{}")!!).put(key, sha).toString()).apply()
        }
    }

    /** Takes a state's main roads off the phone, keeping tiles another state on the phone also has. */
    fun remove(context: Context, state: String) {
        synchronized(this) {
            val mine = names(context, state)
            val others = onPhone(context).keys.filter { it != state }.flatMap { names(context, it) }.toSet()
            for (n in mine - others) File(tiles(context), n).delete()
            marker(context, state).delete()
        }
        load(context)
    }

    private fun names(context: Context, st: String): Set<String> = runCatching {
        val a = JSONObject(marker(context, st).readText()).getJSONArray("tiles")
        List(a.length()) { a.getString(it) }.toSet()
    }.getOrDefault(emptySet())

    /** Reads a plain tar, giving each file's name and a stream of exactly its bytes. */
    private fun untar(input: InputStream, each: (String, InputStream) -> Unit) {
        val header = ByteArray(512)
        while (true) {
            if (input.readNBytesCompat(header) < 512 || header.all { it == 0.toByte() }) return
            val name = String(header, 0, 100).substringBefore('\u0000')
            val prefix = String(header, 345, 155).substringBefore('\u0000')
            val size = String(header, 124, 12).substringBefore('\u0000').trim().ifEmpty { "0" }.toLong(8)
            val type = header[156].toInt().toChar()
            val body = Bounded(input, size)
            if (type == '0' || type == '\u0000') each(if (prefix.isEmpty()) name else "$prefix/$name", body)
            body.skipRest()
            val pad = (512 - size % 512) % 512
            input.readNBytesCompat(ByteArray(pad.toInt()))
        }
    }

    private fun InputStream.readNBytesCompat(buf: ByteArray): Int {
        var n = 0
        while (n < buf.size) {
            val r = read(buf, n, buf.size - n)
            if (r < 0) break
            n += r
        }
        return n
    }

    /** At most [left] bytes of [inner]; closing it doesn't close [inner]. */
    private class Bounded(private val inner: InputStream, private var left: Long) : InputStream() {
        override fun read(): Int = if (left <= 0) -1 else inner.read().also { if (it >= 0) left-- }
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (left <= 0) return -1
            val r = inner.read(b, off, minOf(len.toLong(), left).toInt())
            if (r > 0) left -= r
            return r
        }
        fun skipRest() {
            val buf = ByteArray(1 shl 16)
            while (read(buf, 0, buf.size) > 0) Unit
        }
        override fun close() = Unit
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
