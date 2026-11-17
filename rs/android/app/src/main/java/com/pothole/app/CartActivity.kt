package com.pothole.app

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.location.LocationManager
import android.net.Uri
import android.os.Bundle
import android.text.InputType
import android.widget.EditText
import com.pothole.app.Ui.button
import com.pothole.app.Ui.field
import com.pothole.app.Ui.stack
import com.pothole.app.Ui.column
import com.pothole.app.Ui.fill
import com.pothole.app.Ui.list
import com.pothole.app.Ui.row
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.text
import java.util.Calendar

/**
 * The trip cart (`CartPanel`, `BillTable`): items by store with each store's bill (subtotal, estimated tax, total, what
 * was paid, savings), the whole cart's bill, and where it goes over a state's purchase limits. Tap an item to tick it
 * off, hold it to take it out; tap a store to enter what its receipt said. Plan route works out the fastest order
 * through the stores with a window of times to leave so every store is open while you're there, and the cart then lists
 * its stores in that order (Rust: `trip`, `route`).
 */
class CartActivity : Activity() {
    /** A list line: a store's heading (its store id, index -1), or one of its items (its index). */
    private class Line(val index: Int, val storeId: Int, val text: String)

    private class Stop(val id: Int, val name: String, val lat: Double, val lon: Double, val allDone: Boolean)

