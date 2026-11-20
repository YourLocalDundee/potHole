package com.pothole.app

import android.app.Activity
import android.os.Bundle
import android.text.Editable
import android.text.TextWatcher
import android.widget.CheckBox
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import com.pothole.app.Ui.column
import com.pothole.app.Ui.fill
import com.pothole.app.Ui.list
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.text

/**
 * Store deals (`DealsList`): every deal the searched stores offer, nearest store first, found by words in the title,
 * by kind, or open to everyone. Rust filters, orders and words them (`Core.deals`); a tap navigates to the store.
 */
class DealsActivity : Activity() {
    private class Deal(val store: String, val lat: Double, val lon: Double, val line: String)

    private val kinds = listOf("bogo" to "BOGO", "bundle" to "Bundle", "pct_off" to "% off", "dollar_off" to "$ off", "loyalty" to "Loyalty", "sale" to "Sale")
    private lateinit var words: EditText
    private lateinit var boxes: List<CheckBox>
    private lateinit var everyone: CheckBox
    private lateinit var status: android.widget.TextView
    private lateinit var lines: Ui.Lines
    private var deals: List<Deal> = emptyList()
    /** The home search for the deals ran (once per screen). */
    private var searchedHome = false

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        words = EditText(this).apply { hint = "Find a deal: carts, 28g, edibles ..." }
        fun chipBox(label: String) = with(Ui) { chip(CheckBox(this@DealsActivity).apply { text = label }) }.apply {
            @Suppress("UNCHECKED_CAST") val paint = tag as (Boolean) -> Unit
            setOnCheckedChangeListener { _, on -> paint(on); show() }
        }
        boxes = kinds.map { (_, label) -> chipBox(label) }
        everyone = chipBox("Open to everyone")
        val chips = with(Ui) { chips(boxes + everyone) }
        status = text()
        lines = Ui.Lines(this)
        val list = list(lines).apply { setOnItemClickListener { _, _, i, _ -> deals.getOrNull(i)?.let { if (!it.lat.isNaN()) Nav.one(this@DealsActivity, Nav.Place(0, it.store, it.lat, it.lon)) } } }
        setContentView(column(screens(), words, chips, status).apply { fill(list) })
        words.addTextChangedListener(object : TextWatcher {
            override fun afterTextChanged(s: Editable?) = show()
            override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
            override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
        })
    }

    override fun onResume() {
        super.onResume()
        show()
    }

    private fun show() {
        val req = WireOut().text(words.text.toString())
        val picked = kinds.filterIndexed { i, _ -> boxes[i].isChecked }.map { it.first }
        req.u32(picked.size)
        picked.forEach(req::text)
        req.u8(if (everyone.isChecked) 1 else 0)
        lines.clear()
        val r = answer(Core.deals(req.bytes())).getOrElse {
            deals = emptyList()
            // Nothing searched yet: the deals 25 miles around home, from a search run here (once).
            val home = HomeArea.home(this)
            if (home != null && !searchedHome) {
                searchedHome = true
                status.text = "Finding the deals around home…"
                Ui.work.execute {
                    Core.search(Search.request("", Area.Point(home.lat, home.lon), Wants(25.0, 0, false, "", "", emptyMap()), 50))
                    runOnUiThread { show() }
                }
            } else {
                status.text = if (home == null) "Search first, or set your home ZIP in Settings: the deals are the searched stores'." else it.message
            }
            return
        }
        val (total, stores, n) = Triple(r.u32(), r.u32(), r.u32())
        deals = List(n) {
            val (store, city) = r.text() to r.text()
            val miles = r.f64()
            val (lat, lon) = r.f64() to r.f64()
            val (title, kind, label, more, who, whenText, soon, source) = List(8) { r.text() }
            val line = listOf(
                title,
                listOf(kind, label).filter { it.isNotEmpty() }.joinToString(" · "),
                more,
                if (who.isEmpty()) "" else "For $who",
                listOf(whenText, soon).filter { it.isNotEmpty() }.joinToString(" · "),
                "$store${if (city.isEmpty()) "" else ", $city"} · ${miles} mi",
            ).filter { it.isNotEmpty() }.joinToString("\n")
            Deal(store, lat, lon, line)
        }
        status.text = if (total == 0) "The stores in this area list no deals." else "${deals.size} of $total deals at $stores stores, nearest first. Tap one to navigate."
        lines.addAll(deals.map { it.line })
    }

    private operator fun <T> List<T>.component6() = this[5]
    private operator fun <T> List<T>.component7() = this[6]
    private operator fun <T> List<T>.component8() = this[7]
}
