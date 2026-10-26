package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.os.Bundle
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

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val id = intent.getLongExtra("item", 0)
        val head = text(size = 16f)
        status = text()
        val lines = Ui.Lines(this)
        val similar = text()
        val list = list(lines).apply { setOnItemClickListener { _, _, i, _ -> offers.getOrNull(i)?.let(::choose) } }
        setContentView(column(screens(), head, status,
            row(button("Add the cheapest") { offers.getOrNull(cheapest)?.let(::add) }, button("Add the closest") { offers.getOrNull(closest)?.let(::add) })).apply {
            fill(list)
            addView(similar)
        })
        val r = answer(Core.product(WireOut().i64(id).bytes())).getOrElse { status.text = it.message; return }
        val (name, brand, type, subtype, form, strain, thc) = List(7) { r.text() }
        val (store, city, link, _) = List(4) { r.text() }
        head.text = listOf(name, listOf(brand, type, subtype, form, strain, thc).filter { it.isNotEmpty() }.joinToString(" · "),
            "Opened from $store${if (city.isEmpty()) "" else ", $city"}", link).filter { it.isNotEmpty() }.joinToString("\n")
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

    private operator fun <T> List<T>.component6() = this[5]
    private operator fun <T> List<T>.component7() = this[6]
}
