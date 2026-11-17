package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.os.Bundle
import android.view.View
import android.widget.LinearLayout
import com.pothole.app.Ui.dp
import com.pothole.app.Ui.button
import com.pothole.app.Ui.column
import com.pothole.app.Ui.fill
import com.pothole.app.Ui.list
import com.pothole.app.Ui.row
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.text
import java.util.Locale

/**
 * The product page (`ProductPanel`): every store's price for the same product at any size, smallest size and cheapest
 * first, with how long each price has been tracked, its 30-day low and high and when a sale started; Add to trip,
 * Add the cheapest and Add the closest; and listings that might be the same product. All from Rust (`Core.product`).
 */
class ProductActivity : Activity() {
    private class Offer(
        val itemId: Long, val tier: Int, val store: String, val city: String, val miles: Double, val size: String, val weight: Double,
        val price: Double, val original: Double, val perG: Double, val problems: Int, val since: Long, val low: Double,
        val high: Double, val saleSince: Long,
    )

    private lateinit var status: android.widget.TextView
    private var offers: List<Offer> = emptyList()
    /** The cheapest and the closest offer at the opened size, as Rust picked them (-1 for none). */
    private var cheapest = -1
    private var closest = -1
    private var productName = ""
    private var brandName = ""

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val id = intent.getLongExtra("item", 0)
        // The name as the title; what it is and where it was opened from in plain text; the menu page as a button
        // (the raw address was a wall of bold green).
        val head = text(size = 18f)
        val details = text()
        var menuLink = ""
        val menuPage = button("Open the store's menu page") {
            if (menuLink.isNotEmpty()) runCatching { startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(menuLink))) }
        }
        status = text()
        val lines = Ui.Lines(this)
        val similar = text()
        val chart = HistoryChart(this)
        val history = text()
        val list = list(lines).apply { setOnItemClickListener { _, _, i, _ -> offers.getOrNull(i)?.let(::choose) } }
        setContentView(column(screens(), head, details, menuPage, status,
            row(button("Add the cheapest") { offers.getOrNull(cheapest)?.let(::add) }, button("Add the closest") { offers.getOrNull(closest)?.let(::add) }),
            row(button("Track this product") { trackProduct(id) }, button("Track this brand") { trackBrand() })).apply {
            addView(history)
            addView(chart, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(120)))
            fill(list)
            addView(similar)
        })
        val r = answer(Core.product(WireOut().i64(id).bytes())).getOrElse { status.text = it.message; return }
        val (name, brand, type, subtype, form, strain, thc) = List(7) { r.text() }
        val (store, city, link, _) = List(4) { r.text() }
        productName = name
        brandName = brand
        head.text = name
        details.text = listOf(listOf(brand, type, subtype, form, strain, thc).filter { it.isNotEmpty() }.joinToString(" · "),
            "Opened from $store${if (city.isEmpty()) "" else ", $city"}").filter { it.isNotEmpty() }.joinToString("\n")
        menuLink = link
        menuPage.visibility = if (link.isEmpty()) android.view.View.GONE else android.view.View.VISIBLE
        cheapest = r.u32()
        closest = r.u32()
        offers = List(r.u32()) {
            val (item, tier) = r.i64() to r.u32()
            r.u32() // the store's id
            Offer(item, tier, r.text(), r.text(), r.f64(), r.text(), r.f64(), r.f64(), r.f64(), r.f64(), r.u32(), r.i64(),
                r.f64(), r.f64(), r.i64())
        }
        lines.addAll(offers.map(::line))
        val stores = offers.map { it.store }.distinct().size
        status.text = "${offers.size} price${if (offers.size == 1) "" else "s"} at $stores store${if (stores == 1) "" else "s"}. Tap one to add it to the trip."
        val alike = List(r.u32()) { listOf(r.text(), r.text(), r.text(), String.format(Locale.US, "%.2f", r.f64()), r.text(), "${r.u32()} items") }
        similar.text = if (alike.isEmpty()) "" else "Might be the same product:\n" +
            alike.joinToString("\n") { a -> "· ${a[1]}${if (a[2].isEmpty()) "" else " (${a[2]})"}: ${a[4]}, ${a[5]}" }
        // The price history at this store: the chart draws the first size's, the line says each size's.
        val series = List(r.u32()) { r.text() to List(r.u32()) { Triple(r.i64(), r.f64(), r.u8()) } }
        history.text = "Price history here: " + series.joinToString("; ") { (size, pts) ->
            val changes = pts.size - 1
            "$size ${Ui.money(pts.lastOrNull()?.second ?: Double.NaN)}" + if (pts.isEmpty()) "" else
                ", tracked since ${Ui.date(pts.first().first)}, $changes change${if (changes == 1) "" else "s"}"
        }
        chart.points = series.firstOrNull()?.second.orEmpty().map { it.first to it.second }
        chart.visibility = if (chart.points.size < 2) View.GONE else View.VISIBLE
    }

    private fun line(o: Offer): String {
        val was = if (!o.original.isNaN() && o.original > o.price) " was ${Ui.money(o.original)}" else ""
        val perG = if (o.perG.isNaN()) "" else " · ${Ui.money(o.perG)}/g"
        val miles = if (o.miles.isNaN()) "" else " · ${o.miles} mi"
        val badges = listOfNotNull(
            if (o.since != Long.MIN_VALUE) "tracked since ${Ui.date(o.since)}" else null,
            if (!o.low.isNaN()) "30-day low ${Ui.money(o.low)}, high ${Ui.money(o.high)}" else null,
            if (o.saleSince != Long.MIN_VALUE) "on sale since ${Ui.date(o.saleSince)}" else null,
            if (o.problems > 0) "${o.problems} data problem${if (o.problems > 1) "s" else ""}" else null,
        ).joinToString(" · ")
        return "${o.size}  ${Ui.money(o.price)}$was$perG\n${o.store}${if (o.city.isEmpty()) "" else ", ${o.city}"}$miles" +
            if (badges.isEmpty()) "" else "\n$badges"
    }

    private fun choose(o: Offer) {
        AlertDialog.Builder(this).setTitle("${o.size} at ${o.store}").setMessage(Ui.money(o.price))
            .setPositiveButton("Add to trip") { _, _ -> add(o) }.setNegativeButton("Cancel", null).show()
    }

    private fun add(o: Offer) {
        status.text = addToCart(o.itemId, o.tier).fold({ "Added to the trip: ${o.size} at ${o.store}" }, { it.message })
    }

    /** A price tracker of this product at every store in its state, any size. */
    private fun trackProduct(id: Long) = Track.make(this, "Track this product", productName, { status.text = it }) { it.u8(2).i64(id) }

    /** A price tracker of the brand in every state on the phone. */
    private fun trackBrand() {
        if (brandName.isEmpty()) return run { status.text = "This listing doesn't say its brand" }
        Track.make(this, "Track $brandName", brandName, { status.text = it }) { it.u8(3).text(brandName) }
    }

    /** A price over time as a step line: each price holds until the next change, then to now. */
    class HistoryChart(context: Context) : View(context) {
        var points: List<Pair<Long, Double>> = emptyList()
        private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.rgb(47, 125, 79); strokeWidth = 5f; style = Paint.Style.STROKE }
        private val label = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.GRAY; textSize = 28f }

        override fun onDraw(canvas: Canvas) {
            if (points.size < 2) return
            val t0 = points.first().first
            val t1 = maxOf(System.currentTimeMillis(), points.last().first + 1)
            val lo = points.minOf { it.second }
            val hi = points.maxOf { it.second }
            val span = (hi - lo).takeIf { it > 0 } ?: 1.0
            val top = 34f
            fun x(t: Long) = ((t - t0).toDouble() / (t1 - t0) * (width - 1)).toFloat()
            fun y(v: Double) = top + (height - 1 - top) - ((v - lo) / span * (height - 1 - top)).toFloat()
            val path = Path()
            points.forEachIndexed { i, (t, v) ->
                if (i == 0) path.moveTo(x(t), y(v)) else { path.lineTo(x(t), y(points[i - 1].second)); path.lineTo(x(t), y(v)) }
            }
            path.lineTo(x(t1), y(points.last().second))
            canvas.drawPath(path, line)
            canvas.drawText("${Ui.money(lo)} to ${Ui.money(hi)}", 0f, 26f, label)
        }
    }

    private operator fun <T> List<T>.component6() = this[5]
    private operator fun <T> List<T>.component7() = this[6]
}
