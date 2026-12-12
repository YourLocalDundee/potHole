package com.pothole.app

import com.pothole.app.Ui.button
import com.pothole.app.Ui.dp
import com.pothole.app.Ui.field
import com.pothole.app.Ui.row
import com.pothole.app.Ui.rounded
import com.pothole.app.Ui.text
import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.location.LocationManager
import android.graphics.Color
import android.graphics.PointF
import android.os.Bundle
import android.os.SystemClock
import android.text.InputType
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.Spinner
import android.widget.TextView
import org.maplibre.android.MapLibre
import org.maplibre.android.camera.CameraPosition
import org.maplibre.android.camera.CameraUpdateFactory
import org.maplibre.android.geometry.LatLng
import org.maplibre.android.geometry.LatLngBounds
import org.maplibre.android.maps.MapLibreMap
import org.maplibre.android.maps.MapView
import org.maplibre.android.maps.Style
import org.maplibre.android.style.expressions.Expression
import org.maplibre.android.style.layers.CircleLayer
import org.maplibre.android.style.layers.FillLayer
import org.maplibre.android.style.layers.LineLayer
import org.maplibre.android.style.layers.PropertyFactory
import org.maplibre.android.style.sources.GeoJsonSource
import org.maplibre.geojson.Feature
import org.maplibre.geojson.FeatureCollection
import org.maplibre.geojson.LineString
import org.maplibre.geojson.Point
import org.maplibre.geojson.Polygon
import java.io.File
import java.util.Locale
import java.util.concurrent.Executors

/**
 * The Search screen (PLAN-REWRITE.md milestone 9): the map with a pin and radius or drawn shapes, the filters, and the
 * results. Kotlin lays out, draws and passes touches on; Rust cleans the shapes, makes the circles, searches, sorts,
 * counts and colours the pins.
 */
class MainActivity : Activity() {
    private val work = Executors.newSingleThreadExecutor()
    /** Suggestions' own thread, so typing never waits behind a search. */
    private val suggestWork = Executors.newSingleThreadExecutor()
    private val suggestWait = android.os.Handler(android.os.Looper.getMainLooper())
    private var suggestSeq = 0

