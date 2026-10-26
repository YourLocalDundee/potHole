package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.os.Bundle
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
 * discounts, which every search then uses; and the states on the phone with their age and size. Downloads from minime,
 * the Update now button and its timer come with milestone 12; until then a state file is loaded by hand.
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
    private var discounts = mutableListOf<Discount>()

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        basis = Spinner(this).apply { adapter = ArrayAdapter(this@SettingsActivity, android.R.layout.simple_spinner_dropdown_item, bases.map { it.second }) }
        boxes = who.map { (_, label) -> CheckBox(this).apply { text = label } }
        discountsText = text()
        statesText = text()
        status = text()
        val body = column(
            text("Which price counts", 16f), basis,
            text("Deals I qualify for", 16f), *boxes.toTypedArray(),
            text("My discounts", 16f), discountsText,
            row(button("Add a discount") { addDiscount() }, button("Remove all") { discounts.clear(); showDiscounts() }),
            button("Save settings") { save() }, status,
            text("States on this phone", 16f), statesText,
            row(button("Load a state file") { pick() }),
            text("Updates from minime (the Update now button and its timer) come with the next part of the plan; state files load by hand until then."),
        )
        // The page scrolls under the screens bar; only the outer column takes the system bars' room.
        body.fitsSystemWindows = false
        setContentView(column(screens()).apply { addView(ScrollView(this@SettingsActivity).apply { addView(body) }) })
        read(Core.profile(WireOut().u8(1).bytes()))
        showStates()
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
