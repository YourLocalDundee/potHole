package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.View
import android.widget.EditText
import android.widget.LinearLayout
import com.pothole.app.Ui.button
import com.pothole.app.Ui.column
import com.pothole.app.Ui.dp
import com.pothole.app.Ui.fill
import com.pothole.app.Ui.list
import com.pothole.app.Ui.row
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.text
import java.util.Locale

/** A tracker in the list ([readTrackers]). */
class TrackerRow(val id: Int, val name: String, val kind: String, val lastDay: Long, val listed: Int, val category: String, val change: Double)

fun readTrackers(bytes: ByteArray): Result<List<TrackerRow>> = answer(bytes).map { r ->
    List(r.u32()) { TrackerRow(r.u32(), r.text(), r.text(), r.i64(), r.u32(), r.text(), r.f64()) }
}

fun pctText(x: Double) = if (x.isNaN()) "no change yet" else String.format(Locale.US, "%+.1f%%", x)

/** The ways to make a tracker: they count in Rust off the screen's thread, then say so in [say]. */
object Track {
    /** Asks for a name, then makes the tracker from [what] (kind and what it covers, as `Core.trackers` op 2 takes). */
    fun make(activity: Activity, title: String, suggested: String, say: (String) -> Unit, what: (WireOut) -> Unit) {
        val name = EditText(activity).apply { hint = "Name"; setText(suggested) }
        AlertDialog.Builder(activity).setTitle(title).setView(name).setPositiveButton("Track") { _, _ ->
            val w = WireOut().u8(2).text(name.text.toString())
            what(w)
            w.u32(0)
            run(activity, w.bytes(), say)
        }.setNegativeButton("Cancel", null).show()
    }

    /** Adds a store to a store list: a new one, or one the phone has. */
    fun addStore(activity: Activity, storeId: Int, storeName: String, say: (String) -> Unit) {
        val lists = readTrackers(Core.trackers(WireOut().u8(1).bytes())).getOrDefault(emptyList()).filter { it.kind == "stores" }
        val add = { list: Int -> run(activity, WireOut().u8(8).u32(list).u32(storeId).bytes(), say, "$storeName added") }
        if (lists.isEmpty()) return add(0)
        AlertDialog.Builder(activity).setTitle("Add $storeName to")
            .setItems((lists.map { it.name } + "A new store list").toTypedArray()) { _, i -> add(lists.getOrNull(i)?.id ?: 0) }
            .setNegativeButton("Cancel", null).show()
    }

    private fun run(activity: Activity, request: ByteArray, say: (String) -> Unit, done: String = "Tracking it: see Reports, Price trackers") {
        say("Counting the tracker's prices…")
        Ui.work.execute {
            val r = readTrackers(Core.trackers(request))
            activity.runOnUiThread { say(r.fold({ done }, { it.message ?: "" })) }
        }
    }
}

/**
 * Price trackers (PLAN-REWRITE.md "Price trackers (Reports)"): the phone's trackers, each with its biggest category move
 * since its baseline. They're made from the Search screen (Track this area, a store's pin: Add to store list) and a
 * product's page (Track this product or brand), and counted again after every state update. A tap opens one.
 */
class TrackersActivity : Activity() {
    private lateinit var status: android.widget.TextView
    private lateinit var lines: Ui.Lines
    private var shown: List<TrackerRow> = emptyList()

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        status = text()
        lines = Ui.Lines(this)
        val list = list(lines).apply {
            setOnItemClickListener { _, _, i, _ ->
                shown.getOrNull(i)?.let { startActivity(Intent(this@TrackersActivity, TrackerActivity::class.java).putExtra("id", it.id)) }
            }
            setOnItemLongClickListener { _, _, i, _ ->
                shown.getOrNull(i)?.let { t ->
                    AlertDialog.Builder(this@TrackersActivity).setTitle("Remove ${t.name}?").setMessage("Its history goes too.")
                        .setPositiveButton("Remove") { _, _ -> show(Core.trackers(WireOut().u8(4).u32(t.id).bytes())) }
                        .setNegativeButton("Cancel", null).show()
                }
                true
            }
        }
        setContentView(column(screens(), row(button("Count them again") { recount() }), status).apply { fill(list) })
    }

    override fun onResume() {
        super.onResume()
        show(Core.trackers(WireOut().u8(1).bytes()))
    }

    private fun show(bytes: ByteArray) {
        val r = readTrackers(bytes).getOrElse { status.text = it.message; return }
        shown = r
        lines.clear()
        lines.addAll(r.map { t ->
            val kind = mapOf("area" to "area", "stores" to "store list", "product" to "product", "brand" to "brand")[t.kind] ?: t.kind
            val move = if (t.category.isEmpty()) "no change yet" else "${t.category} ${pctText(t.change)} since its baseline"
            String.format(Locale.US, "%s (%s)\n%s · %,d prices · counted %s", t.name, kind, move, t.listed, if (t.lastDay == 0L) "never" else Ui.date(t.lastDay))
        })
        status.text = if (r.isEmpty()) "No price trackers yet. Make one on the Search screen (Track this area, or a store's pin) or a product's page."
        else "Tap a tracker to open it; hold it to remove it. They count again after every state update."
    }

    private fun recount() {
        status.text = "Counting…"
        Ui.work.execute {
            val r = Core.trackers(WireOut().u8(6).bytes())
            runOnUiThread { show(r) }
        }
    }
}

/**
 * One price tracker: each category up or down against its baseline with the percent, its typical price over time
 * (the chart, for the category tapped), the stores ranked by how much they rose or dropped, and the fake sales found.
 * Tapping a category or a store lists its items, the biggest change first.
 */
