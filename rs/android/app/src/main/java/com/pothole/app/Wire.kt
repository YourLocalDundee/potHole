package com.pothole.app

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** The bytes that cross to Rust (rs/crates/ffi/src/wire.rs): little-endian numbers, text as a length then UTF-8. */
class WireOut {
    private val out = ByteArrayOutputStream()
    private val buf = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN)

    fun u8(v: Int) = apply { out.write(v) }
    fun u32(v: Int) = apply { buf.clear(); buf.putInt(v); out.write(buf.array(), 0, 4) }
    fun i64(v: Long) = apply { buf.clear(); buf.putLong(v); out.write(buf.array(), 0, 8) }
    fun f64(v: Double) = apply { buf.clear(); buf.putDouble(v); out.write(buf.array(), 0, 8) }
    fun text(v: String) = apply { val b = v.toByteArray(Charsets.UTF_8); u32(b.size); out.write(b) }
    fun bytes(): ByteArray = out.toByteArray()
}

/** Reads an answer from Rust; [error] is its message when Rust says it failed. */
class WireIn(bytes: ByteArray) {
    private val b = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
    val error: String? = if (b.get().toInt() == 0) null else text()

    fun u8(): Int = b.get().toInt() and 0xFF
    fun u32(): Int = b.int
    fun i64(): Long = b.long
    fun f64(): Double = b.double
    fun text(): String {
        val n = b.int
        val s = String(b.array(), b.position(), n, Charsets.UTF_8)
        b.position(b.position() + n)
        return s
    }
}

/** An answer from Rust, or its error as a failure. */
fun answer(bytes: ByteArray): Result<WireIn> {
    val r = WireIn(bytes)
    return r.error?.let { Result.failure(Exception(it)) } ?: Result.success(r)
}

/** Adds an item at a store to the trip cart (Rust takes it from the last search, or the state file). */
fun addToCart(itemId: Long, tier: Int): Result<WireIn> = answer(Core.profile(WireOut().u8(3).i64(itemId).u32(tier).bytes()))

/** A state on the phone. */
data class Kept(val state: String, val seq: Long, val builtAt: Long, val bytes: Long)

fun readStates(answer: ByteArray): Result<List<Kept>> {
    val r = WireIn(answer)
    r.error?.let { return Result.failure(Exception(it)) }
    return Result.success(List(r.u32()) { Kept(r.text(), r.i64(), r.i64(), r.i64()) })
}

/** One result row, as Rust worked it out. */
data class Row(
    val name: String, val brand: String, val store: String, val city: String, val weightG: Double, val label: String,
    val price: Double, val effPrice: Double, val pricePerG: Double, val miles: Double, val source: String,
    val groupOffers: Int, val groupStores: Int, val itemId: Long, val tier: Int, val storeId: Int, val original: Double, val afterTax: Double,
    val typicalPerG: Double, val trust: Double, val license: String, val thc: Double, val thcUnit: String, val stock: Long,
    val reasons: String, val notes: String,
    /** Its store's drive minutes (NaN unless drive times were asked for). */
    val driveMin: Double,
    val type: String = "",
    /** The package's THC in mg (edibles, drinks, tinctures), and its price per 100 mg and the typical one nearby. */
    val thcMg: Double = Double.NaN, val per100: Double = Double.NaN, val typicalPer100: Double = Double.NaN,
)

/** A store's pin, coloured by Rust from its cheapest matching price per gram. */
class Pin(val id: Int, val lat: Double, val lon: Double, val name: String, val matches: Int, val argb: Int, val label: String)

/** A filter choice, how many offers it has, and its label when the value is an id (stores). */
class Choice(val value: String, val count: Int, val label: String)

class Found(
    val offers: Int, val stores: Int, val ms: Double, val squareMiles: Double, val rows: List<Row>, val pins: List<Pin>,
    /** Each filter list's choices, by the search's name for it (productTypes, forms, brands, stores, ...). */
    val facets: Map<String, List<Choice>>,
    /** What the search couldn't do ("Drive times not available: ..."). */
    val warnings: List<String>,
)

/** One filter's value, by the search's own filter names (rs/crates/search, `Filters`). */
sealed class Filter {
    class Texts(val values: List<String>) : Filter()
    class Number(val value: Double) : Filter()
    object Yes : Filter()
    class Numbers(val values: List<Double>) : Filter()
    class Ids(val values: List<Int>) : Filter()
    class Text(val value: String) : Filter()
}

/** Where to search: a pin, or whole shapes from [Core.shape] (each a list of longitude, latitude pairs). */
sealed class Area {
    class Point(val lat: Double, val lon: Double) : Area()
    class Shapes(val rings: List<List<DoubleArray>>) : Area()
    /** The whole state of the last search (a brand page). */
    object WholeState : Area()
}

