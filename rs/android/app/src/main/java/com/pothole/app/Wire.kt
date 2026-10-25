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
    fun f64(v: Double) = apply { buf.clear(); buf.putDouble(v); out.write(buf.array(), 0, 8) }
    fun text(v: String) = apply { val b = v.toByteArray(Charsets.UTF_8); u32(b.size); out.write(b) }
    fun bytes(): ByteArray = out.toByteArray()
}

/** Reads an answer from Rust; [error] is its message when Rust says it failed. */
class WireIn(bytes: ByteArray) {
    private val b = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
    val error: String? = if (b.get().toInt() == 0) null else text()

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
    val groupOffers: Int, val groupStores: Int,
)

/** A store's pin, coloured by Rust from its cheapest matching price per gram. */
class Pin(val lat: Double, val lon: Double, val name: String, val matches: Int, val argb: Int, val label: String)

/** A filter choice and how many offers it has. */
class Choice(val value: String, val count: Int)

class Found(
    val offers: Int, val stores: Int, val ms: Double, val squareMiles: Double, val rows: List<Row>, val pins: List<Pin>,
    val types: List<Choice>, val strains: List<Choice>,
)

/** Where to search: a pin, or whole shapes from [Core.shape] (each a list of longitude, latitude pairs). */
sealed class Area {
    class Point(val lat: Double, val lon: Double) : Area()
    class Shapes(val rings: List<List<DoubleArray>>) : Area()
}

/** What to search for, as the filters set it. */
class Wants(
    val miles: Double, val nearest: Int, val group: Boolean, val text: String, val types: List<String>, val sizes: List<Double>,
    val strains: List<String>, val onSale: Boolean, val sort: String,
)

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
    fun request(state: String, area: Area, wants: Wants, limit: Int): ByteArray {
        val w = WireOut().text(state)
        when (area) {
            is Area.Point -> w.u8(0).f64(area.lat).f64(area.lon)
            is Area.Shapes -> {
                w.u8(1).u32(area.rings.size)
                for (ring in area.rings) {
                    w.u32(ring.size)
                    for (p in ring) w.f64(p[0]).f64(p[1])
                }
            }
        }
        w.f64(wants.miles).u32(wants.nearest).u8(if (wants.group) 1 else 0).u32(limit).text(wants.text)
        w.u32(wants.types.size).also { wants.types.forEach(w::text) }
        w.u32(wants.sizes.size).also { wants.sizes.forEach(w::f64) }
        w.u32(wants.strains.size).also { wants.strains.forEach(w::text) }
        return w.u8(if (wants.onSale) 1 else 0).text(wants.sort).bytes()
    }

    fun read(answer: ByteArray): Result<Found> {
        val r = WireIn(answer)
        r.error?.let { return Result.failure(Exception(it)) }
        val (offers, stores) = r.u32() to r.u32()
        val (ms, sq) = r.f64() to r.f64()
        val rows = List(r.u32()) {
            Row(r.text(), r.text(), r.text(), r.text(), r.f64(), r.text(), r.f64(), r.f64(), r.f64(), r.f64(), r.text(), r.u32(), r.u32())
        }
        val pins = List(r.u32()) { Pin(r.f64(), r.f64(), r.text(), r.u32(), r.u32(), r.text()) }
        val types = List(r.u32()) { Choice(r.text(), r.u32()) }
        val strains = List(r.u32()) { Choice(r.text(), r.u32()) }
        return Result.success(Found(offers, stores, ms, sq, rows, pins, types, strains))
    }
}
