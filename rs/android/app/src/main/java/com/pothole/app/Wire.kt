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

class Found(val offers: Int, val stores: Int, val ms: Double, val rows: List<Row>)

object Search {
    fun request(state: String, lat: Double, lon: Double, miles: Double, group: Boolean, limit: Int, text: String) =
        WireOut().text(state).f64(lat).f64(lon).f64(miles).u8(if (group) 1 else 0).u32(limit).text(text).bytes()

    fun read(answer: ByteArray): Result<Found> {
        val r = WireIn(answer)
        r.error?.let { return Result.failure(Exception(it)) }
        val (offers, stores, ms) = Triple(r.u32(), r.u32(), r.f64())
        val rows = List(r.u32()) {
            Row(r.text(), r.text(), r.text(), r.text(), r.f64(), r.text(), r.f64(), r.f64(), r.f64(), r.f64(), r.text(), r.u32(), r.u32())
        }
        return Result.success(Found(offers, stores, ms, rows))
    }
}
