package com.pothole.app

import android.app.Activity
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.os.Bundle
import android.view.View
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

/**
 * Reports (`StatsView`, `/api/stats`, `/api/price-index`): the price trend by category for the state or the US, potHole's
 * median eighth against WeedBuddy's, median prices by size for the state and its cities, price changes by weekday,
 * every state's program and store count, and the newest store changes. Rust works them out from the state file
 * (`Core.reports`); the chart only draws the points it gives.
 */
class ReportsActivity : Activity() {
    private lateinit var status: android.widget.TextView
    private lateinit var chart: Chart
    private lateinit var lines: Ui.Lines

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        status = text()
        chart = Chart(this)
        lines = Ui.Lines(this)
        setContentView(column(screens(),
            row(button("This state") { show(0) }, button("Whole US") { show(1) }, button("Price trackers") { startActivity(android.content.Intent(this, TrackersActivity::class.java)) }),
            status).apply {
            addView(chart, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(190)).apply { setMargins(0, dp(8), 0, dp(4)) })
            fill(list(lines))
        })
        show(0)
    }

    private fun show(us: Int) {
        val r = answer(Core.reports(WireOut().u8(us).bytes())).getOrElse { status.text = it.message; return }
        val out = mutableListOf<String>()
        val where = r.text()
        val start = r.text()
        out.add("# Price trend, $where${if (start.isEmpty()) ": no days worked out yet" else " since $start (the line starts at 100)"}")
        var allPoints: List<Pair<Double, Double>> = emptyList()
        repeat(r.u32()) {
            val name = r.text()
            val items = r.u32()
            val (c7, c30, since, shelf) = List(4) { r.f64() }
            val (up, down) = r.u32() to r.u32()
            val points = List(r.u32()) { Triple(r.text(), r.f64(), r.f64()) }
            if (name == "All") allPoints = points.map { it.second to it.third }
            fun pct(x: Double) = String.format(Locale.US, "%+.1f%%", x)
            out.add(String.format(Locale.US, "%s (%,d prices): 7 days %s, 30 days %s, since the start %s (regular price %s); last 7 days %,d up, %,d down",
                name, items, pct(c7), pct(c30), pct(since), pct(shelf), up, down))
        }
        chart.points = allPoints
        chart.visibility = if (allPoints.size < 2) View.GONE else View.VISIBLE
        chart.invalidate()

        val medians = List(r.u32()) { listOf(r.text(), r.text(), r.f64(), r.f64(), r.u32(), r.u32()) }
        val compare = List(r.u32()) { listOf(r.text(), r.f64(), r.i64(), r.text(), r.f64(), r.u32(), r.u32()) }
        if (compare.isNotEmpty()) {
            out.add("# Median eighth: potHole against WeedBuddy (CC BY 4.0)")
            for (c in compare) {
                out.add(String.format(Locale.US, "%s: ours %s from %,d prices at %d stores; WeedBuddy %s%s as of %s",
                    (c[0] as String).ifEmpty { "Whole state" }, Ui.money(c[4] as Double), c[5], c[6], Ui.money(c[1] as Double),
                    if ((c[2] as Long) >= 0) " from ${c[2]} prices" else "", c[3]))
            }
        }
        if (medians.isNotEmpty()) {
            out.add("# Typical price per gram (median)")
            var place = "?"
            for (m in medians) {
                val city = (m[0] as String).ifEmpty { "Whole state" }
                if (city != place) { out.add("# $city"); place = city }
                out.add(String.format(Locale.US, "    %s %s g: %s/g (%,d prices, %d stores)", m[1], m[2], Ui.money(m[3] as Double), m[4], m[5]))
            }
        }
        val days = listOf("Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday")
        val weekdays = List(r.u32()) { listOf(r.u32(), r.u32(), r.u32(), r.u32(), r.f64()) }
        val (since, changes) = r.i64() to r.i64()
        if (weekdays.isNotEmpty()) {
            out.add(String.format(Locale.US, "PRICE CHANGES BY WEEKDAY (%,d changes since %s)", changes, Ui.date(since)))
            for (w in weekdays) {
                val avg = w[4] as Double
                out.add(String.format(Locale.US, "%s: %,d drops, %,d rises, %,d sales started%s", days[w[0] as Int], w[1], w[2], w[3],
                    if (avg.isNaN()) "" else String.format(Locale.US, ", average change %+.1f%%", avg)))
            }
        }
        val asOf = r.text()
        out.add("# State programs (as of $asOf; laws change, check the state's own site)")
        repeat(r.u32()) {
            val (code, name, program, note) = List(4) { r.text() }
            val stores = r.u32()
            out.add("$name ($code): $program${if (note.isEmpty()) "" else ", $note"}${if (stores > 0) String.format(Locale.US, " · %,d stores loaded", stores) else ""}")
        }
        out.add("# Newest store changes")
        repeat(r.u32()) {
            val (kind, detail) = r.text() to r.text()
            val at = r.i64()
            val (store, city) = r.text() to r.text()
            out.add("${Ui.date(at)}: $store${if (city.isEmpty()) "" else ", $city"} $kind${if (detail.isEmpty()) "" else ": $detail"}")
        }
        status.text = "Reports for $where"
        lines.clear()
        lines.addAll(out)
    }

    /** The trend's index for every category together: paid in green, the regular price in grey, 100 dashed. */
    class Chart(context: Context) : View(context) {
        var points: List<Pair<Double, Double>> = emptyList()
        private val paid = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.rgb(47, 125, 79); strokeWidth = 5f; style = Paint.Style.STROKE }
        private val shelf = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.GRAY; strokeWidth = 3f; style = Paint.Style.STROKE }
        private val base = Paint().apply { color = Color.DKGRAY; strokeWidth = 2f; pathEffect = android.graphics.DashPathEffect(floatArrayOf(10f, 10f), 0f) }

        private val label = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.GRAY; textSize = 28f }

        /**
         * Room above and below, the top, 100 and bottom values written at the left, and at least 95 to 105 shown, so
         * a 3% move doesn't look like a crash. Under it: what each line is.
         */
        override fun onDraw(canvas: Canvas) {
            if (points.size < 2) return
            val values = points.flatMap { listOf(it.first, it.second) } + 100.0
            val lo = minOf(values.min(), 95.0)
            val hi = maxOf(values.max(), 105.0)
            val span = hi - lo
            val (left, top, bottom) = Triple(label.measureText("100.0") + 12f, 16f, height - 44f)
            fun x(i: Int) = left + i * (width - 1f - left) / (points.size - 1)
            fun y(v: Double) = bottom - ((v - lo) / span * (bottom - top)).toFloat()
            for (v in listOf(hi, 100.0, lo)) canvas.drawText(String.format(java.util.Locale.US, "%.0f", v), 0f, y(v) + 10f, label)
            canvas.drawLine(left, y(100.0), width.toFloat(), y(100.0), base)
            for ((regular, paint) in listOf(true to shelf, false to paid)) {
                val path = Path()
                points.forEachIndexed { i, p ->
                    val v = if (regular) p.second else p.first
                    if (i == 0) path.moveTo(x(i), y(v)) else path.lineTo(x(i), y(v))
                }
                canvas.drawPath(path, paint)
            }
            canvas.drawText("green: prices paid · grey: regular prices · dashed: 100", left, height - 8f, label)
        }
    }
}