/** What to search for. [minutes] grows the area by drive time (0 for none); [driveTimes] asks each store's. */
class Wants(
    val miles: Double, val nearest: Int, val group: Boolean, val text: String, val sort: String, val filters: Map<String, Filter>,
    val minutes: Double = 0.0, val driveTimes: Boolean = false,
)

/** A place to jump to: a label, a point, and a box (west, south, east, north; NaN when none). */
class Place(val label: String, val lat: Double, val lon: Double, val box: DoubleArray)

fun readPlaces(answer: ByteArray): Result<List<Place>> {
    val r = WireIn(answer)
    r.error?.let { return Result.failure(Exception(it)) }
    return Result.success(List(r.u32()) { Place(r.text(), r.f64(), r.f64(), doubleArrayOf(r.f64(), r.f64(), r.f64(), r.f64())) })
}

/** A ring Rust worked out (a whole shape or a pin's circle) with its square miles. */
class Ring(val squareMiles: Double, val points: List<DoubleArray>)

fun readRing(answer: ByteArray): Result<Ring> {
    val r = WireIn(answer)
    r.error?.let { return Result.failure(Exception(it)) }
    val sq = r.f64()
    return Result.success(Ring(sq, List(r.u32()) { doubleArrayOf(r.f64(), r.f64()) }))
}

fun ringRequest(points: List<DoubleArray>): ByteArray {
    val w = WireOut().u32(points.size)
    for (p in points) w.f64(p[0]).f64(p[1])
    return w.bytes()
}

object Search {
    /** Settings' "Show search step times": each search's step times come back as its last warning. */
    fun times(context: android.content.Context) =
        context.getSharedPreferences("search", android.content.Context.MODE_PRIVATE).getBoolean("times", false)

    fun setTimes(context: android.content.Context, on: Boolean) =
        context.getSharedPreferences("search", android.content.Context.MODE_PRIVATE).edit().putBoolean("times", on).apply()

    /** Read from Settings when the search screen comes back. */
    var withTimes = false

    fun request(state: String, area: Area, wants: Wants, limit: Int): ByteArray {
        val w = WireOut().text(state)
        when (area) {
            is Area.Point -> w.u8(0).f64(area.lat).f64(area.lon)
            is Area.WholeState -> w.u8(2)
            is Area.Shapes -> {
                w.u8(1).u32(area.rings.size)
                for (ring in area.rings) {
                    w.u32(ring.size)
                    for (p in ring) w.f64(p[0]).f64(p[1])
                }
            }
        }
        w.f64(wants.miles).u32(wants.nearest).u8(if (wants.group) 1 else 0).u32(limit).text(wants.text).text(wants.sort)
        w.u32(wants.filters.size)
        for ((name, f) in wants.filters) {
            w.text(name)
            when (f) {
                is Filter.Texts -> { w.u8(0).u32(f.values.size); f.values.forEach(w::text) }
                is Filter.Number -> w.u8(1).f64(f.value)
                Filter.Yes -> w.u8(2)
                is Filter.Numbers -> { w.u8(3).u32(f.values.size); f.values.forEach(w::f64) }
                is Filter.Ids -> { w.u8(4).u32(f.values.size); f.values.forEach(w::u32) }
                is Filter.Text -> w.u8(5).text(f.value)
            }
        }
        w.f64(wants.minutes).u8(if (wants.driveTimes) 1 else 0).u8(if (withTimes) 1 else 0)
        return w.bytes()
    }

    fun read(answer: ByteArray): Result<Found> {
        val r = WireIn(answer)
        r.error?.let { return Result.failure(Exception(it)) }
        val (offers, stores) = r.u32() to r.u32()
        val (ms, sq) = r.f64() to r.f64()
        val rows = List(r.u32()) {
            Row(
                r.text(), r.text(), r.text(), r.text(), r.f64(), r.text(), r.f64(), r.f64(), r.f64(), r.f64(), r.text(), r.u32(), r.u32(),
                r.i64(), r.u32(), r.u32(), r.f64(), r.f64(), r.f64(), r.f64(), r.text(), r.f64(), r.text(), r.i64(), r.text(), r.text(),
                r.f64(), r.text(), r.f64(), r.f64(), r.f64(),
            )
        }
        val pins = List(r.u32()) { Pin(r.u32(), r.f64(), r.f64(), r.text(), r.u32(), r.u32(), r.text()) }
        val facets = (0 until r.u32()).associate { r.text() to List(r.u32()) { Choice(r.text(), r.u32(), r.text()) } }
        val warnings = List(r.u32()) { r.text() }
        return Result.success(Found(offers, stores, ms, sq, rows, pins, facets, warnings))
    }
}
