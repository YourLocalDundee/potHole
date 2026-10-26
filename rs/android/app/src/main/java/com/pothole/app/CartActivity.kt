package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import com.pothole.app.Ui.button
import com.pothole.app.Ui.column
import com.pothole.app.Ui.fill
import com.pothole.app.Ui.list
import com.pothole.app.Ui.navigate
import com.pothole.app.Ui.row
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.text

/**
 * The trip cart (`CartPanel`): items by store with each store's subtotal and after tax, the total, and where the cart
 * goes over a state's purchase limits (Rust, `trip::limits`). Tap an item to tick it off on the way, hold it to take it
 * out; Navigate to the next stop, open the whole trip in Maps, or finish the trip and save its bill. Planning the
 * fastest order and drive times comes with `route` (milestone 11).
 */
class CartActivity : Activity() {
    /** A list line: a store's heading (index -1) or one of its items. */
    private class Line(val index: Int, val text: String)

    private class Stop(val name: String, val lat: Double, val lon: Double, val allDone: Boolean)

    private lateinit var status: android.widget.TextView
    private lateinit var lines: Ui.Lines
    private var shown: List<Line> = emptyList()
    private var stops: List<Stop> = emptyList()

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        status = text()
        lines = Ui.Lines(this)
        val list = list(lines).apply {
            setOnItemClickListener { _, _, i, _ -> shown.getOrNull(i)?.takeIf { it.index >= 0 }?.let { op(WireOut().u8(5).u32(it.index)) } }
            setOnItemLongClickListener { _, _, i, _ ->
                shown.getOrNull(i)?.takeIf { it.index >= 0 }?.let { op(WireOut().u8(4).u32(it.index)) }
                true
            }
        }
        setContentView(column(screens(),
            row(button("Next stop") { nextStop() }, button("Whole trip in Maps") { wholeTrip() }),
            row(button("Finish trip") { finishTrip() }, button("Empty cart") { op(WireOut().u8(6)) }),
            status).apply { fill(list) })
    }

    override fun onResume() {
        super.onResume()
        op(WireOut().u8(7))
    }

    private fun op(req: WireOut) {
        val r = answer(Core.profile(req.bytes())).getOrElse { status.text = it.message; return }
        val out = mutableListOf<Line>()
        val found = mutableListOf<Stop>()
        repeat(r.u32()) {
            val (store, city) = r.text() to r.text()
            val (lat, lon) = r.f64() to r.f64()
            val (sub, taxed) = r.f64() to r.f64()
            out.add(Line(-1, "$store${if (city.isEmpty()) "" else ", $city"}: ${Ui.money(sub)}, about ${Ui.money(taxed)} after tax"))
            var allDone = true
            repeat(r.u32()) {
                val i = r.u32()
                val (name, size) = r.text() to r.text()
                val price = r.f64()
                val done = r.u8() == 1
                if (!done) allDone = false
                out.add(Line(i, "${if (done) "✓ " else "   "}$name $size  ${Ui.money(price)}"))
            }
            found.add(Stop(store, lat, lon, allDone))
        }
        val (total, taxed) = r.f64() to r.f64()
        val warnings = List(r.u32()) { r.text() }
        shown = out
        stops = found
        lines.clear()
        lines.addAll(out.map { it.text })
        status.text = if (out.isEmpty()) "The cart is empty. Add items from a search or a product page."
        else "Total ${Ui.money(total)}, about ${Ui.money(taxed)} after tax. Tap an item to tick it off, hold it to take it out." +
            warnings.joinToString("") { "\n⚠ $it" }
    }

    /** Directions to the first stop with something left to buy. */
    private fun nextStop() {
        val s = stops.firstOrNull { !it.allDone && !it.lat.isNaN() } ?: run { status.text = "Every stop is done"; return }
        navigate(s.lat, s.lon)
    }

    /** The stops in Maps, in the cart's order: the last one the destination, the rest waypoints. */
    private fun wholeTrip() {
        val pts = stops.filter { !it.lat.isNaN() }
        if (pts.isEmpty()) return
        val last = pts.last()
        val waypoints = pts.dropLast(1).joinToString("|") { "${it.lat},${it.lon}" }
        val url = "https://www.google.com/maps/dir/?api=1&destination=${last.lat},${last.lon}&travelmode=driving" +
            if (waypoints.isEmpty()) "" else "&waypoints=${Uri.encode(waypoints)}"
        startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
    }

    private fun finishTrip() {
        AlertDialog.Builder(this).setTitle("Finish trip and save the bill?")
            .setMessage("The cart becomes a trip on the Trips screen, where you can fill in what you paid.")
            .setPositiveButton("Finish") { _, _ ->
                answer(Core.profile(WireOut().u8(15).bytes())).fold(
                    { startActivity(Intent(this, TripsActivity::class.java)) },
                    { status.text = it.message },
                )
            }.setNegativeButton("Cancel", null).show()
    }
}
