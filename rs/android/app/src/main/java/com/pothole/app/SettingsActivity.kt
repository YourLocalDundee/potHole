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
import com.pothole.app.Ui.stack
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
    private lateinit var roadsText: android.widget.TextView
    private lateinit var mapsText: android.widget.TextView
    private lateinit var homeZip: EditText
    private lateinit var homeMiles: EditText
    private lateinit var homeText: android.widget.TextView
    private lateinit var server: EditText
    private lateinit var backupMiles: EditText
    private var discounts = mutableListOf<Discount>()
    private var info: UpdateInfo? = null
    private val ticks = Handler(Looper.getMainLooper())
    private val tick = object : Runnable {
        override fun run() {
            showTimer()
            ticks.postDelayed(this, 1000)
        }
    }

    private lateinit var navText: android.widget.TextView

    private fun showNav() {
        navText.text = Nav.chosen(this)?.let { "Directions open in ${it.label}" } ?: "Not chosen yet: you'll be asked the first time you ask for directions."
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
        roadsText = text()
        mapsText = text()
        homeText = text()
        navText = text()
        showNav()
        homeZip = EditText(this).apply { hint = "ZIP code"; inputType = InputType.TYPE_CLASS_NUMBER; textSize = 14f }
        homeMiles = EditText(this).apply { hint = "Miles"; inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL; textSize = 14f }
        server = EditText(this).apply { inputType = InputType.TYPE_TEXT_VARIATION_URI; textSize = 14f }
        backupMiles = EditText(this).apply { inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL; textSize = 14f }
        val body = stack(
            text("Which price counts", 16f), basis,
            text("Deals I qualify for", 16f), *boxes.toTypedArray(),
            text("My discounts", 16f), discountsText,
            row(button("Add a discount") { addDiscount() }, button("Remove all") { discounts.clear(); showDiscounts() }),
            button("Save settings") { save() }, status,
            text("States on this phone", 16f), statesText,
            row(button("Update now") { update(emptyList()) }, button("Add a state") { addState() }),
            text("When minime can't be reached, the phone refreshes this many miles around it in the state it's in (0 for the whole state; it takes much longer)"),
            row(backupMiles, button("Save miles") { saveMiles() }),
            timerText, updateText,
            text("Updates from"), server,
            row(button("Save server") { saveServer() }, button("Load a state file") { pick() }),
            CheckBox(this).apply {
                text = "Show search step times (for measuring speed)"
                isChecked = Search.times(this@SettingsActivity)
                setOnCheckedChangeListener { _, on -> Search.setTimes(this@SettingsActivity, on) }
            },
            button("Show the prices I hid again (${Hidden.all(this).size})") { Hidden.clear(this) }.apply {
                setOnClickListener { Hidden.clear(this@SettingsActivity); text = "Show the prices I hid again (0)" }
            },
            CheckBox(this).apply {
                text = "Today's best deals near home (a notification each morning)"
                isChecked = Morning.on(this@SettingsActivity)
                setOnCheckedChangeListener { _, on -> Morning.set(this@SettingsActivity, on) }
            },
            text("Directions", 16f),
            text("potHole plans the trip; your map app drives it. MapQuest shows plate-reader cameras with its Surveillance Layer on; DeFlock and FlockHopper route around them."),
            navText,
            button("Change the map app") { Nav.choose(this) { showNav() } },
            text("Home area", 16f),
            text("Your ZIP code and how many miles around it. The phone keeps every road there for routing with no signal, and main roads elsewhere."),
            row(homeZip, homeMiles, button("Save home") { saveHome() }), homeText,
            text("Roads for routing with no signal", 16f),
            text("With a state's roads on the phone, trips and drive times are worked out here, with no network: main roads across the state, every road in your home area. Download on Wi-Fi."),
            roadsText,
            row(button("Download roads") { offerRoads() }, button("Remove roads") { removeRoads() }),
            text("Map with no signal", 16f),
            text("The map of each state on the phone, to street level, so it draws with no network (Oklahoma about 70 MB, larger states more). Download on Wi-Fi."),
            mapsText,
            row(button("Download maps") { downloadMaps() }, button("Remove maps") { OfflineMap.remove(this); showMaps() }),
        )
        // The page scrolls under the screens bar; only the outer column takes the system bars' room.
        body.fitsSystemWindows = false
        setContentView(column(screens()).apply { addView(ScrollView(this@SettingsActivity).apply { addView(body) }) })
        read(Core.profile(WireOut().u8(1).bytes()))
        showStates()
        showInfo(updateInfo())
        showRoads()
        showMaps()
        showHome()
    }

    private fun showHome(how: String = "") {
        val h = Roads.home(this)
        if (h != null && !homeZip.hasFocus()) homeZip.setText(h.zip)
        if (!homeMiles.hasFocus()) homeMiles.setText((h?.miles ?: 35.0).toString().removeSuffix(".0"))
        homeText.text = (if (h == null) "Not set." else String.format(Locale.US, "%s, %s miles around", h.label, h.miles.toString().removeSuffix(".0"))) + how
    }

    /** Finds the ZIP's centre (zippopotam.us, through Rust), keeps it, and fetches the local roads around it when any state's roads are here. */
    private fun saveHome() {
        val zip = homeZip.text.toString().trim()
        val miles = homeMiles.text.toString().toDoubleOrNull()?.takeIf { it > 0 } ?: return showHome("\nMiles as a number above 0")
        if (!Regex("\\d{5}").matches(zip)) return showHome("\nA ZIP code is 5 digits")
        homeText.text = "Finding $zip…"
        val base = base()
        Ui.work.execute {
            val found = readPlaces(Core.places(WireOut().text(zip).u8(0).bytes())).getOrNull()?.firstOrNull()
            if (found == null) return@execute runOnUiThread { showHome("\nNo place found for $zip") }
            Roads.setHome(this, Home(zip, found.label, found.lat, found.lon, miles))
            CheckIn.send(this)
            runOnUiThread { homeZip.clearFocus(); homeMiles.clearFocus(); showHome() }
            if (Roads.onPhone(this).isEmpty()) return@execute
            val r = runCatching { Roads.fillHome(this, base, Roads.offered(base)) { line -> runOnUiThread { roadsText.text = line } } }
            runOnUiThread { showRoads(r.exceptionOrNull()?.let { "\n${it.message}" } ?: "\nLocal roads are ready for your home area.") }
        }
    }

    private fun base(): String = Roads.base()

    private fun showMaps(how: String = "") {
        val have = OfflineMap.onPhone(this)
        mapsText.text = (if (have.isEmpty()) "None on this phone: the map needs a signal." else have.entries.joinToString("\n") { (st, b) -> "$st map: ${b / 1_000_000} MB" }) + how
    }

    /** Every state's map the server has, the phone's own states ticked; any state can be added (trips pass through
     *  states with no stores too). */
    private fun downloadMaps() {
        mapsText.text = "Asking the server which maps it has…"
        Ui.work.execute {
            val offered = OfflineMap.offered().getOrElse { return@execute runOnUiThread { showMaps("\n${it.message}") } }
            val have = OfflineMap.onPhone(this)
            val mine = readStates(Core.states()).getOrDefault(emptyList()).map { it.state }.toSet()
            val choices = offered.keys.filter { it !in have }.sorted()
            runOnUiThread {
                if (choices.isEmpty()) return@runOnUiThread showMaps("\nEvery map the server has is on the phone.")
                val picked = BooleanArray(choices.size) { choices[it] in mine }
                val labels = choices.map { String.format(java.util.Locale.US, "%s (%.0f MB)%s", it, offered.getValue(it) / 1e6, if (it in mine) ", your state" else "") }
                android.app.AlertDialog.Builder(this).setTitle("Maps to download")
                    .setMultiChoiceItems(labels.toTypedArray(), picked) { _, i, on -> picked[i] = on }
                    .setPositiveButton("Download") { _, _ -> fetchMaps(choices.filterIndexed { i, _ -> picked[i] }) }
                    .setNegativeButton("Cancel") { _, _ -> showMaps() }.show()
            }
        }
    }

    private fun fetchMaps(want: List<String>) {
        if (want.isEmpty()) return showMaps()
        Ui.work.execute {
            val notes = want.map { st ->
                OfflineMap.download(this, st) { line -> runOnUiThread { mapsText.text = line } }.fold({ "" }, { "\n${it.message}" })
            }
            runOnUiThread { showMaps(notes.joinToString("") + "\nThe Search screen uses them the next time it opens.") }
        }
    }

    private fun showRoads(how: String = "") {
        val have = Roads.onPhone(this)
        val (n, bytes) = Roads.localOnPhone(this)
        roadsText.text = (if (have.isEmpty()) "None on this phone." else have.entries.joinToString("\n") { (st, b) -> "$st main roads: ${b / 1_000_000} MB" }) +
            (if (n > 0) "\nLocal roads around home: $n tiles, ${bytes / 1_000_000} MB" else if (have.isNotEmpty() && Roads.home(this) == null) "\nSet your home area above for its local roads." else "") + how
    }

    /** The server's road tiles for the phone's states first, then the rest, to download one. */
    private fun offerRoads() {
        roadsText.text = "Asking the server which roads it has…"
        val base = base()
        Ui.work.execute {
            val r = runCatching { Roads.offered(base) }
            val mine = readStates(Core.states()).getOrNull().orEmpty().map { it.state }.toSet()
            runOnUiThread {
                val index = r.getOrElse { showRoads("\n${it.message}"); return@runOnUiThread }
                val list = index.states.sortedBy { if (it.state in mine) 0 else 1 }
                if (list.isEmpty()) return@runOnUiThread showRoads("\nThe server has no road tiles yet.")
                val labels = list.map { String.format(Locale.US, "%s main roads: %,d MB to download, %,d MB on the phone", it.state, it.bytes / 1_000_000, it.tarBytes / 1_000_000) }
                AlertDialog.Builder(this).setTitle("Download roads").setItems(labels.toTypedArray()) { _, i -> downloadRoads(base, index, list[i]) }
                    .setNegativeButton("Cancel") { _, _ -> showRoads() }.show()
            }
        }
    }

    private fun downloadRoads(base: String, index: RoadIndex, road: RoadFile) {
        roadsText.text = "${road.state}: downloading roads…"
        Ui.work.execute {
            val t = SystemClock.elapsedRealtime()
            val r = runCatching { Roads.download(this, base, index, road) { line -> runOnUiThread { roadsText.text = line } } }
            val s = (SystemClock.elapsedRealtime() - t) / 1000
            runOnUiThread { r.onFailure { showRoads("\n${it.message}") }.onSuccess { showRoads("\n${road.state}'s roads are ready (${s} s). Trips there now route on the phone.") } }
        }
    }

    private fun removeRoads() {
        val have = Roads.onPhone(this).keys.toList()
        if (have.isEmpty()) return showRoads()
        AlertDialog.Builder(this).setTitle("Remove roads").setItems(have.toTypedArray()) { _, i ->
            Ui.work.execute { Roads.remove(this, have[i]); runOnUiThread { showRoads("\n${have[i]}'s roads removed.") } }
        }.setNegativeButton("Cancel", null).show()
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
        if (!backupMiles.hasFocus()) backupMiles.setText(i.backupMiles.toString().removeSuffix(".0"))
        updateText.text = when {
            i.lastCheck == 0L -> "Not updated from the server yet."
            i.note.isNotEmpty() -> "Last try ${ago(i.lastCheck)}: ${i.note}" + if (i.lastOk > 0) "\nLast reached the server ${ago(i.lastOk)}." else ""
            else -> "Last updated ${ago(i.lastCheck)}."
        }
        showTimer()
    }

    /** Counts down to the next update on its own, or says what the running one is doing. */
    private fun showTimer() {
        val backup = backupProgress()
        if (backup.isNotEmpty()) return run { timerText.text = "Refreshing from the sources: $backup…" }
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
                    // The server is out of reach: the phone refreshes itself from the sources instead.
                    val fallBack = !o.reached && readStates(Core.states()).getOrDefault(emptyList()).isNotEmpty()
                    if (fallBack) Updates.scheduleBackup(this)
                    val head = when {
                        fallBack -> "${o.note}\nRefreshing from the sources instead, in the background."
                        !o.reached || o.note.isNotEmpty() -> o.note
                        o.results.isEmpty() -> "No states on the phone to update."
                        else -> "Updated."
                    }
                    updateText.text = (listOf(head) + lines).joinToString("\n") +
                        if (o.alerts > 0) "\n${o.alerts} new alert${if (o.alerts == 1) "" else "s"} on the Saved screen." else ""
                }
            }
        }
    }

    /** The server's states not on the phone, the one it's in first, to add one. */
    private fun addState() = Updates.offerStates(this, { updateText.text = it }) { showStates(); showInfo(updateInfo()) }

    private fun saveMiles() {
        val miles = backupMiles.text.toString().toDoubleOrNull() ?: return run { status.text = "Miles as a number, 0 for the whole state" }
        showInfo(readUpdateInfo(Core.profile(WireOut().u8(23).f64(miles).bytes())))
        backupMiles.clearFocus()
        status.text = if (miles == 0.0) "The phone's own refresh covers the whole state." else "The phone's own refresh covers ${backupMiles.text} miles around it."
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
