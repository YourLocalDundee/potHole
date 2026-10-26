package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.InputType
import android.widget.ArrayAdapter
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Spinner
import com.pothole.app.Ui.button
import com.pothole.app.Ui.column
import com.pothole.app.Ui.row
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.text
import java.io.File
import java.util.Locale

/**
 * Settings and state downloads (`SettingsView`, `DataView`): which price counts, deals you qualify for and your own
 * discounts, which every search then uses; and the states on the phone with their age and size, Update now with a timer
 * counting down to the next update on its own (then what the running one is doing), Add a state, the server they come
 * from, and Load a state file by hand. Rust downloads, checks and swaps the files (`Core.update`).
 */
class SettingsActivity : Activity() {
    private val bases = listOf("best" to "Best: sale price, my discounts and deals I qualify for", "sale" to "The menu's price", "regular" to "Regular price (ignore sales)")
    private val who = listOf("veteran" to "Veterans and military", "senior" to "Seniors", "first_time" to "First-time patients",
        "industry" to "Industry workers", "student" to "Students", "medical" to "Medical card holders")

    private class Discount(val storeId: Int, val brand: String, val pct: Double)

    private lateinit var basis: Spinner
    private lateinit var boxes: List<CheckBox>
    private lateinit var discountsText: android.widget.TextView
    private lateinit var statesText: android.widget.TextView
    private lateinit var status: android.widget.TextView
    private lateinit var timerText: android.widget.TextView
    private lateinit var updateText: android.widget.TextView
    private lateinit var server: EditText
    private var discounts = mutableListOf<Discount>()
    private var info: UpdateInfo? = null
    private val ticks = Handler(Looper.getMainLooper())
    private val tick = object : Runnable {
        override fun run() {
            showTimer()
            ticks.postDelayed(this, 1000)
        }
    }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        basis = Spinner(this).apply { adapter = ArrayAdapter(this@SettingsActivity, android.R.layout.simple_spinner_dropdown_item, bases.map { it.second }) }
        boxes = who.map { (_, label) -> CheckBox(this).apply { text = label } }
        discountsText = text()
        statesText = text()
        status = text()
        timerText = text()
        updateText = text()
        server = EditText(this).apply { inputType = InputType.TYPE_TEXT_VARIATION_URI; textSize = 14f }
        val body = column(
            text("Which price counts", 16f), basis,
            text("Deals I qualify for", 16f), *boxes.toTypedArray(),
            text("My discounts", 16f), discountsText,
            row(button("Add a discount") { addDiscount() }, button("Remove all") { discounts.clear(); showDiscounts() }),
            button("Save settings") { save() }, status,
            text("States on this phone", 16f), statesText,
            row(button("Update now") { update(emptyList()) }, button("Add a state") { addState() }),
            timerText, updateText,
            text("Updates from"), server,
            row(button("Save server") { saveServer() }, button("Load a state file") { pick() }),
        )
        // The page scrolls under the screens bar; only the outer column takes the system bars' room.
        body.fitsSystemWindows = false
        setContentView(column(screens()).apply { addView(ScrollView(this@SettingsActivity).apply { addView(body) }) })
        read(Core.profile(WireOut().u8(1).bytes()))
        showStates()
        showInfo(updateInfo())
    }

    override fun onResume() {
        super.onResume()
        ticks.post(tick)
    }

    override fun onPause() {
        super.onPause()
        ticks.removeCallbacks(tick)
    }

    private fun showInfo(r: Result<UpdateInfo>) {
        val i = r.getOrElse { updateText.text = it.message; return }
        info = i
        server.hint = i.minime
        if (!server.hasFocus()) server.setText(i.url)
        updateText.text = when {
            i.lastCheck == 0L -> "Not updated from the server yet."
            i.note.isNotEmpty() -> "Last try ${ago(i.lastCheck)}: ${i.note}" + if (i.lastOk > 0) "\nLast reached the server ${ago(i.lastOk)}." else ""
            else -> "Last updated ${ago(i.lastCheck)}."
        }
        showTimer()
    }

    /** Counts down to the next update on its own, or says what the running one is doing. */
    private fun showTimer() {
        val doing = updateProgress()
        val i = info
        timerText.text = when {
            doing.isNotEmpty() -> "Updating: $doing…"
            i == null -> ""
            else -> {
                val left = (i.next - System.currentTimeMillis()) / 1000
                if (i.lastCheck == 0L || left <= 0) "Next update on its own: as soon as the phone has a network"
                else String.format(Locale.US, "Next update on its own in %d:%02d:%02d", left / 3600, left / 60 % 60, left % 60)
            }
        }
    }

    private fun ago(ms: Long): String {
        val min = (System.currentTimeMillis() - ms) / 60_000
        return when {
            min < 1 -> "just now"
            min < 60 -> "$min min ago"
            min < 48 * 60 -> "${min / 60} h ago"
            else -> "${min / 1440} days ago"
        }
    }

    /** Updates every state on the phone, adding [add]; then shows what came of each. */
    private fun update(add: List<String>) {
        updateText.text = "Updating…"
        Ui.work.execute {
            val r = readUpdate(Core.update(updateRequest(true, add)))
            runOnUiThread {
                r.onFailure { updateText.text = it.message }.onSuccess { o ->
                    showStates()
                    showInfo(updateInfo())
                    val lines = o.results.map { s ->
                        when {
                            s.to != s.from -> String.format(Locale.US, "%s: update #%d to #%d, %s (%.1f MB)", s.state, s.from, s.to, s.how, s.downloaded / 1e6)
                            else -> "${s.state}: ${s.how}"
                        }
                    }
                    val head = if (!o.reached || o.note.isNotEmpty()) o.note else if (o.results.isEmpty()) "No states on the phone to update." else "Updated."
                    updateText.text = (listOf(head) + lines).joinToString("\n") +
                        if (o.alerts > 0) "\n${o.alerts} new alert${if (o.alerts == 1) "" else "s"} on the Saved screen." else ""
                }
            }
        }
    }

    /** The server's states not on the phone, to add one. */
    private fun addState() {
        updateText.text = "Asking the server which states it has…"
        Ui.work.execute {
            val r = readUpdate(Core.update(updateRequest(false)))
            val have = readStates(Core.states()).getOrDefault(emptyList()).map { it.state }.toSet()
            runOnUiThread {
                r.onFailure { updateText.text = it.message }.onSuccess { o ->
                    val choices = o.offered.filter { it.state !in have }
                    updateText.text = o.note
                    if (!o.reached) return@onSuccess
                    if (choices.isEmpty()) {
                        updateText.text = "Every state the server has is on the phone already."
                        return@onSuccess
                    }
                    val labels = choices.map { String.format(Locale.US, "%s (%.1f MB, data from %s)", it.state, it.bytes / 1e6, Ui.date(it.builtAt)) }
                    AlertDialog.Builder(this).setTitle("Add a state")
                        .setItems(labels.toTypedArray()) { _, i -> update(listOf(choices[i].state)) }
                        .setNegativeButton("Cancel", null).show()
                }
            }
        }
    }

    private fun saveServer() {
        showInfo(readUpdateInfo(Core.profile(WireOut().u8(22).text(server.text.toString()).bytes())))
        server.clearFocus()
        status.text = if (server.text.isBlank()) "Updates come from minime." else "Updates come from ${server.text}."
    }

    private fun read(bytes: ByteArray) {
        val r = answer(bytes).getOrElse { status.text = it.message; return }
        val b = r.text()
        basis.setSelection(bases.indexOfFirst { it.first == b }.coerceAtLeast(0))
        val elig = List(r.u32()) { r.text() }.toSet()
        who.forEachIndexed { i, (key, _) -> boxes[i].isChecked = key in elig }
        discounts = MutableList(r.u32()) { Discount(r.u32(), r.text(), r.f64()) }
        showDiscounts()
    }

    private fun showDiscounts() {
        discountsText.text = if (discounts.isEmpty()) "None" else discounts.joinToString("\n") { d ->
            String.format(Locale.US, "%s%% off %s%s", d.pct.toString().removeSuffix(".0"), if (d.brand.isEmpty()) "everything" else d.brand,
                if (d.storeId == 0) " at every store" else " at store ${d.storeId}")
        }
    }

    private fun addDiscount() {
        val pct = EditText(this).apply { hint = "Percent off"; inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL }
        val brand = EditText(this).apply { hint = "Brand (empty for every brand)" }
        val store = EditText(this).apply { hint = "Store id (empty for every store)"; inputType = InputType.TYPE_CLASS_NUMBER }
        AlertDialog.Builder(this).setTitle("A discount").setView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(pct)
            addView(brand)
            addView(store)
        }).setPositiveButton("Add") { _, _ ->
            val p = pct.text.toString().toDoubleOrNull() ?: return@setPositiveButton
            discounts.add(Discount(store.text.toString().toIntOrNull() ?: 0, brand.text.toString().trim(), p))
            showDiscounts()
        }.setNegativeButton("Cancel", null).show()
    }

    private fun save() {
        val w = WireOut().u8(2).text(bases[basis.selectedItemPosition].first)
        val elig = who.filterIndexed { i, _ -> boxes[i].isChecked }.map { it.first }
        w.u32(elig.size)
        elig.forEach(w::text)
        w.u32(discounts.size)
        for (d in discounts) w.u32(d.storeId).text(d.brand).f64(d.pct)
        read(Core.profile(w.bytes()))
        status.text = "Saved: searches use these now."
    }

    private fun showStates(how: String = "") {
        statesText.text = readStates(Core.states()).fold({ list ->
            if (list.isEmpty()) "None yet" else list.joinToString("\n") { k ->
                val age = (System.currentTimeMillis() - k.builtAt) / 3_600_000.0
                String.format(Locale.US, "%s: data from %s (%.0f h old), %,d MB, update #%d", k.state, Ui.date(k.builtAt), age, k.bytes / 1_000_000, k.seq)
            } + how
        }, { it.message ?: "" })
    }

    private fun pick() {
        val i = Intent(Intent.ACTION_OPEN_DOCUMENT).apply { addCategory(Intent.CATEGORY_OPENABLE); type = "*/*" }
        @Suppress("DEPRECATION")
        startActivityForResult(i, PICK)
    }

    @Deprecated("Framework Activity results")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(request, result, data)
        val uri = data?.data ?: return
        if (request != PICK || result != RESULT_OK) return
        statesText.text = "Loading the state file…"
        Ui.work.execute {
            val t = SystemClock.elapsedRealtime()
            // The bytes go to a file for Rust to check and keep; Kotlin doesn't read them.
            val tmp = File(cacheDir, "import.pack")
            contentResolver.openInputStream(uri)?.use { input -> tmp.outputStream().use { input.copyTo(it) } }
            val r = readStates(Core.importState(tmp.path))
            tmp.delete()
            val ms = SystemClock.elapsedRealtime() - t
            runOnUiThread { r.onFailure { statesText.text = it.message }.onSuccess { showStates("\nLoaded in $ms ms") } }
        }
    }

    private companion object {
        const val PICK = 1
    }
}