class TrackerActivity : Activity() {
    private class Category(val name: String, val unit: String, val points: List<Pair<Long, Double>>, val baseline: Double)
    /** A list line: a category's index, a store's id (as -id - 1), or nothing. */
    private class Line(val text: String, val category: Int = -1, val store: Int = 0)

    private lateinit var status: android.widget.TextView
    private lateinit var chart: ReportsActivity.Chart
    private lateinit var chartText: android.widget.TextView
    private lateinit var lines: Ui.Lines
    private var shown: List<Line> = emptyList()
    private var categories: List<Category> = emptyList()
    private var id = 0

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        id = intent.getIntExtra("id", 0)
        status = text()
        chart = ReportsActivity.Chart(this)
        chartText = text()
        lines = Ui.Lines(this)
        val list = list(lines).apply {
            setOnItemClickListener { _, _, i, _ ->
                val l = shown.getOrNull(i) ?: return@setOnItemClickListener
                when {
                    l.category >= 0 -> { draw(categories[l.category]); items(0, categories[l.category].name) }
                    l.store > 0 -> items(l.store, "")
                }
            }
        }
        setContentView(column(screens(),
            row(button("Reset baseline") { show(Core.trackers(WireOut().u8(5).u32(id).bytes())) }, button("All trackers") { finish() }),
            status, chartText).apply {
            addView(chart, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(140)))
            fill(list)
        })
        show(Core.trackers(WireOut().u8(3).u32(id).bytes()))
    }

    private fun show(bytes: ByteArray) {
        val r = answer(bytes).getOrElse { status.text = it.message; return }
        val (name, kind) = r.text() to r.text()
        val (made, baseline, last) = Triple(r.i64(), r.i64(), r.i64())
        val out = mutableListOf<Line>()
        val cats = mutableListOf<Category>()
        out.add(Line("CATEGORIES, against the baseline of ${Ui.date(baseline)} (tap one for its chart and items)"))
        repeat(r.u32()) {
            val (cat, unit) = r.text() to r.text()
            val (now, then, change, cheapest) = List(4) { r.f64() }
            val (listed, stock, sale, fake) = List(4) { r.u32() }
            val points = List(r.u32()) { r.i64() to r.f64() }
            cats.add(Category(cat, unit, points, then))
            val fakes = if (fake > 0) String.format(Locale.US, ", %,d fake", fake) else ""
            out.add(Line(String.format(Locale.US, "%s: typical %s%s, %s (was %s) · cheapest %s%s\n%,d listed, %,d in stock, %,d on sale%s",
                cat, Ui.money(now), unit, pctText(change), Ui.money(then), Ui.money(cheapest), unit, listed, stock, sale, fakes), category = cats.size - 1))
        }
        val stores = r.u32()
        if (stores > 0) out.add(Line("STORES, the biggest rise first (tap one for its items)"))
        repeat(stores) {
            val sid = r.u32()
            val (store, city) = r.text() to r.text()
            val change = r.f64()
            val n = r.u32()
            out.add(Line(String.format(Locale.US, "%s%s: %s · %,d prices", store, if (city.isEmpty()) "" else ", $city", pctText(change), n), store = sid))
        }
        val fakes = List(r.u32()) { r.text() }
        if (fakes.isNotEmpty()) {
            out.add(Line("FAKE SALES (the \"was\" price is above the regular price of the last 45 days)"))
            fakes.forEach { out.add(Line(it)) }
        }
        categories = cats
        shown = out
        lines.clear()
        lines.addAll(out.map { it.text })
        title = name
        val kindText = mapOf("area" to "An area", "stores" to "A store list", "product" to "A product", "brand" to "A brand")[kind] ?: kind
        status.text = "$name: $kindText, tracked since ${Ui.date(made)}; counted ${if (last == 0L) "never" else Ui.date(last)}"
        cats.firstOrNull()?.let(::draw) ?: run { chart.visibility = View.GONE }
    }

    /** A category's typical price by day as an index, 100 at the baseline. */
    private fun draw(c: Category) {
        val base = c.baseline.takeIf { it > 0 } ?: c.points.lastOrNull()?.second ?: return
        chart.points = c.points.map { (_, v) -> (v / base * 100).let { it to it } }
        chart.visibility = if (chart.points.size < 2) View.GONE else View.VISIBLE
        chart.invalidate()
        chartText.text = "Chart: ${c.name}, typical price ${c.unit.trim()} by day, 100 at the baseline"
    }

    /** The items at a store (id, or 0) or in a category (or ""), the biggest change first. */
    private fun items(store: Int, category: String) {
        status.text = "Listing its items…"
        Ui.work.execute {
            val got = answer(Core.trackers(WireOut().u8(7).u32(id).u32(store).text(category).bytes()))
            runOnUiThread {
                got.onFailure { status.text = it.message }.onSuccess { r ->
                    val rows = List(r.u32()) {
                        val (name, at, cat, unit) = List(4) { r.text() }
                        val (now, then, change) = Triple(r.f64(), r.f64(), r.f64())
                        String.format(Locale.US, "%s (%s) at %s: %s%s, %s", name, cat, at, Ui.money(now), unit,
                            if (then.isNaN()) "new since the baseline" else "was ${Ui.money(then)}, ${pctText(change)}")
                    }
                    status.text = ""
                    AlertDialog.Builder(this).setTitle(if (category.isNotEmpty()) category else "Its items")
                        .setItems(rows.ifEmpty { listOf("Nothing here now") }.toTypedArray(), null)
                        .setPositiveButton("Close", null).show()
                }
            }
        }
    }

    companion object {
        fun open(context: Context, id: Int) = context.startActivity(Intent(context, TrackerActivity::class.java).putExtra("id", id))
    }
}
