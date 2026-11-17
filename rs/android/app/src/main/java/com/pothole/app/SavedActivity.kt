package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Bundle
import com.pothole.app.Ui.button
import com.pothole.app.Ui.column
import com.pothole.app.Ui.dp
import com.pothole.app.Ui.fill
import com.pothole.app.Ui.list
import com.pothole.app.Ui.row
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.text

/**
 * Saved searches and their alerts (`SavedView`, `AlertsView`): run a saved search again, remove it, check the alerts
 * now (a new low, a drop, new matches, a new cheapest store), and read or clear them. Rust runs the searches and decides
 * what's new (`Core.profile`); after each state update they run on their own (`Core.update`).
 */
class SavedActivity : Activity() {
    private class SavedRow(val id: Int, val text: String)

    private lateinit var status: android.widget.TextView
    private lateinit var savedLines: Ui.Lines
    private lateinit var alertLines: Ui.Lines
    private var saved: List<SavedRow> = emptyList()
    private lateinit var savedList: android.widget.ListView

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        // Alerts found by an update in the background come as a notification.
        if (android.os.Build.VERSION.SDK_INT >= 33 && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 3)
        }
        status = text()
        savedLines = Ui.Lines(this)
        alertLines = Ui.Lines(this)
        savedList = list(savedLines).apply { setOnItemClickListener { _, _, i, _ -> this@SavedActivity.saved.getOrNull(i)?.let(::open) } }
        setContentView(column(screens(), text("Saved searches", 16f), status).apply {
            fill(savedList)
            addView(text("Alerts", 16f).apply { setPadding(0, dp(12), 0, 0) })
            addView(row(button("Check now") { check() }, button("Clear") { alerts(Core.profile(WireOut().u8(14).bytes())) }))
            addView(row(button("Today's digest") { digest(false) }, button("This week's digest") { digest(true) }))
            fill(list(alertLines))
        })
    }

    override fun onResume() {
        super.onResume()
        show(Core.profile(WireOut().u8(9).bytes()))
        alerts(Core.profile(WireOut().u8(13).bytes()))
    }

    private fun show(bytes: ByteArray) {
        val r = answer(bytes).getOrElse { status.text = it.message; return }
        val kinds = mapOf("new_low" to "alert on a new low", "drop" to "alert on a drop", "new_match" to "alert on new matches",
            "follow_cheapest" to "alert when the cheapest store changes")
        saved = List(r.u32()) {
            val id = r.u32()
            val (name, alert) = r.text() to r.text()
            val drop = r.f64()
            val best = r.f64()
            val created = r.i64()
            val alertText = kinds[alert]?.let { if (alert == "drop") "alert on a ${drop.toInt()}% drop" else it } ?: "no alert"
            SavedRow(id, "$name\n$alertText${if (best.isNaN()) "" else " · best so far ${Ui.money(best)}"} · saved ${Ui.date(created)}")
        }
        savedLines.clear()
        savedLines.addAll(saved.map { it.text })
        status.text = if (saved.isEmpty()) "Nothing saved yet: Save search on the Search screen." else "Tap a saved search to run it or remove it."
        // An empty list would still take half the screen from the alerts.
        savedList.visibility = if (saved.isEmpty()) android.view.View.GONE else android.view.View.VISIBLE
    }

    private fun alerts(bytes: ByteArray) {
        val r = answer(bytes).getOrElse { status.text = it.message; return }
        val list = List(r.u32()) {
            val (_, title, body) = Triple(r.text(), r.text(), r.text())
            "$title\n$body\n${Ui.date(r.i64())}"
        }
        alertLines.clear()
        alertLines.addAll(list.ifEmpty { listOf("No alerts.") })
    }

    private fun check() {
        status.text = "Checking…"
        Ui.work.execute {
            val r = answer(Core.profile(WireOut().u8(12).bytes()))
            runOnUiThread {
                status.text = r.fold({ val n = it.u32(); if (n == 0) "Nothing new." else "$n new alert${if (n > 1) "s" else ""}" }, { it.message })
                show(Core.profile(WireOut().u8(9).bytes()))
                alerts(Core.profile(WireOut().u8(13).bytes()))
            }
        }
    }

    /** Each saved search's best deals now and its alerts in the day or week (`buildDigest`, `digestText`). */
    private fun digest(weekly: Boolean) {
        status.text = "Making the digest…"
        Ui.work.execute {
            val r = answer(Core.profile(WireOut().u8(19).u8(if (weekly) 1 else 0).bytes()))
            runOnUiThread {
                val body = r.fold({ a ->
                    val out = StringBuilder()
                    repeat(a.u32()) {
                        out.append(a.text()).append('\n')
                        val deals = List(a.u32()) { a.text() }
                        val alerts = List(a.u32()) { a.text() }
                        alerts.forEach { out.append("• ").append(it).append('\n') }
                        if (deals.isNotEmpty()) out.append("Best deals now:\n")
                        deals.forEach { out.append("  - ").append(it).append('\n') }
                        if (deals.isEmpty() && alerts.isEmpty()) out.append("Nothing new.\n")
                        out.append('\n')
                    }
                    out.toString().ifBlank { "Nothing saved yet." }
                }, { it.message ?: "" })
                status.text = ""
                AlertDialog.Builder(this).setTitle(if (weekly) "potHole weekly digest" else "potHole daily digest")
                    .setMessage(body).setPositiveButton("Close", null).show()
            }
        }
    }

    private fun open(s: SavedRow) {
        AlertDialog.Builder(this).setTitle(s.text.substringBefore('\n')).setItems(arrayOf("Run it", "Remove it")) { _, i ->
            if (i == 0) {
                answer(Core.profile(WireOut().u8(11).u32(s.id).bytes())).onSuccess { r ->
                    val req = ByteArray(r.u32()) { r.u8().toByte() }
                    startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT).putExtra("request", req))
                }.onFailure { status.text = it.message }
            } else {
                show(Core.profile(WireOut().u8(10).u32(s.id).bytes()))
            }
        }.show()
    }
}