    /**
     * Brands and product names matching what's typed in [box] (`search::suggest`), a quarter second after the last key;
     * picking one fills the box.
     */
    private fun suggestions(box: android.widget.EditText) {
        val shown = ArrayAdapter<String>(this, android.R.layout.simple_list_item_1, mutableListOf())
        var picking = false
        val popup = android.widget.ListPopupWindow(this).apply {
            anchorView = box
            setAdapter(shown)
            inputMethodMode = android.widget.ListPopupWindow.INPUT_METHOD_NEEDED
            setOnItemClickListener { _, _, i, _ ->
                picking = true
                box.setText(shown.getItem(i))
                box.setSelection(box.text.length)
                picking = false
                dismiss()
            }
        }
        box.setOnFocusChangeListener { _, has -> if (!has) popup.dismiss() }
        box.addTextChangedListener(object : android.text.TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
            override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
            override fun afterTextChanged(s: android.text.Editable?) {
                if (picking) return
                val typed = s?.toString().orEmpty().trim()
                val seq = ++suggestSeq
                suggestWait.removeCallbacksAndMessages(null)
                if (typed.length < 2) return popup.dismiss()
                suggestWait.postDelayed({
                    suggestWork.execute {
                        val found = answer(Core.suggest(WireOut().text(typed).bytes())).map { r -> List(r.u32()) { r.text() } }.getOrDefault(emptyList())
                        runOnUiThread {
                            if (seq != suggestSeq || isFinishing) return@runOnUiThread
                            shown.clear()
                            shown.addAll(found.filter { !it.equals(typed, ignoreCase = true) })
                            if (shown.isEmpty || !box.hasFocus()) popup.dismiss() else popup.show()
                        }
                    }
                }, SUGGEST_AFTER_MS)
            }
        })
    }
    private lateinit var mapView: MapView
    /** The saved state the map starts from (`startMap`), and whether the screen is started and in front. */
    private var mapSaved: Bundle? = null
    private var started = false
    private var resumed = false
    private var map: MapLibreMap? = null
    private lateinit var status: TextView
    private lateinit var miles: EditText
    private lateinit var nearest: EditText
    /** Drive minutes the area reaches (from the pin, or from points of each shape). */
    private lateinit var minutes: EditText
    private lateinit var words: EditText
    private lateinit var where: EditText
    private lateinit var size: EditText
    private lateinit var group: CheckBox
    private lateinit var onSale: CheckBox
    /**
     * The drop-downs over the page, always in reach while the cards scroll: the product type (each search's counts),
     * the sort, and Filters, which opens [panel] under them.
     */
    private lateinit var typeButton: Button
    private lateinit var sortButton: Button
    private lateinit var reverseButton: Button
    /** The type choices the Types list shows, each with a check mark. */
    private var typeChoices: List<Choice> = emptyList()
    /** The last search's sizes for the chosen type, for the Filters panel's Size menu. */
    private var sizeChoices: List<Choice> = emptyList()
    /** The last search's offer count: a type counted that many times is all it found. */
    private var lastOffers = -1
    /** The Filters panel: sections as the web app's side panel had them; it takes the cards' place while open. */
    private lateinit var panel: android.widget.ScrollView
    private lateinit var panelBody: LinearLayout
    /** The sort column ("" is price per gram) and whether it runs high to low. */
    private var sortKey = ""
    private var sortDesc = false
    private lateinit var mapBox: FrameLayout
    /** What the pins' colors mean, under the map once a search has put pins on it. */
    private lateinit var pinsKey: TextView
    private lateinit var draw: View
    /** The drawing tools that stay chosen until used (Pin, Shape, Freehand, Edit): the chosen one is lit. */
    private val toolButtons = mutableMapOf<Mode, Button>()
    private lateinit var toolHint: TextView
    /** The state the map is in (the phone's states, then "Add a state…"). */
    private lateinit var stateMenu: Spinner
    private var stateCodes: List<String> = emptyList()
    /** One page that scrolls: where and how far, the map, then the cards, added a page at a time. The search box stays
     *  at the bottom of the screen. */
    private lateinit var scroller: android.widget.ScrollView
    private lateinit var cardsBox: LinearLayout
    /** The shown rows, for a tap's product page or cart, and the search that found them, for Save. */
    private var shown: List<Row> = emptyList()
    /** The shown rows' cards, each made when its row is first drawn, and which row is the sponsored one (-1: none). */
    private var cards: Array<CharSequence?> = emptyArray()
    private var sponsoredAt = -1
    private var lastRequest: ByteArray? = null
    /** The product types ticked (none: all types). */
    private var chosenTypes: List<String> = emptyList()
    /** The filters set in the Filters dialog, by the search's names. Type, size and on sale have their own controls. */
    private val filters = linkedMapOf<String, Filter>()
    /** The last search's filter choices, for the Filters dialog. */
    private var facets: Map<String, List<Choice>> = emptyMap()
    private lateinit var filtersButton: Button
    /** Set while the code itself sets a menu's choice, so the menu doesn't act on it. */
    private var settingMenus = false
    /** The filters as they were when the Filters panel opened, for Cancel and the back button. */
    private var panelBefore: PanelBefore? = null
    private class PanelBefore(val filters: Map<String, Filter>, val onSale: Boolean, val size: String, val types: List<String>, val sortKey: String)
    /** The back button's catch while the panel is open (Android 13 and up; older phones use onBackPressed). */
    private var backCatch: Any? = null

    /** The area: a pin, or whole shapes. A finished shape never changes; only Clear, Undo or a new one replaces it. */
    private var pin: LatLng? = null
    private val shapes = mutableListOf<List<DoubleArray>>()
    /** The outline being drawn: a Freehand stroke, or a Shape's corners so far. */
    private val stroke = mutableListOf<DoubleArray>()
    private var mode = Mode.MOVE
    /** Earlier areas for Undo, and undone ones for Redo. */
    private val history = ArrayDeque<Pair<LatLng?, List<List<DoubleArray>>>>()
    private val redone = ArrayDeque<Pair<LatLng?, List<List<DoubleArray>>>>()
    /** Edit: the shape and corner being dragged (corner -1 drags the whole shape), and where the drag started. */
    private var editing: Pair<Int, Int>? = null
    private var dragFrom: LatLng? = null

    private enum class Mode { MOVE, PIN, FREEHAND, SHAPE, EDIT }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val number = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL

        // The line of messages under the header; it takes no room while it says nothing.
        status = TextView(this).apply {
            text = "Opening…"; textSize = 13f; setTextColor(Ui.MUTED); maxLines = 3
            addTextChangedListener(object : android.text.TextWatcher {
                override fun afterTextChanged(e: android.text.Editable?) { visibility = if (e.isNullOrBlank()) View.GONE else View.VISIBLE }
                override fun beforeTextChanged(t: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun onTextChanged(t: CharSequence?, a: Int, b: Int, c: Int) {}
            })
        }
        // Freehand and Edit: while drawing or editing, this layer over the map takes the touches, so the map doesn't move.
        draw = View(this).apply { visibility = View.GONE; setOnTouchListener { _, e -> if (mode == Mode.EDIT) edit(e) else freehand(e) } }
        where = field("City, address or ZIP", "", InputType.TYPE_CLASS_TEXT)
        miles = field("Miles", "25", number)
        nearest = field("Or nearest N", "", InputType.TYPE_CLASS_NUMBER)
        minutes = field("Or drive min", "", number)
        size = field("Size g", "", number)
        words = field("What? blue dream, eighth under 40…", "", InputType.TYPE_CLASS_TEXT)
        suggestions(words)
        group = CheckBox(this).apply { text = "Each product once" }
        onSale = CheckBox(this).apply { text = "On sale" }
        // Drawing tools float over the map's top edge, so the map keeps its room.
        val tools = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(dp(4), dp(4), dp(4), dp(4))
            for ((label, tool, go) in listOf<Triple<String, Mode?, () -> Unit>>(
                Triple("Pin", Mode.PIN, { setMode(Mode.PIN) }), Triple("Shape", Mode.SHAPE, { setMode(Mode.SHAPE) }),
                Triple("Freehand", Mode.FREEHAND, { setMode(Mode.FREEHAND) }),
                Triple("Edit", Mode.EDIT, { setMode(if (mode == Mode.EDIT) Mode.MOVE else Mode.EDIT) }),
                Triple("Undo", null, { undo() }), Triple("Redo", null, { redo() }), Triple("Clear", null, { clearArea() }),
            )) addView(button(label, onClick = go).apply {
                background = rounded(0xF2FFFFFF.toInt(), Ui.LINE, 18)
                minHeight = dp(34); minimumHeight = dp(34); textSize = 13f
                if (tool != null) toolButtons[tool] = this
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(dp(3), 0, dp(3), 0) })
        }
        // The page scrolls up and down; a touch that starts on the map stays with the map (moving it, drawing).
        mapBox = object : FrameLayout(this) {
            override fun dispatchTouchEvent(e: MotionEvent): Boolean {
                if (e.actionMasked == MotionEvent.ACTION_DOWN) parent?.requestDisallowInterceptTouchEvent(true)
                return super.dispatchTouchEvent(e)
            }
        }.apply {
            addView(draw, MATCH_PARENT, MATCH_PARENT)
        }
        mapBox.addView(android.widget.HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(tools)
        }, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, android.view.Gravity.TOP))
        toolHint = TextView(this).apply {
            textSize = 13f; setTextColor(Ui.BAR); visibility = View.GONE
            background = rounded(0xF2FFFFFF.toInt(), Ui.LINE, 12)
            setPadding(dp(10), dp(5), dp(10), dp(5))
        }
        mapBox.addView(toolHint, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, android.view.Gravity.TOP or android.view.Gravity.START).apply {
            setMargins(dp(8), dp(48), dp(64), 0)
        })
        // Big zoom, north and here buttons: the map has none of its own, and pinching isn't obvious to everyone.
        val zoom = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            for ((label, go) in listOf<Pair<String, () -> Unit>>(
                "+" to { map?.animateCamera(org.maplibre.android.camera.CameraUpdateFactory.zoomIn()) },
                "−" to { map?.animateCamera(org.maplibre.android.camera.CameraUpdateFactory.zoomOut()) },
                "N" to { map?.animateCamera(org.maplibre.android.camera.CameraUpdateFactory.bearingTo(0.0)) },
                "◎" to { here() },
            )) addView(button(label, onClick = go).apply {
                textSize = 22f
                setPadding(0, 0, 0, 0)
                background = rounded(Ui.SURFACE, Ui.NAV, 24)
                elevation = dp(3).toFloat()
            }, LinearLayout.LayoutParams(dp(48), dp(48)).apply { setMargins(0, dp(6), 0, 0) })
        }
        mapBox.addView(zoom, FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, android.view.Gravity.END or android.view.Gravity.BOTTOM).apply {
            setMargins(0, 0, dp(10), dp(28))
        })
        mapBox.clipToOutline = true
        mapBox.background = rounded(Ui.SOFT, radius = 12)

        filtersButton = button("Filters ▾") { showPanel(panel.visibility != View.VISIBLE) }
        // The settings used less often, folded away until "More options".
        val more = with(Ui) {
            stack(
                LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = android.view.Gravity.CENTER_VERTICAL
                    addView(text("Exact miles", 14f), LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(0, 0, dp(8), 0) })
                    addView(miles, LinearLayout.LayoutParams(dp(80), WRAP_CONTENT))
                },
                row(minutes, nearest, size),
                row(group, button("State file") { pick() }),
                row(button("Save search") { saveSearch() }, button("Track this area") { trackArea() }),
            )
        }.apply { visibility = View.GONE }
        lateinit var moreButton: Button
        moreButton = button("More options ▾") {
            val open = more.visibility != View.VISIBLE
            more.visibility = if (open) View.VISIBLE else View.GONE
            moreButton.text = if (open) "Fewer options ▴" else "More options ▾"
        }
        // Pill toggles, as the Deals screen's.
        for (c in listOf(group, onSale)) {
            with(Ui) { chip(c) }
            @Suppress("UNCHECKED_CAST") val paint = c.tag as (Boolean) -> Unit
            c.setOnCheckedChangeListener { _, on -> paint(on) }
        }

        // How far: one tap. "Exact miles" under More options takes any other number.
        val radius = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
        }
        fun paintRadius() {
            for (i in 0 until radius.childCount) {
                val b = radius.getChildAt(i) as Button
                if (b.tag == null) continue
                val on = b.tag == miles.text.toString()
                b.background = rounded(if (on) Ui.GREEN else Ui.SOFT, radius = 18)
                b.setTextColor(if (on) android.graphics.Color.WHITE else Ui.NAV)
            }
        }
        for (mi in listOf("5", "10", "25", "50")) {
            radius.addView(button("$mi mi") { miles.setText(mi) }.apply { tag = mi },
                LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { setMargins(0, 0, dp(6), 0) })
        }
        radius.addView(button("◎ Here") { here() }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1.3f))
        miles.addTextChangedListener(object : android.text.TextWatcher {
            override fun afterTextChanged(e: android.text.Editable?) = paintRadius()
            override fun beforeTextChanged(t: CharSequence?, a: Int, b: Int, c: Int) {}
            override fun onTextChanged(t: CharSequence?, a: Int, b: Int, c: Int) {}
        })
        paintRadius()

        fun line(vararg pairs: Pair<View, Float>) = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
            pairs.forEachIndexed { i, (v, w) -> addView(v, LinearLayout.LayoutParams(0, WRAP_CONTENT, w).apply { if (i > 0) setMargins(dp(6), 0, 0, 0) }) }
        }

        // The top row, four buttons of one look: product types (a list with check marks), sort, its direction, Filters.
        typeButton = button("All types ▾") { chooseTypes() }
        showTypes(DEFAULT_TYPES.map { Choice(it, -1, it) })
        sortButton = button("Sort ▾") { chooseSort() }
        reverseButton = button("⇅") {
            sortDesc = !sortDesc
            showSorts()
            if (lastRequest != null) search()
        }
        showSorts()
        for (b in listOf(typeButton, sortButton, reverseButton, filtersButton)) { b.maxLines = 1; b.ellipsize = android.text.TextUtils.TruncateAt.END }
        val menus = line(typeButton to 1.2f, sortButton to 1.2f, reverseButton to 0.55f, filtersButton to 1.05f)
        panelBody = with(Ui) { stack() }
        panel = android.widget.ScrollView(this).apply { addView(panelBody); visibility = View.GONE }

        stateMenu = dropDown { i -> pickState(i) }
        val setupTop = with(Ui) {
            stack(
                line(where to 3f, stateMenu to 1.3f, button("Find") { findPlace() } to 1.1f),
                radius,
            )
        }
        val options = with(Ui) { stack(row(onSale, moreButton), more) }
        pinsKey = TextView(this).apply {
            text = "Pins: green the cheapest per gram, red the dearest; faded, a menu over a week old."
            textSize = 12f; setTextColor(Ui.MUTED); visibility = View.GONE
        }
        // The search box: always at the bottom of the screen, wherever the page is scrolled to.
        val searchBar = line(words to 3f, button("Search", primary = true) { search() } to 1.3f)
        cardsBox = with(Ui) { stack() }
        val page = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(setupTop, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, dp(4), 0, 0) })
            // The map keeps a fixed height in the page, before and after a search, so the cards come after it when scrolling down.
            addView(mapBox, LinearLayout.LayoutParams(MATCH_PARENT, (resources.displayMetrics.heightPixels * MAP_SHARE).toInt()).apply { setMargins(0, dp(6), 0, dp(4)) })
            addView(pinsKey, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
            addView(options, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
            addView(cardsBox, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, dp(6), 0, dp(12)) })
        }
        scroller = android.widget.ScrollView(this).apply {
            isFillViewport = true
            addView(page)
            // More cards as the end comes near.
            setOnScrollChangeListener { v, _, y, _, _ ->
                val sv = v as android.widget.ScrollView
                if (sv.getChildAt(0).height - (y + sv.height) < dp(1200)) moreCards()
            }
        }

        setContentView(with(Ui) {
            column(screens(), status).apply {
                addView(menus, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, dp(4), 0, 0) })
                addView(panel, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f).apply { setMargins(0, dp(4), 0, 0) })
                addView(scroller, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f).apply { setMargins(0, dp(4), 0, 0) })
                addView(searchBar, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, dp(6), 0, dp(6)) })
            }
        })
        showStateMenu()
        showPanel(false)

        // The map after the first frame: the screen and the states' list show first, then the map's engine (its 10.8 MB
        // library and a GL surface) starts. Started in onCreate it held the first frame back 50 to 130 ms and the
        // states' list up to 350 ms behind it (emulator, 2026-11-20).
        mapSaved = saved
        window.decorView.viewTreeObserver.addOnDrawListener(object : android.view.ViewTreeObserver.OnDrawListener {
            var done = false
            override fun onDraw() {
                if (done) return
                done = true
                window.decorView.post {
                    window.decorView.viewTreeObserver.removeOnDrawListener(this)
                    startMap()
                }
            }
        })
        restoreScreen()
        openStates()
    }

    /** Makes the map, under the drawing layer, and catches it up with the screen's state (see onCreate). */
    private fun startMap() {
        if (::mapView.isInitialized || isDestroyed) return
        MapLibre.getInstance(this)
        mapView = MapView(this).apply { onCreate(mapSaved) }
        mapBox.addView(mapView, 0, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        if (started) mapView.onStart()
        if (resumed) mapView.onResume()
        mapView.getMapAsync { m ->
            map = m
            val h = HomeArea.home(this)
            // Where the map was when the app was last left, else home.
            m.cameraPosition = savedCamera ?: CameraPosition.Builder().target(if (h != null) LatLng(h.lat, h.lon) else LatLng(36.154, -95.9928)).zoom(8.5).build()
            m.cameraPosition.target?.let { stateHere(it.latitude, it.longitude) }
            // The offline map when a state's map is on the phone (Settings), else OpenFreeMap online.
            m.setStyle(OfflineMap.style(this)?.let { Style.Builder().fromJson(it) } ?: Style.Builder().fromUri(STYLE)) { style ->
                addLayers(style); showLayers(); showArea(); if (lastPins.isNotEmpty()) showPins(lastPins)
            }
            m.addOnMapClickListener { at -> tapped(m, at) }
            // A pinch only zooms: two fingers never turn the map (the library starts turning at a 3 degree twist and
            // then holds the zoom back, so a pinch kept turning the map). The map stays north up.
            m.uiSettings.isRotateGesturesEnabled = false
        }
    }

    // ---- the Search screen kept between openings ----

    /** Where the map was when the app was last left, for startMap. */
    private var savedCamera: CameraPosition? = null
    /** The search on screen when the app was last left, run again once the states are open. */
    private var savedRequest: ByteArray? = null

    /**
     * Keeps the Search screen for the next opening (Joseph: "my selected State searches and all the other stuff I had
     * were gone"): the pin or shapes, every box and field, the types, filters and sort, the map's spot and the search.
     */
    private fun saveScreen() {
        if (!::words.isInitialized) return
        val o = org.json.JSONObject()
        pin?.let { o.put("pin", org.json.JSONArray(listOf(it.latitude, it.longitude))) }
        o.put("shapes", org.json.JSONArray(shapes.map { s -> org.json.JSONArray(s.map { p -> org.json.JSONArray(listOf(p[0], p[1])) }) }))
        for ((k, v) in fieldsKept()) o.put(k, v.text.toString())
        o.put("group", group.isChecked)
        o.put("onSale", onSale.isChecked)
        o.put("sortKey", sortKey)
        o.put("sortDesc", sortDesc)
        o.put("types", org.json.JSONArray(chosenTypes))
        val f = org.json.JSONObject()
        for ((k, v) in filters) f.put(k, when (v) {
            is Filter.Texts -> org.json.JSONObject().put("texts", org.json.JSONArray(v.values))
            is Filter.Number -> org.json.JSONObject().put("number", v.value)
            is Filter.Yes -> org.json.JSONObject().put("yes", true)
            is Filter.Numbers -> org.json.JSONObject().put("numbers", org.json.JSONArray(v.values))
            is Filter.Ids -> org.json.JSONObject().put("ids", org.json.JSONArray(v.values))
            is Filter.Text -> org.json.JSONObject().put("text", v.value)
        })
        o.put("filters", f)
        map?.cameraPosition?.let { c -> c.target?.let { t -> o.put("camera", org.json.JSONArray(listOf(t.latitude, t.longitude, c.zoom))) } }
        lastRequest?.let { o.put("request", android.util.Base64.encodeToString(it, android.util.Base64.NO_WRAP)) }
        getSharedPreferences("screen", MODE_PRIVATE).edit().putString("search", o.toString()).apply()
    }

    private fun fieldsKept() = listOf("where" to where, "miles" to miles, "nearest" to nearest, "minutes" to minutes, "size" to size, "words" to words)

    /** Puts back what saveScreen kept; the search itself runs again once the states are open (openStates). */
    private fun restoreScreen() {
        val kept = getSharedPreferences("screen", MODE_PRIVATE).getString("search", null) ?: return
        val o = runCatching { org.json.JSONObject(kept) }.getOrNull() ?: return
        fun nums(a: org.json.JSONArray) = List(a.length()) { a.getDouble(it) }
        fun texts(a: org.json.JSONArray) = List(a.length()) { a.getString(it) }
        runCatching {
            o.optJSONArray("pin")?.let { pin = LatLng(it.getDouble(0), it.getDouble(1)) }
            o.optJSONArray("shapes")?.let { a ->
                shapes.clear()
                for (i in 0 until a.length()) a.getJSONArray(i).let { s -> shapes.add(List(s.length()) { j -> s.getJSONArray(j).let { p -> doubleArrayOf(p.getDouble(0), p.getDouble(1)) } }) }
            }
            for ((k, v) in fieldsKept()) if (o.has(k)) v.setText(o.getString(k))
            group.isChecked = o.optBoolean("group")
            onSale.isChecked = o.optBoolean("onSale")
            sortKey = o.optString("sortKey")
            sortDesc = o.optBoolean("sortDesc")
            o.optJSONArray("types")?.let { chosenTypes = texts(it) }
            o.optJSONObject("filters")?.let { f ->
                filters.clear()
                for (k in f.keys()) f.getJSONObject(k).let { v ->
                    filters[k] = when {
                        v.has("texts") -> Filter.Texts(texts(v.getJSONArray("texts")))
                        v.has("number") -> Filter.Number(v.getDouble("number"))
                        v.has("numbers") -> Filter.Numbers(nums(v.getJSONArray("numbers")))
                        v.has("ids") -> v.getJSONArray("ids").let { a -> Filter.Ids(List(a.length()) { a.getInt(it) }) }
                        v.has("text") -> Filter.Text(v.getString("text"))
                        else -> Filter.Yes
                    }
                }
            }
            o.optJSONArray("camera")?.let { c -> savedCamera = CameraPosition.Builder().target(LatLng(c.getDouble(0), c.getDouble(1))).zoom(c.getDouble(2)).build() }
            o.optString("request").takeIf { it.isNotEmpty() }?.let { savedRequest = android.util.Base64.decode(it, android.util.Base64.NO_WRAP) }
        }
        showSorts()
        showTypes(typeChoices)
        filtersButton.text = filtersLabel()
    }

    // ---- the area ----

    private fun setMode(m: Mode) {
        mode = m
        draw.visibility = if (m == Mode.FREEHAND || m == Mode.EDIT) View.VISIBLE else View.GONE
        // What the chosen tool does, on the map under the tools (nothing on the page moves for it).
        toolHint.text = when (m) {
            Mode.PIN -> "Tap the map to drop a pin"
            Mode.FREEHAND -> "Draw the area with your finger"
            Mode.SHAPE -> "Tap each corner; tap the first corner to close the shape"
            Mode.EDIT -> if (shapes.isEmpty()) "Draw a shape first, then Edit moves it or its corners" else "Drag a corner to move it, or drag inside a shape to move it all; Edit again when done"
            Mode.MOVE -> ""
        }
        toolHint.visibility = if (m == Mode.MOVE) View.GONE else View.VISIBLE
        for ((tool, b) in toolButtons) {
            val on = tool == m
            b.background = rounded(if (on) Ui.GREEN else 0xF2FFFFFF.toInt(), if (on) 0 else Ui.LINE, 18)
            b.setTextColor(if (on) Color.WHITE else Ui.NAV)
        }
        showHandles()
    }

    /** A tap on the map: a pin, a corner, or (moving) a store pin's details. */
    private fun tapped(m: MapLibreMap, at: LatLng): Boolean {
        when (mode) {
            Mode.PIN -> {
                remember()
                shapes.clear()
                pin = at
                setMode(Mode.MOVE)
                showArea()
            }
            Mode.SHAPE -> {
                val first = stroke.firstOrNull()
                val near = first != null && stroke.size >= 3 && m.projection.toScreenLocation(LatLng(first[1], first[0])).let { f ->
                    val p = m.projection.toScreenLocation(at)
                    Math.hypot((f.x - p.x).toDouble(), (f.y - p.y).toDouble()) < CLOSE_PX * resources.displayMetrics.density
                }
                if (near) closeOutline() else { stroke.add(doubleArrayOf(at.longitude, at.latitude)); showStroke() }
            }
            Mode.FREEHAND, Mode.EDIT -> {}
            Mode.MOVE -> {
                val hit = m.queryRenderedFeatures(m.projection.toScreenLocation(at), "stores-dot").firstOrNull() ?: return false
                val id = hit.getNumberProperty("id").toInt()
                val about = listOf(hit.getStringProperty("label"), hit.getStringProperty("matches")).filter { !it.isNullOrEmpty() }.joinToString(" · ")
                val title = listOf(hit.getStringProperty("name"), about).filter { !it.isNullOrEmpty() }.joinToString("\n")
                AlertDialog.Builder(this).setTitle(title)
                    .setItems(arrayOf("Store page", "Only this store", "Hide store", "Add to store list")) { _, i ->
                        when (i) {
                            0 -> startActivity(Intent(this, StoreActivity::class.java).putExtra("store", id))
                            1 -> { filters["storeIds"] = Filter.Ids(listOf(id)); showFilterCount(); search() }
                            2 -> {
                                val hidden = (filters["excludeStoreIds"] as? Filter.Ids)?.values.orEmpty()
                                filters["excludeStoreIds"] = Filter.Ids(hidden + id)
                                showFilterCount()
                                search()
                            }
                            else -> Track.addStore(this, id, hit.getStringProperty("name") ?: "The store") { status.text = it }
                        }
                    }.show()
            }
        }
        return true
    }

    /** Places matching the typed text, near the map's middle; the one picked moves the map there with a pin. */
    private fun findPlace() {
        val centre = map?.cameraPosition?.target
        val w = WireOut().text(where.text.toString())
        if (centre != null) w.u8(1).f64(centre.latitude).f64(centre.longitude) else w.u8(0)
        val req = w.bytes()
        status.text = "Finding…"
        work.execute {
            val found = readPlaces(Core.places(req))
            runOnUiThread {
                found.onSuccess { list ->
                    if (list.isEmpty()) { status.text = "No place found"; return@onSuccess }
                    status.text = ""
                    if (list.size == 1) { goTo(list[0]); return@onSuccess }
                    AlertDialog.Builder(this).setTitle("Places").setItems(list.map { it.label }.toTypedArray()) { _, i -> goTo(list[i]) }
                        .setNegativeButton("Cancel", null).show()
                }.onFailure { status.text = "Couldn't look it up: ${it.message}" }
            }
        }
    }

    private fun goTo(p: Place) {
        val m = map ?: return
        remember()
        shapes.clear()
        pin = LatLng(p.lat, p.lon)
        if (p.box.none { it.isNaN() }) {
            val bounds = LatLngBounds.from(p.box[3], p.box[2], p.box[1], p.box[0])
            m.animateCamera(CameraUpdateFactory.newLatLngBounds(bounds, 60))
        } else {
            m.animateCamera(CameraUpdateFactory.newLatLngZoom(pin!!, 11.0))
        }
        status.text = p.label
        showArea()
        stateHere(p.lat, p.lon)
    }

    /** Keeps the area as it is, for Undo; a new change ends what Redo could bring back. */
    private fun remember() {
        history.addLast(pin to shapes.toList())
        if (history.size > 50) history.removeFirst()
        redone.clear()
    }

    private fun restore(to: Pair<LatLng?, List<List<DoubleArray>>>) {
        pin = to.first
        shapes.clear()
        shapes.addAll(to.second)
        stroke.clear()
        showStroke()
        setMode(if (mode == Mode.EDIT) Mode.EDIT else Mode.MOVE)
        showArea()
    }

    private fun undo() {
        val before = history.removeLastOrNull() ?: return
        redone.addLast(pin to shapes.toList())
        restore(before)
    }

    private fun redo() {
        val after = redone.removeLastOrNull() ?: return
        history.addLast(pin to shapes.toList())
        restore(after)
    }

    /** Edit: a drag on a corner moves it, a drag inside a shape moves the shape; when it lets go, Rust makes the outline
     *  whole again. Only Edit changes a finished shape. */
    @SuppressLint("ClickableViewAccessibility")
    private fun edit(e: MotionEvent): Boolean {
        val m = map ?: return false
        val at = m.projection.fromScreenLocation(PointF(e.x, e.y))
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                val near = CLOSE_PX * resources.displayMetrics.density
                var best: Pair<Int, Int>? = null
                var bestDist = Double.MAX_VALUE
                shapes.forEachIndexed { si, ring ->
                    for (ci in 0 until ring.size - 1) {
                        val p = m.projection.toScreenLocation(LatLng(ring[ci][1], ring[ci][0]))
                        val d = Math.hypot((p.x - e.x).toDouble(), (p.y - e.y).toDouble())
                        if (d < near && d < bestDist) { best = si to ci; bestDist = d }
                    }
                }
                if (best == null) {
                    val hit = m.queryRenderedFeatures(PointF(e.x, e.y), "area-fill").firstOrNull()?.getNumberProperty("shape")?.toInt()
                    if (hit != null && hit >= 0) best = hit to -1
                }
                editing = best
                dragFrom = at
                if (best != null) remember()
            }
            MotionEvent.ACTION_MOVE -> {
                val (si, ci) = editing ?: return true
                val from = dragFrom ?: return true
                val ring = shapes[si].map { it.clone() }.toMutableList()
                if (ci >= 0) {
                    ring[ci] = doubleArrayOf(at.longitude, at.latitude)
                    if (ci == 0) ring[ring.size - 1] = ring[0]
                } else {
                    val (dLon, dLat) = at.longitude - from.longitude to at.latitude - from.latitude
                    for (k in ring.indices) ring[k] = doubleArrayOf(ring[k][0] + dLon, ring[k][1] + dLat)
                    dragFrom = at
                }
                shapes[si] = ring
                showArea()
                showHandles()
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                val (si, _) = editing ?: return true
                editing = null
                readRing(Core.shape(ringRequest(shapes[si]))).onSuccess { shapes[si] = it.points }.onFailure { status.text = it.message }
                showArea()
                showHandles()
            }
        }
        return true
    }

    /** The corners Edit can drag. */
    private fun showHandles() {
        val corners = if (mode != Mode.EDIT) emptyList() else shapes.flatMap { ring -> ring.dropLast(1).map { Feature.fromGeometry(Point.fromLngLat(it[0], it[1])) } }
        source("handles")?.setGeoJson(FeatureCollection.fromFeatures(corners))
    }

    /** The outline drawn so far as one whole shape (Rust), and the map back to moving: later touches leave it be. */
    private fun closeOutline() {
        val ring = readRing(Core.shape(ringRequest(stroke)))
        stroke.clear()
        showStroke()
        setMode(Mode.MOVE)
        ring.onSuccess {
            remember()
            shapes.clear(); pin = null
            shapes.add(it.points)
            showArea()
        }.onFailure { status.text = it.message }
    }

    /** A pin at the phone's last known place. */
    private fun here() {
        if (checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.ACCESS_COARSE_LOCATION, Manifest.permission.ACCESS_FINE_LOCATION), LOCATE)
            return
        }
        val lm = getSystemService(LocationManager::class.java)
        val fix = lm.getProviders(true).mapNotNull { runCatching { lm.getLastKnownLocation(it) }.getOrNull() }.maxByOrNull { it.time }
        if (fix == null) { status.text = "No location yet: turn on location and try again"; return }
        remember()
        shapes.clear()
        pin = LatLng(fix.latitude, fix.longitude)
        map?.cameraPosition = CameraPosition.Builder().target(pin).zoom(9.0).build()
        showArea()
        stateHere(fix.latitude, fix.longitude)
    }

    override fun onRequestPermissionsResult(request: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(request, permissions, results)
        if (request == LOCATE && results.any { it == PackageManager.PERMISSION_GRANTED }) here()
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun freehand(e: MotionEvent): Boolean {
        val m = map ?: return false
        val at = m.projection.fromScreenLocation(PointF(e.x, e.y))
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> { stroke.clear(); stroke.add(doubleArrayOf(at.longitude, at.latitude)) }
            MotionEvent.ACTION_MOVE -> { stroke.add(doubleArrayOf(at.longitude, at.latitude)); showStroke() }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                stroke.add(doubleArrayOf(at.longitude, at.latitude))
                closeOutline()
            }
        }
        return true
    }

    private fun clearArea() {
        remember()
        pin = null
        shapes.clear()
        setMode(Mode.MOVE)
        showArea()
        showPins(emptyList())
    }

    private fun milesValue() = miles.text.toString().toDoubleOrNull() ?: 0.0

    private fun showArea() {
        val features = mutableListOf<Feature>()
        shapes.forEachIndexed { i, s -> features.add(polygon(s).apply { addNumberProperty("shape", i) }) }
        pin?.let { p ->
            features.add(Feature.fromGeometry(Point.fromLngLat(p.longitude, p.latitude)))
            if (milesValue() > 0) {
                readRing(Core.circle(WireOut().f64(p.latitude).f64(p.longitude).f64(milesValue()).bytes())).onSuccess { features.add(polygon(it.points)) }
            }
        }
        source("area")?.setGeoJson(FeatureCollection.fromFeatures(features))
        // The area's state starts being read in now (only the state searched last is when the app opens), so the
        // search doesn't wait on storage.
        (pin ?: shapes.firstOrNull()?.let { s -> LatLng(s.sumOf { it[1] } / s.size, s.sumOf { it[0] } / s.size) })?.let { at ->
            Thread { Core.warm(WireOut().f64(at.latitude).f64(at.longitude).bytes()) }.start()
        }
    }

    private fun showStroke() {
        val line = if (stroke.size > 1) listOf(Feature.fromGeometry(LineString.fromLngLats(stroke.map { Point.fromLngLat(it[0], it[1]) }))) else emptyList()
        source("stroke")?.setGeoJson(FeatureCollection.fromFeatures(line))
    }

    private fun showPins(pins: List<Pin>) {
        val features = pins.map { p ->
            Feature.fromGeometry(Point.fromLngLat(p.lon, p.lat)).apply {
                addStringProperty("color", String.format("#%06X", p.argb and 0xFFFFFF))
                // Faded: a store whose newest menu is over a week old (Rust lowers its alpha).
                addNumberProperty("opacity", if ((p.argb ushr 24) < 0xFF) 0.35f else 1f)
                addStringProperty("name", p.name)
                addNumberProperty("id", p.id)
                addStringProperty("label", p.label)
                addStringProperty("matches", "${p.matches} matches")
            }
        }
        source("stores")?.setGeoJson(FeatureCollection.fromFeatures(features))
        pinsKey.visibility = if (pins.isEmpty()) View.GONE else View.VISIBLE
    }

    private fun polygon(ring: List<DoubleArray>) = Feature.fromGeometry(Polygon.fromLngLats(listOf(ring.map { Point.fromLngLat(it[0], it[1]) })))

    private fun source(id: String) = map?.style?.getSourceAs<GeoJsonSource>(id)

    /** The state's outline, from the state file (`Core.layers`). */
    private fun showLayers() {
        if (map?.style == null) return
        val r = answer(Core.layers()).getOrNull() ?: return
        val rings = List(r.u32()) { List(r.u32()) { Point.fromLngLat(r.f64(), r.f64()) } }
        source("state")?.setGeoJson(FeatureCollection.fromFeatures(rings.map { Feature.fromGeometry(LineString.fromLngLats(it)) }))
    }

    private fun addLayers(style: Style) {
        for (id in listOf("area", "stroke", "stores", "handles", "state")) style.addSource(GeoJsonSource(id))
        style.addLayer(LineLayer("state-line", "state").withProperties(PropertyFactory.lineColor(Color.rgb(58, 63, 69)), PropertyFactory.lineWidth(2.5f)))
        style.addLayer(FillLayer("area-fill", "area").withProperties(PropertyFactory.fillColor(Color.rgb(47, 125, 79)), PropertyFactory.fillOpacity(0.12f)))
        style.addLayer(LineLayer("area-line", "area").withProperties(PropertyFactory.lineColor(Color.rgb(47, 125, 79)), PropertyFactory.lineWidth(2f)))
        style.addLayer(LineLayer("stroke-line", "stroke").withProperties(PropertyFactory.lineColor(Color.rgb(124, 58, 237)), PropertyFactory.lineWidth(3f)))
        style.addLayer(CircleLayer("stores-dot", "stores").withProperties(
            PropertyFactory.circleRadius(7f), PropertyFactory.circleColor(Expression.toColor(Expression.get("color"))),
            PropertyFactory.circleOpacity(Expression.get("opacity")), PropertyFactory.circleStrokeOpacity(Expression.get("opacity")),
            PropertyFactory.circleStrokeColor(Color.WHITE), PropertyFactory.circleStrokeWidth(1.5f)))
        style.addLayer(CircleLayer("handles-dot", "handles").withProperties(PropertyFactory.circleRadius(6f),
            PropertyFactory.circleColor(Color.WHITE), PropertyFactory.circleStrokeColor(Color.rgb(47, 125, 79)), PropertyFactory.circleStrokeWidth(2f)))
    }

    // ---- searching ----

    private fun search() {
        // The keyboard would cover the results.
        currentFocus?.let { v ->
            (getSystemService(INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager).hideSoftInputFromWindow(v.windowToken, 0)
            v.clearFocus()
        }
        val area = when {
            shapes.isNotEmpty() -> Area.Shapes(shapes.toList())
            pin != null -> Area.Point(pin!!.latitude, pin!!.longitude)
            // Nothing dropped: the middle of the map (home, or where Find went).
            else -> map?.cameraPosition?.target?.let { c -> pin = c; showArea(); Area.Point(c.latitude, c.longitude) }
                ?: run { status.text = "Type a ZIP code or city and tap Find first."; return }
        }
        // Searching from the Filters panel takes what's set in it.
        if (panel.visibility == View.VISIBLE) showPanel(false)
        val all = LinkedHashMap<String, Filter>(filters)
        if (chosenTypes.isNotEmpty()) all["productTypes"] = Filter.Texts(chosenTypes)
        size.text.toString().toDoubleOrNull()?.let { g -> all["sizesG"] = Filter.Numbers(((all["sizesG"] as? Filter.Numbers)?.values.orEmpty() + g).distinct()) }
        if (onSale.isChecked) all["onSaleOnly"] = Filter.Yes
        val wants = Wants(
            milesValue(), nearest.text.toString().toIntOrNull() ?: 0, group.isChecked, words.text.toString(),
            if (sortKey.isEmpty() && !sortDesc) "" else "${sortKey.ifEmpty { "price_per_g" }}:${if (sortDesc) "desc" else "asc"}", all,
            minutes.text.toString().toDoubleOrNull() ?: 0.0, false,
        )
        val req = Search.request("", area, wants, LIMIT)
        // Refresh by demand: the searched spot keeps its menus fresh on minime (a new one is filled right away).
        val at = pin ?: shapes.firstOrNull()?.let { s -> LatLng(s.sumOf { it[1] } / s.size, s.sumOf { it[0] } / s.size) }
        if (at != null) Thread { CheckIn.send(this, at.latitude to at.longitude) }.start()
        if (at == null) return run(req)
        // A spot in a state with no file on the phone would find nothing: offer that state first.
        status.text = "Searching…"
        work.execute {
            val st = Updates.at(at.latitude, at.longitude)
            val have = readStates(Core.states()).getOrDefault(emptyList()).map { it.state }.toSet()
            runOnUiThread {
                if (st == null || st in have) run(req)
                else Updates.offerFor(this, st, { status.text = it }, { run(req) }) { showStates(readStates(Core.states()), "downloaded"); showLayers(); run(req) }
            }
        }
    }

    /** Runs a search request (a new one, or a saved one) and shows it. */
    private fun run(req: ByteArray) {
        lastRequest = req
        status.text = "Searching…"
        work.execute {
            val t = SystemClock.elapsedRealtime()
            val found = Search.read(Core.search(req))
            val ms = SystemClock.elapsedRealtime() - t
            runOnUiThread { show(found, ms) }
        }
    }

    /** The rows to list: the cards are made a page at a time as the page scrolls down to them ([moreCards]). */
    private fun list(arranged: List<Row>, sponsored: Int) {
        shown = arranged
        cards = arrayOfNulls(arranged.size)
        sponsoredAt = sponsored
        cardsBox.removeAllViews()
        moreCards()
    }

    /** The next page of cards under the ones already on the page. */
    private fun moreCards() {
        val from = cardsBox.childCount
        if (from >= shown.size) return
        for (i in from until minOf(shown.size, from + CARDS_PAGE)) {
            val r = shown[i]
            val v = TextView(this).apply {
                text = cards[i] ?: card(r, i == sponsoredAt).also { cards[i] = it }
                textSize = 14f
                setTextColor(obtainStyledAttributes(intArrayOf(android.R.attr.textColorPrimary)).run { getColor(0, android.graphics.Color.BLACK).also { recycle() } })
                setLineSpacing(0f, 1.15f)
                setPadding(dp(14), dp(12), dp(14), dp(12))
                val tint = with(Ui) { licenseTint(r.license) }
                background = rounded(if (tint != 0) tint else Ui.SURFACE, Ui.LINE, 12)
                setOnClickListener {
                    if (i == 0 && r.storeId in Sponsors.ids()) Sponsors.count(this@MainActivity, r.storeId, true)
                    rowChoices(r)
                }
            }
            cardsBox.addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, if (i == 0) 0 else dp(6), 0, 0) })
        }
    }

    private fun show(found: Result<Found>, ms: Long) {
        list(emptyList(), -1)
        found.onSuccess { f ->
            // One sponsored store's best offer at the top, labeled (Sponsors.kt); the rest in the search's order.
            val (arranged, sponsored) = Sponsors.arrange(Hidden.filter(this, f.rows))
            list(arranged, sponsored)
            if (sponsored >= 0) Sponsors.count(this, arranged[sponsored].storeId, false)
            status.text = String.format(Locale.US, "%,d offers at %d stores", f.offers, f.stores) +
                (if (Search.withTimes) String.format(Locale.US, ": search %.0f ms, %d ms in all", f.ms, ms) else "") +
                f.warnings.joinToString("") { "\n⚠ $it" }
            lastPins = f.pins
            showPins(f.pins)
            facets = f.facets
            lastOffers = f.offers
            showTypes(f.facets["productTypes"].orEmpty())
            showSizes(f.facets["sizesG"].orEmpty())
            if (panel.visibility == View.VISIBLE) fillPanel()
            // The page stays where it is, map and all; scrolled down in the last search's cards, it goes to the first new card.
            scroller.post { if (scroller.scrollY > cardsBox.top) scroller.scrollTo(0, cardsBox.top) }
        }.onFailure { status.text = it.message }
    }

    // ---- the menus ----

    /**
     * A drop-down: a closed box showing the choice with ▾, a list when tapped; [picked] gets the position the person
     * chose (not the ones the code sets, [settingMenus]), the one already shown included.
     */
    private fun dropDown(picked: (Int) -> Unit): Spinner = object : Spinner(this, Spinner.MODE_DROPDOWN) {
        override fun setSelection(position: Int) {
            val same = position == selectedItemPosition
            super.setSelection(position)
            if (same && !settingMenus) picked(position)
        }
    }.apply {
        background = rounded(Ui.SOFT, radius = 18)
        setPadding(0, 0, 0, 0)
        setPopupBackgroundDrawable(rounded(Ui.SURFACE, Ui.LINE, 12))
        onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
            // Android also calls this after a layout for the choice the code set (tag): only a different one the person picked counts.
            override fun onItemSelected(p: AdapterView<*>?, v: View?, i: Int, id: Long) {
                if (settingMenus || i == tag) return
                tag = i
                picked(i)
            }
            override fun onNothingSelected(p: AdapterView<*>?) {}
        }
    }

    /** Fills a drop-down: [closed] is what the shut box says for each choice, [open] what the list says. */
    private fun Spinner.choices(closed: List<String>, open: List<String>, at: Int) {
        val ctx = this@MainActivity
        adapter = object : ArrayAdapter<String>(ctx, android.R.layout.simple_list_item_1, open) {
            override fun getView(position: Int, convertView: View?, parent: android.view.ViewGroup) = TextView(ctx).apply {
                text = "${closed.getOrElse(position) { "" }} ▾"
                textSize = 14f
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
                gravity = android.view.Gravity.CENTER
                typeface = android.graphics.Typeface.DEFAULT_BOLD
                setTextColor(Ui.NAV)
                setPadding(dp(8), dp(10), dp(8), dp(10))
            }
            override fun getDropDownView(position: Int, convertView: View?, parent: android.view.ViewGroup) = TextView(ctx).apply {
                text = open[position]
                textSize = 16f
                setTextColor(Ui.NAV)
                if (position == selectedItemPosition) typeface = android.graphics.Typeface.DEFAULT_BOLD
                setPadding(dp(16), dp(12), dp(16), dp(12))
            }
        }
        settingMenus = true
        val i = at.coerceIn(0, maxOf(0, open.size - 1))
        tag = i
        setSelection(i, false)
        settingMenus = false
    }

    /** The types the Types list offers (with their counts after a search); a ticked one the search didn't list stays. */
    private fun showTypes(choices: List<Choice>) {
        typeChoices = choices + chosenTypes.filter { t -> choices.none { it.value == t } }.map { Choice(it, -1, it) }
        typeButton.text = when (chosenTypes.size) {
            0 -> "All types ▾"
            1 -> "${typeName(chosenTypes[0])} ▾"
            else -> "${chosenTypes.size} types ▾"
        }
    }

    private fun typeName(value: String) = typeChoices.firstOrNull { it.value == value }?.label?.ifEmpty { null } ?: value

    /** A type's line in a list: its name, and its count after a search. */
    private fun typeLine(c: Choice) = c.label.ifEmpty { c.value }.let { if (c.count >= 0) String.format(Locale.US, "%s (%,d)", it, c.count) else it }

    /** The Types list: every type with a check mark, as many ticked as wanted. */
    private fun chooseTypes() {
        val choices = typeChoices
        val picked = choices.map { it.value in chosenTypes }.toBooleanArray()
        AlertDialog.Builder(this).setTitle("Product types")
            .setMultiChoiceItems(choices.map(::typeLine).toTypedArray(), picked) { _, i, on -> picked[i] = on }
            .setPositiveButton("OK") { _, _ -> pickTypes(choices.filterIndexed { i, _ -> picked[i] }.map { it.value }) }
            .setNeutralButton("All types") { _, _ -> pickTypes(emptyList()) }
            .setNegativeButton("Cancel", null).show()
    }

    /** The types ticked: only their cards. With results on the page it searches again, unless [searchNow] is off. */
    private fun pickTypes(values: List<String>, searchNow: Boolean = true) {
        if (values == chosenTypes) return
        // Another type's sizes differ: the sizes chosen for the last one go.
        size.setText("")
        filters.remove("sizesG")
        chosenTypes = values
        // Edibles and drinks compare by THC, not weight: their sort follows the type.
        val dose = values.isNotEmpty() && values.all { it == "Edibles" || it == "Drinks" }
        if (dose && sortKey == "") sortKey = "price_per_100mg_thc"
        if (!dose && sortKey == "price_per_100mg_thc") sortKey = ""
        showTypes(typeChoices)
        showSorts()
        if (searchNow && lastRequest != null) search()
    }

    /** The Sort list, dropped down from its button. */
    private fun chooseSort() {
        val menu = android.widget.PopupMenu(this, sortButton)
        // Price per 100 mg of THC is how edibles and drinks compare: it's offered only when those are the types ticked.
        val dose = chosenTypes.isNotEmpty() && chosenTypes.all { it == "Edibles" || it == "Drinks" }
        SORTS.forEachIndexed { i, (label, key, _) ->
            if (key != "price_per_100mg_thc" || dose) menu.menu.add(0, i, i, if (key == sortKey) "✓ $label" else label)
        }
        menu.setOnMenuItemClickListener { item ->
            val (_, key, highFirst) = SORTS[item.itemId]
            if (key != sortKey) {
                sortKey = key
                sortDesc = highFirst
                showSorts()
                if (lastRequest != null) search()
            }
            true
        }
        menu.show()
    }

    /**
     * The sizes the area sells for the chosen type, smallest first, each with its count; a size over the state's
     * purchase limit says so. Only with one type chosen (the sizes of everything at once mean little). Shown in the
     * Filters panel's Size menu.
     */
    private fun showSizes(choices: List<Choice>) {
        sizeChoices = if (sizeType() == null) emptyList() else choices.filter { it.value.toDoubleOrNull() != null }.sortedBy { it.value.toDouble() }
    }

    /** The one type whose sizes the Filters panel lists: the one ticked, else the type that holds every offer the last search found ("flower" typed). */
    private fun sizeType(): String? = chosenTypes.singleOrNull() ?: typeChoices.firstOrNull { it.count > 0 && it.count == lastOffers }?.value

    /** A flower size by the name stores sell it under: 3.5 g is an eighth, 28 g an ounce. */
    private fun sizeName(g: Double): String {
        val names = mapOf(3.5 to "Eighth", 7.0 to "Quarter", 14.0 to "Half ounce", 28.0 to "Ounce")
        val grams = String.format(Locale.US, "%s g", if (g == Math.floor(g)) g.toLong().toString() else g.toString())
        return names[g]?.takeIf { sizeType() == "Flower" }?.let { "$it, $grams" } ?: grams
    }

    /** The Sort button shows the chosen sort; ⇅ shows its direction and turns it around. */
    private fun showSorts() {
        sortButton.text = "Sort: ${(SORTS.firstOrNull { it.second == sortKey } ?: SORTS[0]).first} ▾"
        reverseButton.text = if (sortDesc) "⇅ ↓" else "⇅ ↑"
    }

    // ---- the state menu ----

    /** The state menu: the phone's states, then "Add a state…"; shows the state the map is in. */
    private fun showStateMenu(at: String? = null) {
        work.execute {
            val have = readStates(Core.states()).getOrDefault(emptyList()).map { it.state }
            runOnUiThread {
                val now = at ?: stateCodes.getOrNull(stateMenu.selectedItemPosition) ?: have.firstOrNull()
                stateCodes = have
                // A state not on the phone (Find went there) shows in the box; its place in the list is "Add a state…".
                val closed = have + (if (now != null && now !in have) now else "State")
                val open = have.map { "$it  ${STATE_NAMES[it] ?: it}" } + "Add a state…"
                stateMenu.choices(closed, open, have.indexOf(now).let { if (it >= 0) it else have.size })
            }
        }
    }

    /** A state picked in the state menu: the map moves to it; "Add a state…" offers the server's states. */
    private fun pickState(i: Int) {
        val code = stateCodes.getOrNull(i)
        if (code == null) {
            Updates.offerStates(this, { if (it.isNotEmpty()) status.text = it }) { showStates(readStates(Core.states()), "downloaded"); showLayers(); showStateMenu() }
            showStateMenu()
            return
        }
        val name = STATE_NAMES[code] ?: code
        status.text = "Finding $name…"
        work.execute {
            val found = readPlaces(Core.places(WireOut().text("$name, United States").u8(0).bytes())).getOrNull()?.firstOrNull()
            runOnUiThread {
                if (found == null) { status.text = "Couldn't find $name on the map"; return@runOnUiThread }
                // Only the map moves: the pin and shapes stay where they were put.
                status.text = ""
                val m = map ?: return@runOnUiThread
                if (found.box.none { it.isNaN() }) {
                    m.animateCamera(CameraUpdateFactory.newLatLngBounds(LatLngBounds.from(found.box[3], found.box[2], found.box[1], found.box[0]), 60))
                } else {
                    m.animateCamera(CameraUpdateFactory.newLatLngZoom(LatLng(found.lat, found.lon), 6.0))
                }
                showStateMenu(code)
            }
        }
    }

    /** "10ct", "10 pack", "20pk" in a name: the pieces in the package. */
    private fun packCount(name: String): Int? =
        Regex("""(\d{1,3})\s*-?\s*(?:ct|count|pk|pack|pcs?|pieces?)\b""", RegexOption.IGNORE_CASE).find(name)?.groupValues?.get(1)?.toIntOrNull()?.takeIf { it > 1 }

    private fun num(x: Double) = if (x == Math.floor(x)) String.format(Locale.US, "%.0f", x) else String.format(Locale.US, "%.1f", x)

    /**
     * A result as a card: the product in bold, the price large and green, then size, THC, the store and the deal.
     * Edibles and drinks show their pieces and total THC ("10 ct · 100 mg THC, 10 mg each") and price per 100 mg, never
     * a weight in grams or a THC percent.
     */
    private fun card(r: Row, sponsored: Boolean = false): CharSequence {
        fun money(x: Double) = String.format(Locale.US, "$%.2f", x)
        val dose = r.type == "Edibles" || r.type == "Drinks"
        val who = when (r.license) { "medical" -> "Medical · "; "recreational" -> "Rec · "; else -> "" }
        val stock = when { r.stock == 0L -> " · sold out"; r.stock in 1..5 -> " · ${r.stock} left"; else -> "" }
        val size: String
        val thc: String
        if (dose) {
            val pieces = packCount(r.name)
            val total = r.thcMg.takeIf { !it.isNaN() && it > 0 }
            // One piece's THC: the source's own number when it's in mg and less than the package's, else total / pieces.
            val each = r.thc.takeIf { !it.isNaN() && r.thcUnit == "mg" && (total == null || it < total) }
                ?: if (total != null && pieces != null) total / pieces else null
            size = listOfNotNull(pieces?.let { "$it ct" }, total?.let { "${num(it)} mg THC" }).joinToString(" · ").ifEmpty { r.label }
            thc = if (each != null && pieces != null) " · ${num(each)} mg each" else ""
        } else {
            size = r.label.ifEmpty { if (r.weightG.isNaN()) "" else "${num(r.weightG)} g" }
            thc = if (r.thc.isNaN()) "" else if (r.thcUnit == "%") " · THC ${num(r.thc)}%" else " · THC ${num(r.thc)} ${r.thcUnit}"
        }
        val unit = if (dose) {
            if (r.per100.isNaN()) "" else " · ${money(r.per100)}/100mg" + if (r.typicalPer100.isNaN()) "" else " (typical ${money(r.typicalPer100)})"
        } else {
            (if (r.pricePerG.isNaN()) "" else " · ${money(r.pricePerG)}/g" + if (r.typicalPerG.isNaN()) "" else " (typical ${money(r.typicalPerG)})") +
                // What a gram of THC costs, when that's the sort.
                if (sortKey == "price_per_g_thc" && !r.pricePerG.isNaN() && r.thcUnit == "%" && r.thc > 1 && r.thc <= 100) " · ${money(r.pricePerG / (r.thc / 100))}/g THC" else ""
        }
        val was = if (!r.original.isNaN() && r.original > r.effPrice) "  was ${money(r.original)}" else ""
        val tax = if (r.afterTax.isNaN()) "" else "${money(r.afterTax)} after tax"
        val drive = if (r.driveMin.isNaN()) "" else String.format(Locale.US, " · %.0f min drive", r.driveMin)
        val others = if (r.groupOffers > 1) "\n${r.groupOffers} offers at ${r.groupStores} stores" else ""

        val out = android.text.SpannableStringBuilder()
        fun add(text: String, vararg spans: Any) {
            val start = out.length
            out.append(text)
            for (sp in spans) out.setSpan(sp, start, out.length, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        if (sponsored) add("Sponsored\n", android.text.style.StyleSpan(android.graphics.Typeface.BOLD), android.text.style.RelativeSizeSpan(0.85f),
            android.text.style.ForegroundColorSpan(0xffb45309.toInt()))
        add(r.name, android.text.style.StyleSpan(android.graphics.Typeface.BOLD), android.text.style.RelativeSizeSpan(1.12f))
        add("\n")
        add(money(r.effPrice), android.text.style.StyleSpan(android.graphics.Typeface.BOLD), android.text.style.RelativeSizeSpan(1.35f),
            android.text.style.ForegroundColorSpan(Ui.PRICE))
        add(was, android.text.style.StrikethroughSpan(), android.text.style.ForegroundColorSpan(Ui.MUTED))
        add(unit)
        add("\n$who${if (r.brand.isEmpty()) "" else "${r.brand} · "}$size$thc$stock")
        add("\n${r.store}, ${r.city} · ${num(r.miles)} mi$drive", android.text.style.ForegroundColorSpan(Ui.NAV))
        if (tax.isNotEmpty()) add("\n$tax", android.text.style.ForegroundColorSpan(Ui.MUTED))
        add(others, android.text.style.ForegroundColorSpan(Ui.MUTED))
        if (r.reasons.isNotEmpty()) add("\n${r.reasons}", android.text.style.ForegroundColorSpan(0xffc2410c.toInt()))
        // The notes repeat the menu's age that the reasons already give ("menu 4 d old" twice on one card).
        val said = r.reasons.split("; ").toSet()
        val notes = r.notes.split("; ").filter { it.isNotEmpty() && it !in said }.joinToString("; ")
        if (notes.isNotEmpty()) add("\n$notes", android.text.style.ForegroundColorSpan(Ui.MUTED), android.text.style.RelativeSizeSpan(0.9f))
        return out
    }

    /** A tapped row: its product page, or the cart. */
    private fun rowChoices(r: Row) {
        val choices = mutableListOf<Pair<String, () -> Unit>>(
            "Product page" to { startActivity(Intent(this, ProductActivity::class.java).putExtra("item", r.itemId)) },
            "Store page: ${r.store}" to { startActivity(Intent(this, StoreActivity::class.java).putExtra("store", r.storeId)) },
            "Add to trip" to { status.text = addToCart(r.itemId, r.tier).fold({ "Added to the trip: ${r.name} at ${r.store}" }, { it.message }) },
            "Navigate to ${r.store}" to { openStore(r.storeId) },
            "Share this deal" to { shareDeal(r) },
            "This price is wrong: hide it" to {
                Hidden.hide(this, r.itemId, r.tier)
                lastRequest?.let(::run)
            },
        )
        if (r.brand.isNotEmpty()) choices += "Every ${r.brand} price in the state" to { brandPage(r.brand) }
        if (lastPins.size > 1) choices += "Compare ${r.store} with another store" to { compareStores(r) }
        AlertDialog.Builder(this).setTitle(r.name).setItems(choices.map { it.first }.toTypedArray()) { _, i -> choices[i].second() }.show()
    }

    /** Sends one offer as text (a message to a friend): what, the price, where, and its menu page. */
    private fun shareDeal(r: Row) {
        val was = if (!r.original.isNaN() && r.original > r.effPrice) String.format(Locale.US, " (was $%.2f)", r.original) else ""
        val size = r.label.ifEmpty { if (r.weightG.isNaN()) "" else "${num(r.weightG)} g" }
        val text = String.format(Locale.US, "%s%s: $%.2f%s at %s, %s (%.1f mi). Found with potHole.", r.name,
            if (size.isEmpty()) "" else " $size", r.effPrice, was, r.store, r.city, r.miles)
        startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).apply { type = "text/plain"; putExtra(Intent.EXTRA_TEXT, text) }, "Share this deal"))
    }

    /** A brand's page: every price of it in the last search's state, cheapest per gram first. */
    private fun brandPage(brand: String) {
        filters.clear()
        filters["brands"] = Filter.Texts(listOf(brand.lowercase()))
        chosenTypes = emptyList()
        showTypes(typeChoices)
        size.setText("")
        words.setText("")
        showFilterCount()
        status.text = "Every $brand price in the state…"
        run(Search.request("", Area.WholeState, Wants(0.0, 0, false, "", "", LinkedHashMap(filters)), LIMIT))
    }

    /**
     * Store against store: the products both carry, each with both prices, the cheaper one first in the list. The
     * other store comes from the last search's stores.
     */
    private fun compareStores(a: Row) {
        val others = lastPins.filter { it.id != a.storeId }.sortedBy { it.name }
        AlertDialog.Builder(this).setTitle("Compare ${a.store} with").setItems(others.map { it.name }.toTypedArray()) { _, i ->
            val b = others[i]
            status.text = "Comparing ${a.store} and ${b.name}…"
            work.execute {
                val req = Search.request("", Area.WholeState, Wants(0.0, 0, false, "", "price:asc", mapOf("storeIds" to Filter.Ids(listOf(a.storeId, b.id)))), 5000)
                val found = Search.read(Core.search(req))
                runOnUiThread {
                    found.onFailure { status.text = it.message }.onSuccess { f -> showComparison(a.storeId, a.store, b.id, b.name, f.rows) }
                }
            }
        }.show()
    }

    private fun showComparison(aId: Int, aName: String, bId: Int, bName: String, rows: List<Row>) {
        fun key(r: Row) = r.name.lowercase().replace(Regex("[^a-z0-9.]+"), " ").trim() + "|" + r.label.lowercase()
        val a = rows.filter { it.storeId == aId }.groupBy(::key).mapValues { e -> e.value.minOf { it.effPrice } }
        val b = rows.filter { it.storeId == bId }.groupBy(::key).mapValues { e -> e.value.minOf { it.effPrice } }
        val both = a.keys.intersect(b.keys).map { k -> Triple(k, a.getValue(k), b.getValue(k)) }.sortedByDescending { kotlin.math.abs(it.second - it.third) }
        val aWins = both.count { it.second < it.third }
        val bWins = both.count { it.third < it.second }
        val lines = both.joinToString("\n") { (k, pa, pb) ->
            val (name, label) = k.substringBefore('|') to k.substringAfter('|')
            String.format(Locale.US, "%s%s: %s $%.2f · %s $%.2f", name, if (label.isEmpty()) "" else " ($label)", aName, pa, bName, pb)
        }
        val head = if (both.isEmpty()) "No products found at both stores." else
            String.format(Locale.US, "%d products at both. %s is cheaper on %d, %s on %d, the same on %d. Biggest differences first.\n\n",
                both.size, aName, aWins, bName, bWins, both.size - aWins - bWins)
        val view = android.widget.ScrollView(this).apply {
            addView(android.widget.TextView(this@MainActivity).apply { text = head + lines; textSize = 15f; setTextColor(Ui.NAV); setPadding(dp(16), dp(8), dp(16), dp(8)) })
        }
        AlertDialog.Builder(this).setTitle("$aName and $bName").setView(view).setPositiveButton("Close", null).show()
        status.text = ""
    }

    private fun openStore(storeId: Int) {
        val p = lastPins.firstOrNull { it.id == storeId } ?: return
        Nav.one(this, Nav.Place(p.id, p.name, p.lat, p.lon))
    }

    private var lastPins: List<Pin> = emptyList()

    /** Saves the last search with a name and an alert (`alerts.ts`'s kinds). */
    private fun saveSearch() {
        val req = lastRequest ?: run { status.text = "Search first, then save it"; return }
        val name = EditText(this).apply { hint = "Name"; setText(words.text) }
        val kinds = listOf("No alert" to "", "A new low" to "new_low", "A drop of 10%" to "drop", "New matches" to "new_match",
            "The cheapest store changes" to "follow_cheapest")
        val kind = Spinner(this).apply { adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, kinds.map { it.first }) }
        AlertDialog.Builder(this).setTitle("Save search").setView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(name)
            addView(kind)
        }).setPositiveButton("Save") { _, _ ->
            val w = WireOut().u8(8).text(name.text.toString().ifBlank { "Search" }).u32(req.size)
            for (b in req) w.u8(b.toInt() and 0xFF)
            w.text(kinds[kind.selectedItemPosition].second).f64(10.0)
            status.text = answer(Core.profile(w.bytes())).fold({ "Saved" }, { it.message })
        }.setNegativeButton("Cancel", null).show()
    }

    /** A price tracker of the last search's area, with its filters. */
    private fun trackArea() {
        val req = lastRequest ?: run { status.text = "Search an area first, then track it"; return }
        Track.make(this, "Track this area", words.text.toString().ifBlank { "This area" }, { status.text = it }) { w ->
            w.u8(0).u32(req.size)
            for (b in req) w.u8(b.toInt() and 0xFF)
        }
    }

    /** A saved search opened from the Saved screen. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.getByteArrayExtra("request")?.let(::run)
        // The update notification tapped while the app is open.
        if (intent.getBooleanExtra(AppUpdate.EXTRA_INSTALL, false)) AppUpdate.installFromNotice(this)
    }

    // ---- the Filters dialog ----

    /** One filter in the dialog: its title, the search's name for it, and what it takes. */
    private class Choosable(val title: String, val name: String, val kind: Kind, val facet: String? = null, val fixed: List<String> = emptyList())

    private enum class Kind { LIST, IDS, NUMBER, YES, ONE_OF }

    /**
     * The Filters panel opened ([on]) or shut. Open, it drops down under the menus in the cards' place, so it's in
     * reach wherever the page is scrolled to; shut, the cards come back where they were.
     */
    private fun showPanel(on: Boolean) {
        val was = panel.visibility == View.VISIBLE
        if (on && !was) panelBefore = PanelBefore(LinkedHashMap(filters), onSale.isChecked, size.text.toString(), chosenTypes, sortKey)
        if (on) fillPanel()
        panel.visibility = if (on) View.VISIBLE else View.GONE
        scroller.visibility = if (on) View.GONE else View.VISIBLE
        showFilterCount()
        // While the panel is open the back button backs out of it (Cancel) instead of leaving the app.
        if (android.os.Build.VERSION.SDK_INT >= 33 && on != was) {
            if (on) {
                val c = android.window.OnBackInvokedCallback { cancelPanel() }
                onBackInvokedDispatcher.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, c)
                backCatch = c
            } else {
                (backCatch as? android.window.OnBackInvokedCallback)?.let(onBackInvokedDispatcher::unregisterOnBackInvokedCallback)
                backCatch = null
            }
        }
    }

    /** Cancel: the panel shuts and everything set in it goes back to how it was when it opened. */
    private fun cancelPanel() {
        panelBefore?.let { b ->
            filters.clear()
            filters.putAll(b.filters)
            onSale.isChecked = b.onSale
            chosenTypes = b.types
            sortKey = b.sortKey
            size.setText(b.size)
            showTypes(typeChoices)
            showSorts()
        }
        showPanel(false)
    }

    @Deprecated("Phones before Android 13")
    override fun onBackPressed() {
        @Suppress("DEPRECATION")
        if (panel.visibility == View.VISIBLE) cancelPanel() else super.onBackPressed()
    }

    /**
     * The Filters panel's sections, as the web app's side panel had them: Products (what is left out by kind, size,
     * strain, price and THC), Brands, stores and deals, and Buying as. Lists come from the last search, with counts.
     */
    private fun fillPanel() {
        panelBody.removeAllViews()
        fun add(v: View) = panelBody.addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, dp(4), 0, 0) })
        fun heading(s: String) = add(text(s, 17f))
        fun label(s: String) = add(text(s, 14f).apply { setTextColor(Ui.MUTED); setPadding(dp(2), dp(6), 0, 0) })
        /** Check boxes, two to a line; [set] gets the one ticked or cleared. */
        fun boxes(items: List<Pair<String, Boolean>>, set: (Int, Boolean) -> Unit) {
            for (pair in items.withIndex().chunked(2)) add(LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                for ((i, item) in pair) addView(CheckBox(this@MainActivity).apply {
                    text = item.first
                    isChecked = item.second
                    setOnCheckedChangeListener { _, on -> set(i, on) }
                }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            })
        }
        /** A list to pick several from: check boxes when it's short, a list with check marks behind a button when it's long
         *  (brands, stores). */
        fun many(c: Choosable) {
            val now = when (val f = filters[c.name]) {
                is Filter.Texts -> f.values
                is Filter.Ids -> f.values.map { id -> c.facet?.let { facets[it] }.orEmpty().firstOrNull { it.value == id.toString() }?.label?.ifEmpty { null } ?: id.toString() }
                else -> emptyList()
            }
            label(c.title)
            val choices = c.facet?.let { facets[it].orEmpty() } ?: c.fixed.map { Choice(it, 0, "") }
            if (choices.isEmpty()) { add(text("Search first, then choose from what's there", 14f)); return }
            if (choices.size <= SHORT_LIST && c.kind == Kind.LIST) {
                val picked = (filters[c.name] as? Filter.Texts)?.values.orEmpty().toMutableSet()
                boxes(choices.map { ch ->
                    val name = ch.label.ifEmpty { ch.value }
                    (if (ch.count > 0) String.format(Locale.US, "%s (%,d)", name, ch.count) else name) to (ch.value in picked)
                }) { i, on ->
                    if (on) picked.add(choices[i].value) else picked.remove(choices[i].value)
                    if (picked.isEmpty()) filters.remove(c.name) else filters[c.name] = Filter.Texts(choices.map { it.value }.filter { it in picked })
                    filtersButton.text = filtersLabel()
                }
                return
            }
            add(button(if (now.isEmpty()) "Any ▾" else "${now.joinToString(", ")} ▾") { chooseOne(c) }.apply {
                gravity = android.view.Gravity.START or android.view.Gravity.CENTER_VERTICAL
                maxLines = 2
                ellipsize = android.text.TextUtils.TruncateAt.END
            })
        }
        /** One of a few that can't go together: every choice in view, one of them marked. */
        fun one(title: String, name: String, options: List<Pair<String, String>>) {
            label(title)
            val now = (filters[name] as? Filter.Text)?.value ?: ""
            add(android.widget.RadioGroup(this).apply {
                orientation = if (options.sumOf { it.second.length } <= 36) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL
                for ((v, shown) in options) addView(android.widget.RadioButton(this@MainActivity).apply {
                    id = View.generateViewId()
                    text = shown
                    tag = v
                    isChecked = v == now
                })
                setOnCheckedChangeListener { g, id ->
                    val v = g.findViewById<View>(id)?.tag as? String ?: return@setOnCheckedChangeListener
                    if (v.isEmpty()) filters.remove(name) else filters[name] = Filter.Text(v)
                    filtersButton.text = filtersLabel()
                }
            })
        }
        /** A number typed in (empty for none). */
        fun number(title: String, name: String) = field(title, (filters[name] as? Filter.Number)?.value?.let { num(it) } ?: "",
            InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL).apply {
            addTextChangedListener(object : android.text.TextWatcher {
                override fun afterTextChanged(e: android.text.Editable?) {
                    val v = e?.toString()?.toDoubleOrNull()
                    if (v == null) this@MainActivity.filters.remove(name) else this@MainActivity.filters[name] = Filter.Number(v)
                    filtersButton.text = filtersLabel()
                }
                override fun beforeTextChanged(t: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun onTextChanged(t: CharSequence?, a: Int, b: Int, c: Int) {}
            })
        }
        /** A yes or no. */
        fun yes(title: String, name: String) = add(CheckBox(this).apply {
            text = title
            isChecked = this@MainActivity.filters.containsKey(name)
            setOnCheckedChangeListener { _, on -> if (on) this@MainActivity.filters[name] = Filter.Yes else this@MainActivity.filters.remove(name); filtersButton.text = filtersLabel() }
        })

        fun ends() = add(row(button("Cancel") { cancelPanel() },
            button("Clear all") { filters.clear(); onSale.isChecked = false; size.setText(""); showFilterCount() },
            button("Show results", primary = true) { showPanel(false); search() }))
        ends()

        heading("Products")
        label("Product types (none ticked: all types)")
        // Two columns of check marks; ticking sets the types, and Show results searches.
        for (pair in typeChoices.chunked(2)) {
            add(LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                for (c in pair) addView(CheckBox(this@MainActivity).apply {
                    text = typeLine(c)
                    isChecked = c.value in chosenTypes
                    setOnCheckedChangeListener { _, on ->
                        pickTypes(typeChoices.map { it.value }.filter { if (it == c.value) on else it in chosenTypes }, searchNow = false)
                        fillPanel()
                    }
                }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            })
        }
        label("Sizes (none ticked: all sizes)")
        if (sizeType() == null || sizeChoices.isEmpty()) {
            add(text(if (sizeType() == null) "Tick one product type for its sizes" else "Search for this type's sizes", 14f))
        } else {
            val picked = (filters["sizesG"] as? Filter.Numbers)?.values.orEmpty().toMutableSet()
            boxes(sizeChoices.map { c ->
                (String.format(Locale.US, "%s (%,d)", sizeName(c.value.toDouble()), c.count) + if (c.label.isNotEmpty()) " · ${c.label}" else "") to (c.value.toDouble() in picked)
            }) { i, on ->
                val g = sizeChoices[i].value.toDouble()
                if (on) picked.add(g) else picked.remove(g)
                if (picked.isEmpty()) filters.remove("sizesG") else filters["sizesG"] = Filter.Numbers(picked.sorted())
                filtersButton.text = filtersLabel()
            }
        }
        if (chosenTypes.isEmpty() || "Flower" in chosenTypes) {
            many(Choosable("Flower kind", "flowerKinds", Kind.LIST, "flowerKinds"))
            many(Choosable("Hide flower kinds", "excludeFlowerKinds", Kind.LIST, "flowerKinds"))
        }
        many(Choosable("Shelf", "tiers", Kind.LIST, "tiers"))
        many(Choosable("Terpenes", "terpenes", Kind.LIST, "terpenes"))
        many(Choosable("Concentrate or vape type", "forms", Kind.LIST, "forms"))
        many(Choosable("Strain type", "strainTypes", Kind.LIST, "strainTypes"))
        one("Infused flower and pre-rolls", "infused", listOf("" to "Show all", "only" to "Infused only", "exclude" to "Hide infused"))
        label("Price and THC")
        add(row(number("Min price $", "minPrice"), number("Max price $", "maxPrice")))
        add(row(number("Max $/gram", "maxPricePerG"), number("Min THC %", "minThcPct")))
        add(CheckBox(this).apply {
            text = "On sale only"
            isChecked = onSale.isChecked
            setOnCheckedChangeListener { _, on -> onSale.isChecked = on; filtersButton.text = filtersLabel() }
        })
        yes("Open now", "openNow")
        yes("Hide prices with data problems", "hideFlagged")

        heading("Brands, stores and deals")
        many(Choosable("Only these brands", "brands", Kind.LIST, "brands"))
        many(Choosable("Hide these brands", "excludeBrands", Kind.LIST, "brands"))
        many(Choosable("Only these stores", "storeIds", Kind.IDS, "stores"))
        many(Choosable("Hide these stores", "excludeStoreIds", Kind.IDS, "stores"))
        many(Choosable("Store offers", "services", Kind.LIST, fixed = SERVICES))
        many(Choosable("Deals", "dealKinds", Kind.LIST, fixed = DEALS))

        heading("Buying as")
        one("Medical or recreational", "license", listOf("" to "Medical or recreational", "medical" to "Medical card holder", "recreational" to "Recreational (no card)"))

        ends()
    }

    private fun chooseOne(c: Choosable) {
        val b = AlertDialog.Builder(this).setTitle(c.title)
        when (c.kind) {
            Kind.LIST, Kind.IDS -> {
                // The choices the last search found, with their counts; fixed ones for deals and store offers.
                val choices = c.facet?.let { facets[it].orEmpty() } ?: c.fixed.map { Choice(it, 0, "") }
                if (choices.isEmpty()) { status.text = "Search first, then choose from what's there"; return }
                val now = when (val f = filters[c.name]) {
                    is Filter.Texts -> f.values.toSet()
                    is Filter.Ids -> f.values.map { it.toString() }.toSet()
                    else -> emptySet()
                }
                val picked = choices.map { it.value in now }.toBooleanArray()
                val labels = choices.map { ch ->
                    val name = ch.label.ifEmpty { ch.value }
                    if (ch.count > 0) String.format(Locale.US, "%s (%,d)", name, ch.count) else name
                }.toTypedArray()
                b.setMultiChoiceItems(labels, picked) { _, i, on -> picked[i] = on }
                b.setPositiveButton("OK") { _, _ ->
                    val values = choices.filterIndexed { i, _ -> picked[i] }.map { it.value }
                    when {
                        values.isEmpty() -> filters.remove(c.name)
                        c.kind == Kind.IDS -> filters[c.name] = Filter.Ids(values.mapNotNull { it.toIntOrNull() })
                        else -> filters[c.name] = Filter.Texts(values)
                    }
                    showFilterCount()
                }
            }
            Kind.NUMBER -> {
                val input = EditText(this).apply {
                    inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
                    (this@MainActivity.filters[c.name] as? Filter.Number)?.let { setText(it.value.toString()) }
                }
                b.setView(input).setPositiveButton("OK") { _, _ ->
                    val v = input.text.toString().toDoubleOrNull()
                    if (v == null) filters.remove(c.name) else filters[c.name] = Filter.Number(v)
                    showFilterCount()
                }
            }
            Kind.YES -> {
                val on = filters.containsKey(c.name)
                b.setMessage(if (on) "On" else "Off")
                    .setPositiveButton(if (on) "Turn off" else "Turn on") { _, _ ->
                        if (on) filters.remove(c.name) else filters[c.name] = Filter.Yes
                        showFilterCount()
                    }
            }
            Kind.ONE_OF -> {
                val options = listOf("Any") + c.fixed
                val now = (filters[c.name] as? Filter.Text)?.value
                b.setSingleChoiceItems(options.toTypedArray(), options.indexOf(now).coerceAtLeast(0)) { d, i ->
                    if (i == 0) filters.remove(c.name) else filters[c.name] = Filter.Text(options[i])
                    showFilterCount()
                    d.dismiss()
                }
            }
        }
        b.setNegativeButton("Cancel", null).show()
    }

    /** "Filters ▾", with how many are set. */
    private fun filtersLabel(): String {
        val n = filters.size + (if (onSale.isChecked) 1 else 0) + (if (size.text.isNotBlank()) 1 else 0)
        return if (n == 0) "Filters ▾" else "Filters ($n) ▾"
    }

    /** The Filters button's count, and the panel again when it's open (a list picked in it). */
    private fun showFilterCount() {
        filtersButton.text = filtersLabel()
        if (::panel.isInitialized && panel.visibility == View.VISIBLE) fillPanel()
    }

    // ---- state files ----

    /**
     * The first launch's question: the home ZIP code (refresh by demand, PLAN-REWRITE.md; 35 miles around it, which
     * Settings can change). Asked once; "Not now" leaves it for Settings. Then [then].
     */
    private fun askHome(then: () -> Unit) {
        HomeArea.markAsked(this)
        val zip = EditText(this).apply { hint = "ZIP code"; inputType = InputType.TYPE_CLASS_NUMBER }
        AlertDialog.Builder(this).setTitle("Your home ZIP code")
            .setMessage("potHole keeps the stores around home fresh and shows the deals near it first. You can change it in Settings.")
            .setView(zip)
            .setPositiveButton("Save") { _, _ ->
                val z = zip.text.toString().trim()
                if (!Regex("\\d{5}").matches(z)) { status.text = "A ZIP code is 5 digits: set it in Settings."; then(); return@setPositiveButton }
                work.execute {
                    val found = readPlaces(Core.places(WireOut().text(z).u8(0).bytes())).getOrNull()?.firstOrNull()
                    if (found != null) {
                        HomeArea.set(this, Home(z, found.label, found.lat, found.lon, 35.0))
                        CheckIn.send(this)
                    }
                    runOnUiThread {
                        status.text = if (found != null) "Home: ${found.label}, 35 miles around." else "Couldn't look up $z: set it in Settings."
                        if (found != null) map?.cameraPosition = CameraPosition.Builder().target(LatLng(found.lat, found.lon)).zoom(8.5).build()
                        then()
                    }
                }
            }
            .setNegativeButton("Not now") { _, _ -> then() }
            .setOnCancelListener { then() }
            .show()
    }

    /** The first launch's age check: "Yes" is kept and never asked again; "No" closes the app. */
    private fun askAge(then: () -> Unit) {
        AlertDialog.Builder(this).setTitle("Are you 21 or older?")
            .setMessage("potHole shows cannabis prices and offers from licensed stores, for adults 21 and older.")
            .setCancelable(false)
            .setPositiveButton("Yes, I'm 21 or older") { _, _ ->
                getSharedPreferences("age", MODE_PRIVATE).edit().putBoolean("21", true).apply()
                then()
            }
            .setNegativeButton("No") { _, _ ->
                AlertDialog.Builder(this).setMessage("Sorry, potHole is only for adults 21 and older.")
                    .setCancelable(false)
                    .setPositiveButton("Close") { _, _ -> finishAffinity() }
                    .show()
            }
            .show()
    }

    private fun openStates() = work.execute {
        val t = SystemClock.elapsedRealtime()
        var states = readStates(Core.open(filesDir.path))
        val ms = SystemClock.elapsedRealtime() - t
        // Road tiles from before 0.6.13, which nothing reads now (no-op once they're gone).
        runCatching { HomeArea.dropOldRoads(this) }
        // State updates on their own from now on (a job already scheduled keeps its timing).
        updateInfo().onSuccess { Updates.schedule(this, it.every) }
        runOnUiThread {
            showStates(states, "opened in $ms ms")
            showLayers()
            reportFullyDrawn()
            // The search on screen when the app was last left comes back (a saved search opened from Saved goes first).
            if (intent?.getByteArrayExtra("request") == null) savedRequest?.let { savedRequest = null; run(it) }
            // A newer app on the download page: say so (once a day while it's out).
            // The update notification was tapped: install it; else say when one is out.
            if (intent?.getBooleanExtra(AppUpdate.EXTRA_INSTALL, false) == true) {
                intent.removeExtra(AppUpdate.EXTRA_INSTALL)
                AppUpdate.installFromNotice(this)
            } else {
                AppUpdate.check(this)
            }
            Thread { Sponsors.refresh(this) }.start()
            work.execute { runCatching { CheapestWidget.refresh(this) } }
            // A new phone: ask its home ZIP once, then offer the state it's in to download.
            val offer = {
                if (states.getOrNull()?.isEmpty() == true) {
                    Updates.offerStates(this, { if (it.isNotEmpty()) status.text = it }) { showStates(readStates(Core.states()), "downloaded"); showLayers() }
                }
            }
            val home = { if (HomeArea.home(this) == null && !HomeArea.asked(this)) askHome(offer) else offer() }
            // 21 and older only, asked once before anything else (Colorado's and Connecticut's rules for cannabis
            // ads on phones; the sponsored spots are ads).
            if (getSharedPreferences("age", MODE_PRIVATE).getBoolean("21", false)) home() else askAge(home)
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
        // Android can hold the periodic job back for hours on an idle phone: an update that's due runs on opening,
        // on its own thread so searches don't wait for the download (the job does the same while the app is open).
        if (states.getOrNull()?.isNotEmpty() == true && updateInfo().getOrNull()?.let { System.currentTimeMillis() >= it.next } == true) {
            Thread {
                CheckIn.send(this)
                readUpdate(Core.update(updateRequest(true))).onSuccess { o ->
                    Updates.notifyAlerts(this, o.alerts)
                    Updates.backupIfStale(this, o)
                    if (o.results.any { it.to != it.from }) runOnUiThread { showStates(readStates(Core.states()), "updated") }
                }
            }.start()
        }
    }

    /** The state menu shows the state a spot is in. */
    private fun stateHere(lat: Double, lon: Double) = work.execute {
        val st = Updates.at(lat, lon)
        runOnUiThread { showStateMenu(st) }
    }

    private fun showStates(states: Result<List<Kept>>, how: String) {
        if (::stateMenu.isInitialized) showStateMenu()
        // Push messages follow the states on the phone (nothing in a build without Firebase).
        states.onSuccess { list -> Push.sync(this, list.map { it.state }) }
        status.text = states.fold(
            { list ->
                if (list.isEmpty()) "No state downloaded yet: Add a state in Settings, or tap State file ($how)."
                else list.joinToString(", ", postfix = " ($how). Tap Pin or Freehand.") { "${it.state} #${it.seq}, ${it.bytes / 1_000_000} MB" }
            },
            { "Couldn't open the states: ${it.message}" },
        )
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

    // ---- the map's lifecycle ----

    override fun onStart() { super.onStart(); started = true; if (::mapView.isInitialized) mapView.onStart() }
    override fun onResume() { super.onResume(); resumed = true; if (::mapView.isInitialized) mapView.onResume(); AppUpdate.resume(this) }    override fun onPause() { saveScreen(); resumed = false; if (::mapView.isInitialized) mapView.onPause(); super.onPause() }
    override fun onStop() { started = false; if (::mapView.isInitialized) mapView.onStop(); super.onStop() }
    override fun onDestroy() { if (::mapView.isInitialized) mapView.onDestroy(); super.onDestroy() }
    override fun onLowMemory() { super.onLowMemory(); if (::mapView.isInitialized) mapView.onLowMemory() }
    /** Off the screen: the map lets go of the tiles it isn't showing. */
    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (level >= TRIM_MEMORY_UI_HIDDEN && ::mapView.isInitialized) mapView.onLowMemory()
    }
    override fun onSaveInstanceState(out: Bundle) { super.onSaveInstanceState(out); if (::mapView.isInitialized) mapView.onSaveInstanceState(out) }

    private companion object {
        const val PICK = 1
        const val LOCATE = 2
        /** A tap this close to a Shape's first corner (in dp) closes it. */
        const val CLOSE_PX = 24
        const val LIMIT = 500
        /** A pause in typing this long asks for suggestions (250 until 0.6.11; they come from the phone's own file). */
        const val SUGGEST_AFTER_MS = 120L
        /** The map's share of the screen's height in the page. */
        const val MAP_SHARE = 0.48
        /** OpenFreeMap's style, as today's map uses. */
        const val STYLE = "https://tiles.openfreemap.org/styles/liberty"
        /** The search's deal kinds and store offers (model's `DealKind` and `Service`). */
        val DEALS = listOf("bogo", "bundle", "pct_off", "dollar_off", "loyalty", "sale")
        val SERVICES = listOf("storefront", "pickup", "delivery", "curbside")
        /** The sort buttons: label, the search's column, and whether a first tap sorts high to low. */
        val SORTS = listOf(
            Triple("\$/g", "", false), Triple("\$/g THC", "price_per_g_thc", false), Triple("Price", "price", false),
            Triple("\$/100mg", "price_per_100mg_thc", false),
            Triple("Size", "size", true), Triple("THC", "thc", true), Triple("Distance", "distance", false),
            Triple("Drive", "drive", false), Triple("Deal", "deal_score", false), Triple("Store", "store", false),
        )
        /** Cards added to the page at a time as it scrolls down. */
        const val CARDS_PAGE = 30
        /** A filter list this short shows as check boxes in the Filters panel; a longer one opens as a list. */
        const val SHORT_LIST = 14
        /** The states' names, for the state menu. */
        val STATE_NAMES = mapOf(
            "AL" to "Alabama", "AK" to "Alaska", "AZ" to "Arizona", "AR" to "Arkansas", "CA" to "California", "CO" to "Colorado",
            "CT" to "Connecticut", "DE" to "Delaware", "DC" to "District of Columbia", "FL" to "Florida", "GA" to "Georgia",
            "HI" to "Hawaii", "ID" to "Idaho", "IL" to "Illinois", "IN" to "Indiana", "IA" to "Iowa", "KS" to "Kansas",
            "KY" to "Kentucky", "LA" to "Louisiana", "ME" to "Maine", "MD" to "Maryland", "MA" to "Massachusetts",
            "MI" to "Michigan", "MN" to "Minnesota", "MS" to "Mississippi", "MO" to "Missouri", "MT" to "Montana",
            "NE" to "Nebraska", "NV" to "Nevada", "NH" to "New Hampshire", "NJ" to "New Jersey", "NM" to "New Mexico",
            "NY" to "New York", "NC" to "North Carolina", "ND" to "North Dakota", "OH" to "Ohio", "OK" to "Oklahoma",
            "OR" to "Oregon", "PA" to "Pennsylvania", "RI" to "Rhode Island", "SC" to "South Carolina", "SD" to "South Dakota",
            "TN" to "Tennessee", "TX" to "Texas", "UT" to "Utah", "VT" to "Vermont", "VA" to "Virginia", "WA" to "Washington",
            "WV" to "West Virginia", "WI" to "Wisconsin", "WY" to "Wyoming",
        )
        /** Type choices before the first search gives the real ones with their counts. */
        val DEFAULT_TYPES = listOf("Flower", "Pre-rolls", "Infused Pre-rolls", "Vape Pens", "Concentrates", "Edibles", "Drinks", "Wellness", "Gear", "Cultivation", "Seeds", "Other")
    }
}
