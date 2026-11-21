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
    private lateinit var driveTimes: CheckBox
    private lateinit var words: EditText
    private lateinit var where: EditText
    private lateinit var size: EditText
    private lateinit var group: CheckBox
    private lateinit var onSale: CheckBox
    private lateinit var several: CheckBox
    /** The product type chips (filled from each search's counts) and the sort buttons. */
    private lateinit var typeRow: LinearLayout
    /** The sizes sold for the chosen type, under the types (results only), over-the-limit ones marked. */
    private lateinit var sizeRow: LinearLayout
    private lateinit var sizeBar: View
    private lateinit var sortRow: LinearLayout
    /** The sort column ("" is price per gram) and whether it runs high to low. */
    private var sortKey = ""
    private var sortDesc = false
    /** Picking the search (where, how far, what) or reading its results; the map shows while picking, or on "Map". */
    private lateinit var setupTop: View
    private lateinit var setupBottom: View
    private lateinit var resultsBar: View
    private lateinit var mapBox: FrameLayout
    private lateinit var resultsList: ListView
    private lateinit var mapButton: Button
    private lateinit var sortBar: View
    private lateinit var draw: View
    private lateinit var rows: ArrayAdapter<CharSequence>
    /** The shown rows, for a tap's product page or cart, and the search that found them, for Save. */
    private var shown: List<Row> = emptyList()
    /** The shown rows' cards, each made when its row is first drawn, and which row is the sponsored one (-1: none). */
    private var cards: Array<CharSequence?> = emptyArray()
    private var sponsoredAt = -1
    private var lastRequest: ByteArray? = null
    private val types = mutableListOf(ALL_TYPES)
    private var chosenType = ""
    /** The filters set in the Filters dialog, by the search's names. Type, size and on sale have their own controls. */
    private val filters = linkedMapOf<String, Filter>()
    /** The last search's filter choices, for the Filters dialog. */
    private var facets: Map<String, List<Choice>> = emptyMap()
    private lateinit var filtersButton: Button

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
    private lateinit var cameras: CheckBox

    private enum class Mode { MOVE, PIN, FREEHAND, SHAPE, EDIT }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val number = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL

        status = TextView(this).apply { text = "Opening…"; textSize = 13f; setTextColor(Ui.MUTED); maxLines = 3 }
        // Freehand and Edit: while drawing or editing, this layer over the map takes the touches, so the map doesn't move.
        draw = View(this).apply { visibility = View.GONE; setOnTouchListener { _, e -> if (mode == Mode.EDIT) edit(e) else freehand(e) } }
        where = field("City, address or ZIP", "", InputType.TYPE_CLASS_TEXT)
        miles = field("Miles", "25", number)
        nearest = field("Or nearest N", "", InputType.TYPE_CLASS_NUMBER)
        minutes = field("Or drive min", "", number)
        driveTimes = CheckBox(this).apply { text = "Drive times" }
        size = field("Size g", "", number)
        words = field("What? blue dream, eighth under 40…", "", InputType.TYPE_CLASS_TEXT)
        suggestions(words)
        group = CheckBox(this).apply { text = "Each product once" }
        onSale = CheckBox(this).apply { text = "On sale" }
        several = CheckBox(this).apply { text = "Several areas" }
        cameras = CheckBox(this).apply { text = "Cameras"; setOnCheckedChangeListener { _, _ -> showCameras() } }
        rows = object : ArrayAdapter<CharSequence>(this, android.R.layout.simple_list_item_1, mutableListOf()) {
            // The list is `shown`; a row's card is made when it first scrolls into view (until 0.6.9 all 500 were
            // made before the first ones showed).
            override fun getCount() = shown.size
            override fun getItem(position: Int): CharSequence =
                cards[position] ?: card(shown[position], position == sponsoredAt).also { cards[position] = it }
            override fun getView(position: Int, convertView: View?, parent: android.view.ViewGroup): View {
                val v = super.getView(position, convertView, parent) as TextView
                v.textSize = 14f
                v.setLineSpacing(0f, 1.15f)
                v.setPadding(dp(14), dp(12), dp(14), dp(12))
                val tint = with(Ui) { licenseTint(shown.getOrNull(position)?.license ?: "") }
                v.background = rounded(if (tint != 0) tint else Ui.SURFACE, Ui.LINE, 12)
                return v
            }
        }

        // Drawing tools float over the map's top edge, so the map keeps its room.
        val tools = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(dp(4), dp(4), dp(4), dp(4))
            for ((label, go) in listOf<Pair<String, () -> Unit>>(
                "Pin" to { setMode(Mode.PIN) }, "Shape" to { setMode(Mode.SHAPE) }, "Freehand" to { setMode(Mode.FREEHAND) },
                "Edit" to { setMode(if (mode == Mode.EDIT) Mode.MOVE else Mode.EDIT) }, "Undo" to { undo() }, "Redo" to { redo() },
                "Clear" to { clearArea() },
            )) addView(button(label, onClick = go).apply {
                background = rounded(0xF2FFFFFF.toInt(), Ui.LINE, 18)
                minHeight = dp(34); minimumHeight = dp(34); textSize = 13f
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(dp(3), 0, dp(3), 0) })
        }
        mapBox = FrameLayout(this).apply {
            addView(draw, MATCH_PARENT, MATCH_PARENT)
        }
        mapBox.addView(android.widget.HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(tools)
        }, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, android.view.Gravity.TOP))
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

        filtersButton = button("Filters") { chooseFilters() }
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
                row(several, cameras, driveTimes),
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
        for (c in listOf(group, onSale, several, cameras, driveTimes)) {
            with(Ui) { chip(c) }
            @Suppress("UNCHECKED_CAST") val paint = c.tag as (Boolean) -> Unit
            c.setOnCheckedChangeListener { _, on -> paint(on); if (c === cameras) showCameras() }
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

        typeRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        showTypes(DEFAULT_TYPES.map { Choice(it, -1, it) })
        sortRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        showSorts()

        fun hscroll(v: View) = android.widget.HorizontalScrollView(this).apply { isHorizontalScrollBarEnabled = false; addView(v) }
        fun line(vararg pairs: Pair<View, Float>) = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
            pairs.forEachIndexed { i, (v, w) -> addView(v, LinearLayout.LayoutParams(0, WRAP_CONTENT, w).apply { if (i > 0) setMargins(dp(6), 0, 0, 0) }) }
        }

        setupTop = with(Ui) {
            stack(
                line(where to 3f, button("Find") { findPlace() } to 1f),
                radius,
            )
        }
        setupBottom = with(Ui) {
            stack(
                line(words to 3f, button("Search", primary = true) { search() } to 1.3f),
                row(onSale, filtersButton, moreButton),
                more,
            )
        }
        mapButton = button("Show map") { showMap(mapBox.visibility != View.VISIBLE) }
        resultsBar = line(button("◀ Change search") { pickMode() } to 1.5f, mapButton to 1f, button("Filters") { chooseFilters() } to 1f)
        resultsList = ListView(this).apply {
            adapter = rows
            divider = android.graphics.drawable.ColorDrawable(android.graphics.Color.TRANSPARENT); dividerHeight = dp(6)
            setOnItemClickListener { _, _, i, _ ->
                shown.getOrNull(i)?.let { r ->
                    if (i == 0 && r.storeId in Sponsors.ids()) Sponsors.count(this@MainActivity, r.storeId, true)
                    rowChoices(r)
                }
            }
        }
        sortBar = hscroll(sortRow)
        sizeRow = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        sizeBar = hscroll(sizeRow)

        setContentView(with(Ui) {
            column(screens(), status).apply {
                for (v in listOf(setupTop, hscroll(typeRow), sizeBar, resultsBar, sortBar)) {
                    addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, dp(4), 0, 0) })
                }
                addView(mapBox, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f).apply { setMargins(0, dp(6), 0, dp(4)) })
                addView(setupBottom, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
                addView(resultsList, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1.6f).apply { setMargins(0, dp(4), 0, 0) })
            }
        })
        pickMode()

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
            m.cameraPosition = CameraPosition.Builder().target(if (h != null) LatLng(h.lat, h.lon) else LatLng(36.154, -95.9928)).zoom(8.5).build()
            // The offline map when a state's map is on the phone (Settings), else OpenFreeMap online.
            m.setStyle(OfflineMap.style(this)?.let { Style.Builder().fromJson(it) } ?: Style.Builder().fromUri(STYLE)) { style -> addLayers(style); showLayers() }
            m.addOnMapClickListener { at -> tapped(m, at) }
        }
    }

    // ---- the area ----

    private fun setMode(m: Mode) {
        mode = m
        draw.visibility = if (m == Mode.FREEHAND || m == Mode.EDIT) View.VISIBLE else View.GONE
        status.text = when (m) {
            Mode.PIN -> "Tap the map to drop a pin"
            Mode.FREEHAND -> "Draw the area with your finger"
            Mode.SHAPE -> "Tap each corner; tap the first corner to close the shape"
            Mode.EDIT -> if (shapes.isEmpty()) "Draw a shape first, then Edit moves it or its corners" else "Drag a corner to move it, or drag inside a shape to move it all; Edit again when done"
            Mode.MOVE -> status.text
        }
        showHandles()
    }

    /** A tap on the map: a pin, a corner, or (moving) a store pin's details. */
    private fun tapped(m: MapLibreMap, at: LatLng): Boolean {
        when (mode) {
            Mode.PIN -> {
                remember()
                if (!several.isChecked) shapes.clear()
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
        if (!several.isChecked) shapes.clear()
        pin = LatLng(p.lat, p.lon)
        if (p.box.none { it.isNaN() }) {
            val bounds = LatLngBounds.from(p.box[3], p.box[2], p.box[1], p.box[0])
            m.animateCamera(CameraUpdateFactory.newLatLngBounds(bounds, 60))
        } else {
            m.animateCamera(CameraUpdateFactory.newLatLngZoom(pin!!, 11.0))
        }
        status.text = p.label
        showArea()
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
            if (!several.isChecked) { shapes.clear(); pin = null }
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
        if (!several.isChecked) shapes.clear()
        pin = LatLng(fix.latitude, fix.longitude)
        map?.cameraPosition = CameraPosition.Builder().target(pin).zoom(9.0).build()
        showArea()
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
        var sq = 0.0
        shapes.forEachIndexed { i, s -> features.add(polygon(s).apply { addNumberProperty("shape", i) }) }
        pin?.let { p ->
            features.add(Feature.fromGeometry(Point.fromLngLat(p.longitude, p.latitude)))
            if (milesValue() > 0) {
                readRing(Core.circle(WireOut().f64(p.latitude).f64(p.longitude).f64(milesValue()).bytes())).onSuccess {
                    features.add(polygon(it.points))
                    sq += it.squareMiles
                }
            }
        }
        for (s in shapes) readRing(Core.shape(ringRequest(s))).onSuccess { sq += it.squareMiles }
        source("area")?.setGeoJson(FeatureCollection.fromFeatures(features))
        if (features.isNotEmpty()) status.text = String.format(Locale.US, "Area: %,.0f sq mi", sq)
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
        pinsDrawn = true
    }

    /** A search's pins are drawn when the map is next on screen: the results hide it, and most searches never show it. */
    private fun drawPins() {
        if (!pinsDrawn && mapBox.visibility == View.VISIBLE) showPins(lastPins)
    }

    private fun polygon(ring: List<DoubleArray>) = Feature.fromGeometry(Polygon.fromLngLats(listOf(ring.map { Point.fromLngLat(it[0], it[1]) })))

    private fun source(id: String) = map?.style?.getSourceAs<GeoJsonSource>(id)

    /** The state's outline, always; its mapped cameras (plate readers red) and Flock Finder's suspected spots (orange)
     *  when Cameras is ticked. From the state file (`Core.layers`). */
    private fun showLayers() {
        val style = map?.style ?: return
        val r = answer(Core.layers()).getOrNull() ?: return
        val rings = List(r.u32()) { List(r.u32()) { Point.fromLngLat(r.f64(), r.f64()) } }
        source("state")?.setGeoJson(FeatureCollection.fromFeatures(rings.map { Feature.fromGeometry(LineString.fromLngLats(it)) }))
        val cams = List(r.u32()) {
            val (lat, lon) = r.f64() to r.f64()
            val alpr = r.u8() == 1
            val (maker, operator) = r.text() to r.text()
            Feature.fromGeometry(Point.fromLngLat(lon, lat)).apply {
                addBooleanProperty("alpr", alpr)
                addStringProperty("about", listOf(if (alpr) "Plate reader" else "Camera", maker, operator).filter { it.isNotEmpty() }.joinToString(" · "))
            }
        }
        val suspected = List(r.u32()) {
            val (lat, lon) = r.f64() to r.f64()
            val confidence = r.text()
            Feature.fromGeometry(Point.fromLngLat(lon, lat)).apply { addStringProperty("about", "Suspected Flock camera ($confidence)") }
        }
        source("cameras")?.setGeoJson(FeatureCollection.fromFeatures(cams))
        source("suspected")?.setGeoJson(FeatureCollection.fromFeatures(suspected))
        showCameras()
        if (style.isFullyLoaded && cams.isEmpty() && suspected.isEmpty()) cameras.text = "Cameras (none in this file)"
    }

    private fun showCameras() {
        val style = map?.style ?: return
        val shown = if (cameras.isChecked) org.maplibre.android.style.layers.Property.VISIBLE else org.maplibre.android.style.layers.Property.NONE
        for (id in listOf("cameras-dot", "suspected-dot")) style.getLayer(id)?.setProperties(PropertyFactory.visibility(shown))
    }

    private fun addLayers(style: Style) {
        for (id in listOf("area", "stroke", "stores", "handles", "state", "cameras", "suspected")) style.addSource(GeoJsonSource(id))
        style.addLayer(LineLayer("state-line", "state").withProperties(PropertyFactory.lineColor(Color.rgb(58, 63, 69)), PropertyFactory.lineWidth(2.5f)))
        style.addLayer(CircleLayer("suspected-dot", "suspected").withProperties(PropertyFactory.circleRadius(4f),
            PropertyFactory.circleColor(Color.rgb(234, 88, 12)), PropertyFactory.visibility(org.maplibre.android.style.layers.Property.NONE)))
        style.addLayer(CircleLayer("cameras-dot", "cameras").withProperties(PropertyFactory.circleRadius(4f),
            PropertyFactory.circleColor(Expression.switchCase(Expression.get("alpr"), Expression.color(Color.rgb(220, 38, 38)), Expression.color(Color.GRAY))),
            PropertyFactory.visibility(org.maplibre.android.style.layers.Property.NONE)))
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
        val all = LinkedHashMap<String, Filter>(filters)
        if (chosenType.isNotEmpty()) all["productTypes"] = Filter.Texts(listOf(chosenType))
        size.text.toString().toDoubleOrNull()?.let { all["sizesG"] = Filter.Numbers(listOf(it)) }
        if (onSale.isChecked) all["onSaleOnly"] = Filter.Yes
        val wants = Wants(
            milesValue(), nearest.text.toString().toIntOrNull() ?: 0, group.isChecked, words.text.toString(),
            if (sortKey.isEmpty() && !sortDesc) "" else "${sortKey.ifEmpty { "price_per_g" }}:${if (sortDesc) "desc" else "asc"}", all,
            minutes.text.toString().toDoubleOrNull() ?: 0.0, driveTimes.isChecked,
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

    /** The rows to list: [rows] draws them from [shown], making each card as it comes into view. */
    private fun list(arranged: List<Row>, sponsored: Int) {
        shown = arranged
        cards = arrayOfNulls(arranged.size)
        sponsoredAt = sponsored
        rows.notifyDataSetChanged()
    }

    private fun show(found: Result<Found>, ms: Long) {
        list(emptyList(), -1)
        found.onSuccess { f ->
            // One sponsored store's best offer at the top, labeled (Sponsors.kt); the rest in the search's order.
            val (arranged, sponsored) = Sponsors.arrange(Hidden.filter(this, f.rows))
            list(arranged, sponsored)
            if (sponsored >= 0) Sponsors.count(this, arranged[sponsored].storeId, false)
            val sq = if (f.squareMiles.isNaN()) "" else String.format(Locale.US, ", %,.0f sq mi", f.squareMiles)
            status.text = String.format(Locale.US, "%,d offers at %d stores%s", f.offers, f.stores, sq) +
                (if (Search.withTimes) String.format(Locale.US, ": search %.0f ms, %d ms in all", f.ms, ms) else "") +
                f.warnings.joinToString("") { "\n⚠ $it" }
            lastPins = f.pins
            pinsDrawn = false
            facets = f.facets
            showTypes(f.facets["productTypes"].orEmpty())
            showSizes(f.facets["sizesG"].orEmpty())
            resultsMode()
        }.onFailure { status.text = it.message }
    }

    // ---- picking and results ----

    /** Picking the search: where, how far, what; the map to draw on. */
    private fun pickMode() {
        setupTop.visibility = View.VISIBLE
        setupBottom.visibility = View.VISIBLE
        resultsBar.visibility = View.GONE
        sortBar.visibility = View.GONE
        sizeBar.visibility = View.GONE
        resultsList.visibility = View.GONE
        mapBox.visibility = View.VISIBLE
        drawPins()
    }

    /** The results take the screen; the map only on "Show map". */
    private fun resultsMode() {
        setupTop.visibility = View.GONE
        setupBottom.visibility = View.GONE
        resultsBar.visibility = View.VISIBLE
        sortBar.visibility = View.VISIBLE
        resultsList.visibility = View.VISIBLE
        showMap(false)
    }

    private fun showMap(on: Boolean) {
        mapBox.visibility = if (on) View.VISIBLE else View.GONE
        drawPins()
        // With results under it, the map takes the larger share so its buttons fit.
        (mapBox.layoutParams as LinearLayout.LayoutParams).weight = if (on) 1.5f else 1f
        (resultsList.layoutParams as LinearLayout.LayoutParams).weight = if (on) 1f else 1.6f
        mapBox.requestLayout()
        mapButton.text = if (on) "Hide map" else "Show map"
        // What the pins' colors mean, once, when the map comes up over the results.
        val key = "\nPins: green the cheapest per gram, red the dearest; faded, a menu over a week old."
        if (on && !status.text.contains(key.trim())) status.append(key)
    }

    /** One pill: green when chosen. */
    private fun pill(label: String, on: Boolean, go: () -> Unit) = button(label, onClick = go).apply {
        textSize = 15f
        minHeight = dp(44); minimumHeight = dp(44)
        setPadding(dp(16), dp(8), dp(16), dp(8))
        background = rounded(if (on) Ui.GREEN else Ui.SOFT, radius = 22)
        setTextColor(if (on) android.graphics.Color.WHITE else Ui.NAV)
    }

    /** The type chips: "All", then each type (with its count after a search). A tap searches again when there are results. */
    private fun showTypes(choices: List<Choice>) {
        typeRow.removeAllViews()
        val all = listOf(Choice("", -1, "All")) + choices
        for (c in all) {
            val label = if (c.count >= 0) String.format(Locale.US, "%s %,d", c.label.ifEmpty { c.value }, c.count) else c.label.ifEmpty { c.value }
            typeRow.addView(pill(label, c.value == chosenType) {
                // Another type's sizes differ: the size chosen for the last one goes.
                if (c.value != chosenType) size.setText("")
                chosenType = c.value
                // Edibles and drinks compare by THC, not weight: their sort follows the type.
                val dose = c.value == "Edibles" || c.value == "Drinks"
                if (dose && sortKey == "") sortKey = "price_per_100mg_thc"
                if (!dose && sortKey == "price_per_100mg_thc") sortKey = ""
                showSorts()
                showTypes(choices)
                if (resultsList.visibility == View.VISIBLE) search()
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(0, 0, dp(6), 0) })
        }
    }

    /**
     * The sizes the area sells for the chosen type, smallest first, each with its count; a size over the state's
     * purchase limit says so (orange). Only with one type chosen (the sizes of everything at once mean little).
     */
    private fun showSizes(choices: List<Choice>) {
        sizeRow.removeAllViews()
        val list = choices.filter { it.value.toDoubleOrNull() != null }.sortedBy { it.value.toDouble() }
        sizeBar.visibility = if (chosenType.isEmpty() || list.isEmpty()) View.GONE else View.VISIBLE
        if (sizeBar.visibility == View.GONE) return
        val chosen = size.text.toString().toDoubleOrNull()
        sizeRow.addView(text("Size", 14f).apply { setTextColor(Ui.MUTED); setPadding(0, 0, dp(8), 0) })
        val all = listOf(Choice("", -1, "")) + list
        for (c in all) {
            val on = if (c.value.isEmpty()) chosen == null else c.value.toDouble() == chosen
            val label = if (c.value.isEmpty()) "All sizes"
                else String.format(Locale.US, "%s g · %,d", c.value, c.count) + if (c.label.isNotEmpty()) " · ${c.label}" else ""
            sizeRow.addView(pill(label, on) {
                size.setText(c.value)
                search()
            }.apply { if (c.label.isNotEmpty() && !on) setTextColor(0xffc2410c.toInt()) },
                LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(0, 0, dp(6), 0) })
        }
    }

    /** The sort buttons: the chosen one green with its direction; a second tap turns the direction around. */
    private fun showSorts() {
        sortRow.removeAllViews()
        sortRow.addView(text("Sort", 14f).apply { setTextColor(Ui.MUTED); setPadding(0, 0, dp(8), 0) })
        for ((label, key, highFirst) in SORTS) {
            val on = key == sortKey
            val arrow = if (!on) "" else if (sortDesc) " ▼" else " ▲"
            sortRow.addView(pill(label + arrow, on) {
                if (on) sortDesc = !sortDesc else { sortKey = key; sortDesc = highFirst }
                showSorts()
                if (resultsList.visibility == View.VISIBLE) search()
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(0, 0, dp(6), 0) })
        }
        (sortRow.getChildAt(0) as TextView).gravity = android.view.Gravity.CENTER_VERTICAL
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
        chosenType = ""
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
    /** Whether [lastPins] are on the map ([drawPins]). */
    private var pinsDrawn = true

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

    private fun chooseFilters() {
        val all = listOf(
            Choosable("Form", "forms", Kind.LIST, "forms"),
            Choosable("Strain type", "strainTypes", Kind.LIST, "strainTypes"),
            Choosable("Only these brands", "brands", Kind.LIST, "brands"),
            Choosable("Hide these brands", "excludeBrands", Kind.LIST, "brands"),
            Choosable("Only these stores", "storeIds", Kind.IDS, "stores"),
            Choosable("Hide these stores", "excludeStoreIds", Kind.IDS, "stores"),
            Choosable("Flower kind", "flowerKinds", Kind.LIST, "flowerKinds"),
            Choosable("Hide flower kinds", "excludeFlowerKinds", Kind.LIST, "flowerKinds"),
            Choosable("Shelf", "tiers", Kind.LIST, "tiers"),
            Choosable("Terpenes", "terpenes", Kind.LIST, "terpenes"),
            Choosable("Deals", "dealKinds", Kind.LIST, fixed = DEALS),
            Choosable("Store offers", "services", Kind.LIST, fixed = SERVICES),
            Choosable("Min THC %", "minThcPct", Kind.NUMBER),
            Choosable("Max price", "maxPrice", Kind.NUMBER),
            Choosable("Max price per g", "maxPricePerG", Kind.NUMBER),
            Choosable("Infused", "infused", Kind.ONE_OF, fixed = listOf("only", "exclude")),
            Choosable("Buying as", "license", Kind.ONE_OF, fixed = listOf("medical", "recreational")),
            Choosable("Hide prices with data problems", "hideFlagged", Kind.YES),
            Choosable("Open now", "openNow", Kind.YES),
        )
        val titles = all.map { c -> if (filters.containsKey(c.name)) "${c.title} ✓" else c.title }.toTypedArray()
        AlertDialog.Builder(this).setTitle("Filters")
            .setItems(titles) { _, i -> chooseOne(all[i]) }
            .setNegativeButton("Clear all") { _, _ -> filters.clear(); showFilterCount() }
            .setPositiveButton("Done", null)
            .show()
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

    private fun showFilterCount() {
        filtersButton.text = if (filters.isEmpty()) "Filters" else "Filters (${filters.size})"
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

    private fun showStates(states: Result<List<Kept>>, how: String) {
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
    override fun onResume() { super.onResume(); resumed = true; if (::mapView.isInitialized) mapView.onResume(); AppUpdate.resume(this) }    override fun onPause() { resumed = false; if (::mapView.isInitialized) mapView.onPause(); super.onPause() }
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
        const val ALL_TYPES = "All types"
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
        /** Type chips before the first search gives the real ones with their counts. */
        val DEFAULT_TYPES = listOf("Flower", "Pre-rolls", "Vaporizers", "Edibles", "Concentrates", "Drinks", "Tinctures", "Topicals")
    }
}