    private lateinit var status: android.widget.TextView
    private lateinit var planText: android.widget.TextView
    private lateinit var perStop: EditText
    private lateinit var leaveAt: EditText
    private lateinit var lines: Ui.Lines
    private var shown: List<Line> = emptyList()
    private var stops: List<Stop> = emptyList()
    private var roadsFor: Set<Pair<Double, Double>> = emptySet()
    /** The planned trip's stops in order and its whole-trip link, once planned. */
    private var planned: List<Stop> = emptyList()
    private var tripLink: String? = null
    /** The planned trip split for Google Maps' limits: in its app (9 stops between) and in a browser (3). */
    private var appLinks: List<String> = emptyList()
    private var webLinks: List<String> = emptyList()

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        status = text()
        planText = text()
        // Labelled above, so a filled-in box still says what it is (the 15 used to stand alone).
        perStop = field("15", "15", InputType.TYPE_CLASS_NUMBER)
        leaveAt = field("14:30, or blank for now", "", InputType.TYPE_CLASS_DATETIME or InputType.TYPE_DATETIME_VARIATION_TIME)
        lines = Ui.Lines(this)
        val list = list(lines).apply {
            setOnItemClickListener { _, _, i, _ ->
                val l = shown.getOrNull(i) ?: return@setOnItemClickListener
                if (l.index >= 0) op(WireOut().u8(5).u32(l.index)) else askPaid(l.storeId)
            }
            setOnItemLongClickListener { _, _, i, _ ->
                shown.getOrNull(i)?.takeIf { it.index >= 0 }?.let { op(WireOut().u8(4).u32(it.index)) }
                true
            }
        }
        // The cart first (what's in it, the total, the limits), the trip's controls under it.
        setContentView(column(screens(), status).apply {
            fill(list)
            for (v in listOf(
                planText,
                row(stack(text("Minutes at each stop").apply { setTextColor(Ui.MUTED) }, perStop),
                    stack(text("Leave at").apply { setTextColor(Ui.MUTED) }, leaveAt)),
                row(button("Plan route") { plan(Double.NaN, Double.NaN, false) }, button("Next stop") { nextStop() }, button("Whole trip") { wholeTrip() }),
                row(button("Re-plan from here") { fromHere() }, button("Share route") { shareRoute() }),
                row(button("Finish trip") { finishTrip() }, button("Empty cart") { op(WireOut().u8(6)); clearPlan() }),
            )) addView(v)
        })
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
            val id = r.u32()
            val (store, city) = r.text() to r.text()
            val (lat, lon) = r.f64() to r.f64()
            val (sub, tax, rate) = Triple(r.f64(), r.f64(), r.f64())
            val (included, unknown) = (r.u8() == 1) to (r.u8() == 1)
            val (total, paid) = r.f64() to r.f64()
            val (sale, typical) = r.f64() to r.f64()
            val taxText = when {
                included -> "prices include tax"
                unknown -> "tax unknown"
                rate.isNaN() -> "tax ${Ui.money(tax)}"
                else -> "tax ${Ui.money(tax)} (${trim(rate)}%)"
            }
            val paidText = if (paid.isNaN()) "tap to enter paid" else "paid ${Ui.money(paid)}"
            val saved = listOfNotNull(
                if (sale > 0) "sales took off ${Ui.money(sale)}" else null,
                if (typical != 0.0) "${Ui.money(Math.abs(typical))} ${if (typical > 0) "under" else "over"} typical" else null,
            ).joinToString(", ")
            out.add(Line(-1, id, "$store${if (city.isEmpty()) "" else ", $city"}\n${Ui.money(sub)} + $taxText = ${Ui.money(total)} · $paidText" +
                if (saved.isEmpty()) "" else "\n$saved"))
            var allDone = true
            repeat(r.u32()) {
                val i = r.u32()
                val (name, size) = r.text() to r.text()
                val price = r.f64()
                val done = r.u8() == 1
                if (!done) allDone = false
                out.add(Line(i, id, "${if (done) "✓ " else "   "}$name $size  ${Ui.money(price)}"))
            }
            found.add(Stop(id, store, lat, lon, allDone))
        }
        val (sub, tax, total) = Triple(r.f64(), r.f64(), r.f64())
        val (paid, difference) = r.f64() to r.f64()
        val (sale, typical) = r.f64() to r.f64()
        val unknown = r.u8() == 1
        val warnings = List(r.u32()) { r.text() }
        shown = out
        stops = found
        // The stores' local road tiles, so the trip routes on the phone with no signal (Roads.fetchFor).
        val places = found.filter { !it.lat.isNaN() }.map { it.lat to it.lon }
        if (places.isNotEmpty() && places.toSet() != roadsFor) {
            roadsFor = places.toSet()
            val base = Roads.base()
            Ui.work.execute { runCatching { Roads.fetchFor(this, base, places) } }
        }
        // A plan for other stores than the cart's (one taken out, or one added since) would send you the wrong way.
        if (planned.isNotEmpty()) {
            val inCart = found.map { it.id }.toSet()
            val inPlan = planned.map { it.id }.toSet()
            if (inPlan.any { it !in inCart } || found.any { !it.allDone && it.id !in inPlan }) {
                clearPlan()
                planText.text = "The cart changed: plan the route again."
            }
        }
        lines.clear()
        lines.addAll(out.map { it.text })
        val items = out.count { it.index >= 0 }
        status.text = if (out.isEmpty()) "The cart is empty. Add items from a search or a product page."
        else buildString {
            append("$items item${if (items == 1) "" else "s"} at ${found.size} store${if (found.size == 1) "" else "s"}: ")
            append("${Ui.money(total)} with estimated tax (${Ui.money(sub)} + ${Ui.money(tax)})")
            if (unknown) append(", tax unknown at some stores")
            if (!paid.isNaN()) append("\nPaid ${Ui.money(paid)}, ${Ui.money(Math.abs(difference))} ${if (difference > 0) "more" else "less"} than planned")
            if (sale > 0) append("\nSales took off ${Ui.money(sale)}")
            if (typical != 0.0) append("\n${Ui.money(Math.abs(typical))} ${if (typical > 0) "under" else "over"} typical prices nearby")
            append("\nTap an item to tick it off, hold it to take it out; tap a store to enter what you paid.")
            warnings.forEach { append("\n⚠ $it") }
        }
    }

    private fun trim(x: Double) = if (x == Math.floor(x)) x.toLong().toString() else x.toString()

    /** What a store's receipt said (empty clears it). */
    private fun askPaid(storeId: Int) {
        val input = EditText(this).apply { inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL; hint = "Receipt total" }
        AlertDialog.Builder(this).setTitle("Paid at ${stops.firstOrNull { it.id == storeId }?.name ?: "this store"}").setView(input)
            .setPositiveButton("Save") { _, _ -> op(WireOut().u8(20).u32(storeId).f64(input.text.toString().toDoubleOrNull() ?: Double.NaN)) }
            .setNegativeButton("Cancel", null).show()
    }

    /** The time typed in Leave at, today (tomorrow when it's past); 0 for now. */
    private fun leaveAfter(): Long {
        val m = Regex("""(\d{1,2}):(\d{2})""").matchEntire(leaveAt.text.toString().trim()) ?: return 0
        val c = Calendar.getInstance().apply {
            set(Calendar.HOUR_OF_DAY, m.groupValues[1].toInt()); set(Calendar.MINUTE, m.groupValues[2].toInt())
            set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
        }
        if (c.timeInMillis < System.currentTimeMillis()) c.add(Calendar.DAY_OF_MONTH, 1)
        return c.timeInMillis
    }

    /** Plans the route (NaN start: the middle of the last search's area); [onlyLeft] plans the stores still to visit. */
    private fun plan(lat: Double, lon: Double, onlyLeft: Boolean) {
        val req = WireOut().f64(lat).f64(lon).u32(perStop.text.toString().toIntOrNull() ?: 15).i64(leaveAfter()).u8(if (onlyLeft) 1 else 0)
        planText.text = "Planning…"
        Ui.work.execute {
            val got = answer(Core.trip(req.bytes()))
            runOnUiThread {
                got.onSuccess { r -> showPlan(r) }.onFailure { planText.text = it.message; planned = emptyList(); tripLink = null }
                op(WireOut().u8(7))
            }
        }
    }

    private fun showPlan(r: WireIn) {
        val (min, miles) = r.f64() to r.f64()
        r.u8()
        val leave = r.text()
        r.u8()
        val problems = List(r.u32()) { r.text() }
        val found = mutableListOf<Stop>()
        val text = StringBuilder(String.format(java.util.Locale.US, "%.0f min, %.1f mi driving\n%s", min, miles, leave))
        repeat(r.u32()) { k ->
            val id = r.u32()
            val (name, city) = r.text() to r.text()
            val (lat, lon) = r.f64() to r.f64()
            val times = r.text()
            r.text()
            found.add(Stop(id, name, lat, lon, false))
            text.append("\n${k + 1}. $name${if (city.isEmpty()) "" else ", $city"}: $times")
        }
        tripLink = r.text()
        appLinks = List(r.u32()) { r.text() }
        webLinks = List(r.u32()) { r.text() }
        problems.forEach { text.append("\n⚠ $it") }
        planned = found
        planText.text = text
    }

    private fun clearPlan() {
        planned = emptyList()
        tripLink = null
        appLinks = emptyList()
        webLinks = emptyList()
        planText.text = ""
    }

    /** Re-plans the stores still to visit from where the phone is. */
    private fun fromHere() {
        if (checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.ACCESS_COARSE_LOCATION, Manifest.permission.ACCESS_FINE_LOCATION), LOCATE)
            return
        }
        val lm = getSystemService(LocationManager::class.java)
        val fix = lm.getProviders(true).mapNotNull { runCatching { lm.getLastKnownLocation(it) }.getOrNull() }.maxByOrNull { it.time }
            ?: run { planText.text = "No location yet: turn on location and try again"; return }
        leaveAt.setText("")
        plan(fix.latitude, fix.longitude, true)
    }

    override fun onRequestPermissionsResult(request: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(request, permissions, results)
        if (request == LOCATE && results.any { it == PackageManager.PERMISSION_GRANTED }) fromHere()
    }

    /** The first stop with something left to buy, in the planned order when there is one. */
    private fun next(): Stop? {
        val done = stops.filter { it.allDone }.map { it.id }.toSet()
        return (planned.ifEmpty { stops }).firstOrNull { it.id !in done && !it.lat.isNaN() }
    }

    private fun place(s: Stop) = Nav.Place(s.id, s.name, s.lat, s.lon)

    /** Directions to the next stop in the chosen map app (`Nav`). */
    private fun nextStop() {
        val s = next() ?: run { status.text = "Every stop is done"; return }
        Nav.one(this, place(s))
    }

    private fun hasGoogleMaps() = runCatching { packageManager.getPackageInfo(MAPS, 0); true }.getOrDefault(false)

    /** The planned trip's links for wherever they'll open: Google's app takes 9 stops between, a browser 3. */
    private fun links(app: Boolean) = (if (app) appLinks else webLinks).ifEmpty { listOfNotNull(tripLink) }

    /** The whole trip in the chosen map app (`Nav.trip`): the planned order, else the cart's; Google Maps by the
     *  planned links. */
    private fun wholeTrip() {
        val done = stops.filter { it.allDone }.map { it.id }.toSet()
        val left = (planned.ifEmpty { stops }).filter { it.id !in done && !it.lat.isNaN() }
        if (left.isEmpty()) return run { status.text = "Every stop is done" }
        Nav.trip(this, left.map(::place), next()?.let(::place)) { googleTrip() }
    }

    /** The whole trip in Google Maps: the planned route from its start (in parts when it has more stops than one link
     *  takes), else the stops in the cart's order. */
    private fun googleTrip() {
        val parts = links(hasGoogleMaps())
        if (parts.size == 1) return startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(parts[0])))
        if (parts.size > 1) {
            val labels = parts.indices.map { "Part ${it + 1} of ${parts.size}" }
            AlertDialog.Builder(this).setTitle("The trip is in ${parts.size} parts; each starts where the last ended")
                .setItems(labels.toTypedArray()) { _, i -> startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(parts[i]))) }
                .setNegativeButton("Cancel", null).show()
            return
        }
        val pts = stops.filter { !it.lat.isNaN() }
        if (pts.isEmpty()) return
        val last = pts.last()
        val waypoints = pts.dropLast(1).joinToString("|") { "${it.lat},${it.lon}" }
        val url = "https://www.google.com/maps/dir/?api=1&destination=${last.lat},${last.lon}&travelmode=driving" +
            if (waypoints.isEmpty()) "" else "&waypoints=${Uri.encode(waypoints)}"
        startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
    }

    /** Sends the planned trip's link (every part, numbered in order) through Android's share menu, so someone else can
     *  open the whole trip with every stop on their own phone. */
    private fun shareRoute() {
        val parts = links(true)
        if (parts.isEmpty()) return run { planText.text = "Plan the route first, then share it." }
        val stopsText = planned.mapIndexed { i, s -> "${i + 1}. ${s.name}" }.joinToString("\n")
        val body = if (parts.size == 1) "potHole trip:\n$stopsText\n\n${parts[0]}"
        else "potHole trip, in ${parts.size} parts (each starts where the last ended):\n$stopsText\n\n" +
            parts.mapIndexed { i, l -> "Part ${i + 1}: $l" }.joinToString("\n\n")
        val send = Intent(Intent.ACTION_SEND).apply { type = "text/plain"; putExtra(Intent.EXTRA_SUBJECT, "potHole trip"); putExtra(Intent.EXTRA_TEXT, body) }
        startActivity(Intent.createChooser(send, "Share route"))
    }

    private fun finishTrip() {
        AlertDialog.Builder(this).setTitle("Finish trip and save the bill?")
            .setMessage("The cart becomes a trip on the Trips screen, with each store's bill and what you paid.")
            .setPositiveButton("Finish") { _, _ ->
                answer(Core.profile(WireOut().u8(15).bytes())).fold(
                    { clearPlan(); startActivity(Intent(this, TripsActivity::class.java)) },
                    { status.text = it.message },
                )
            }.setNegativeButton("Cancel", null).show()
    }

    companion object {
        const val LOCATE = 2
        const val MAPS = "com.google.android.apps.maps"
    }
}
