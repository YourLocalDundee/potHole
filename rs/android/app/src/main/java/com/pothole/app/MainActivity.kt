package com.pothole.app

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.os.SystemClock
import android.text.InputType
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.TextView
import java.io.File
import java.util.Locale
import java.util.concurrent.Executors

/**
 * Milestone 8's screen (PLAN-REWRITE.md): load a state file, search around a pin, and list the rows Rust gives back.
 * Kotlin only lays out and shows; Rust does every search, sort and count.
 */
class MainActivity : Activity() {
    private val work = Executors.newSingleThreadExecutor()
    private lateinit var status: TextView
    private lateinit var lat: EditText
    private lateinit var lon: EditText
    private lateinit var miles: EditText
    private lateinit var words: EditText
    private lateinit var group: CheckBox
    private lateinit var rows: ArrayAdapter<String>

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val pad = (12 * resources.displayMetrics.density).toInt()
        fun field(hint: String, value: String, type: Int) = EditText(this).apply {
            this.hint = hint
            setText(value)
            inputType = type
        }
        val number = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
        status = TextView(this).apply { text = "Opening…" }
        lat = field("Latitude", "36.154", number)
        lon = field("Longitude", "-95.9928", number)
        miles = field("Miles", "25", number)
        words = field("What (blue dream, sativa eighth under 40…)", "", InputType.TYPE_CLASS_TEXT)
        group = CheckBox(this).apply { text = "Show each product once" }
        rows = ArrayAdapter(this, android.R.layout.simple_list_item_1, mutableListOf())
        val load = Button(this).apply { text = "Load a state file"; setOnClickListener { pick() } }
        val go = Button(this).apply { text = "Search"; setOnClickListener { search() } }
        val place = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            for (f in listOf(lat, lon, miles)) addView(f, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
            fitsSystemWindows = true
            addView(status)
            addView(load)
            addView(place)
            addView(words, MATCH_PARENT, WRAP_CONTENT)
            addView(group)
            addView(go)
            addView(ListView(this@MainActivity).apply { adapter = rows }, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        })
        work.execute {
            val t = SystemClock.elapsedRealtime()
            var states = readStates(Core.open(filesDir.path))
            val ms = SystemClock.elapsedRealtime() - t
            runOnUiThread {
                showStates(states, "opened in $ms ms")
                reportFullyDrawn()
            }
            // State files copied over USB into Android/data/com.pothole.app.next/files are taken in, then removed.
            val dropped = getExternalFilesDir(null)?.listFiles { f -> f.name.endsWith(".pack") || f.name.endsWith(".pack.zst") }
            for (f in dropped.orEmpty()) {
                runOnUiThread { status.text = "Loading ${f.name}…" }
                val t2 = SystemClock.elapsedRealtime()
                states = readStates(Core.importState(f.path))
                if (states.isSuccess) f.delete()
                val ms2 = SystemClock.elapsedRealtime() - t2
                runOnUiThread { showStates(states, "${f.name} loaded in $ms2 ms") }
            }
        }
    }

    private fun showStates(states: Result<List<Kept>>, how: String) {
        status.text = states.fold(
            { list ->
                if (list.isEmpty()) "No state downloaded yet: load a state file ($how)."
                else list.joinToString(", ", postfix = " ($how)") { "${it.state} #${it.seq}, ${it.bytes / 1_000_000} MB" }
            },
            { "Couldn't open the states: ${it.message}" },
        )
    }

    private fun pick() {
        val i = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "*/*"
        }
        @Suppress("DEPRECATION")
        startActivityForResult(i, PICK)
    }

    @Deprecated("Framework Activity results")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(request, result, data)
        val uri = data?.data ?: return
        if (request != PICK || result != RESULT_OK) return
        status.text = "Loading the state file…"
        work.execute {
            val t = SystemClock.elapsedRealtime()
            // The bytes go to a file for Rust to check and keep; Kotlin doesn't read them.
            val tmp = File(cacheDir, "import.pack")
            contentResolver.openInputStream(uri)?.use { input -> tmp.outputStream().use { input.copyTo(it) } }
            val states = readStates(Core.importState(tmp.path))
            tmp.delete()
            val ms = SystemClock.elapsedRealtime() - t
            runOnUiThread { showStates(states, "loaded in $ms ms") }
        }
    }

    private fun search() {
        val req = Search.request(
            "", lat.text.toString().toDoubleOrNull() ?: 0.0, lon.text.toString().toDoubleOrNull() ?: 0.0,
            miles.text.toString().toDoubleOrNull() ?: 0.0, group.isChecked, LIMIT, words.text.toString(),
        )
        status.text = "Searching…"
        work.execute {
            val t = SystemClock.elapsedRealtime()
            val found = Search.read(Core.search(req))
            val ms = SystemClock.elapsedRealtime() - t
            runOnUiThread {
                rows.clear()
                found.onSuccess { f ->
                    status.text = String.format(Locale.US, "%,d offers at %d stores: search %.0f ms, %d ms in all", f.offers, f.stores, f.ms, ms)
                    rows.addAll(f.rows.map(::line))
                }.onFailure { status.text = it.message }
            }
        }
    }

    private fun line(r: Row): String {
        fun money(x: Double) = String.format(Locale.US, "$%.2f", x)
        val size = r.label.ifEmpty { if (r.weightG.isNaN()) "" else String.format(Locale.US, "%s g", r.weightG) }
        val perG = if (r.pricePerG.isNaN()) "" else " (${money(r.pricePerG)}/g)"
        val others = if (r.groupOffers > 1) "\n${r.groupOffers} offers at ${r.groupStores} stores" else ""
        val brand = if (r.brand.isEmpty()) "" else "${r.brand} · "
        return "${r.name}\n$brand$size  ${money(r.effPrice)}$perG\n${r.store}, ${r.city} · ${r.miles} mi · ${r.source}$others"
    }

    private companion object {
        const val PICK = 1
        const val LIMIT = 500
    }
}
