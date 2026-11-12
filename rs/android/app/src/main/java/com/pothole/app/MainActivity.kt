package com.pothole.app

import com.pothole.app.Ui.button
import com.pothole.app.Ui.dp
import com.pothole.app.Ui.field
import com.pothole.app.Ui.row
import com.pothole.app.Ui.rounded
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
    private lateinit var mapView: MapView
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
    private lateinit var type: Spinner
    private lateinit var sort: Spinner
    private lateinit var draw: View
    private lateinit var rows: Ui.Lines
    /** The shown rows, for a tap's product page or cart, and the search that found them, for Save. */
    private var shown: List<Row> = emptyList()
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
        MapLibre.getInstance(this)
        val number = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL

        status = TextView(this).apply { text = "Opening…"; textSize = 13f; setTextColor(Ui.MUTED); maxLines = 3 }
        mapView = MapView(this).apply { onCreate(saved) }
        // Freehand and Edit: while drawing or editing, this layer over the map takes the touches, so the map doesn't move.
        draw = View(this).apply { visibility = View.GONE; setOnTouchListener { _, e -> if (mode == Mode.EDIT) edit(e) else freehand(e) } }
        val mapBox = FrameLayout(this).apply {
            addView(mapView, MATCH_PARENT, MATCH_PARENT)
            addView(draw, MATCH_PARENT, MATCH_PARENT)
        }
        where = field("City, address or ZIP", "", InputType.TYPE_CLASS_TEXT)
        miles = field("Miles", "25", number)
        nearest = field("Or nearest N", "", InputType.TYPE_CLASS_NUMBER)
        minutes = field("Or drive min", "", number)
        driveTimes = CheckBox(this).apply { text = "Drive times" }
        size = field("Size g", "", number)
        words = field("What? blue dream, eighth under 40…", "", InputType.TYPE_CLASS_TEXT)
        group = CheckBox(this).apply { text = "Each product once" }
        onSale = CheckBox(this).apply { text = "On sale" }
        several = CheckBox(this).apply { text = "Several areas" }
        cameras = CheckBox(this).apply { text = "Cameras"; setOnCheckedChangeListener { _, _ -> showCameras() } }
        type = Spinner(this).apply {
            adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, types)
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(p: AdapterView<*>?, v: View?, i: Int, id: Long) {
                    chosenType = if (i == 0) "" else types[i].substringBefore(" (")
                }
                override fun onNothingSelected(p: AdapterView<*>?) {}
            }
        }
        sort = Spinner(this).apply { adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, SORTS.map { it.first }) }
        rows = Ui.Lines(this) { i -> with(Ui) { licenseTint(shown.getOrNull(i)?.license ?: "") } }

        // Drawing tools float over the map's top edge, so the map keeps its room.
        val tools = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(dp(4), dp(4), dp(4), dp(4))
            for ((label, go) in listOf<Pair<String, () -> Unit>>(
                "Pin" to { setMode(Mode.PIN) }, "Shape" to { setMode(Mode.SHAPE) }, "Freehand" to { setMode(Mode.FREEHAND) },
                "Edit" to { setMode(if (mode == Mode.EDIT) Mode.MOVE else Mode.EDIT) }, "Undo" to { undo() }, "Redo" to { redo() },
                "Clear" to { clearArea() }, "My location" to { here() },
            )) addView(button(label, onClick = go).apply {
                background = rounded(0xF2FFFFFF.toInt(), Ui.LINE, 18)
                minHeight = dp(34); minimumHeight = dp(34); textSize = 13f
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { setMargins(dp(3), 0, dp(3), 0) })
        }
        mapBox.addView(android.widget.HorizontalScrollView(this).apply {
            isHorizontalScrollBarEnabled = false
            addView(tools)
        }, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, android.view.Gravity.TOP))
        mapBox.clipToOutline = true
        mapBox.background = rounded(Ui.SOFT, radius = 12)

        filtersButton = button("Filters") { chooseFilters() }
        // The settings used less often, folded away until "More options".
        val more = with(Ui) {
            stack(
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
        miles.hint = "Miles"

        setContentView(with(Ui) {
            column(
                screens(),
                status,
                LinearLayout(this@MainActivity).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = android.view.Gravity.CENTER_VERTICAL
                    addView(where, LinearLayout.LayoutParams(0, WRAP_CONTENT, 3f))
                    addView(button("Find") { findPlace() }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { setMargins(dp(6), 0, 0, 0) })
                },
            ).apply {
                addView(mapBox, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1.25f).apply { setMargins(0, dp(6), 0, dp(4)) })
                for (v in listOf(
                    LinearLayout(this@MainActivity).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = android.view.Gravity.CENTER_VERTICAL
                        addView(words, LinearLayout.LayoutParams(0, WRAP_CONTENT, 3f))
                        addView(button("Search", primary = true) { search() }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1.2f).apply { setMargins(dp(6), 0, 0, 0) })
                    },
                    LinearLayout(this@MainActivity).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = android.view.Gravity.CENTER_VERTICAL
                        addView(miles, LinearLayout.LayoutParams(dp(56), WRAP_CONTENT))
                        addView(text("mi", 13f).apply { setTextColor(Ui.MUTED); setPadding(dp(4), 0, dp(6), 0) })
                        addView(type, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
                        addView(sort, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
                    },
                    row(onSale, filtersButton, moreButton),
                    more,
                )) addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, dp(2), 0, 0) })
                fill(ListView(this@MainActivity).apply {
                    adapter = rows
                    divider = android.graphics.drawable.ColorDrawable(Ui.LINE); dividerHeight = 1
                    setOnItemClickListener { _, _, i, _ -> shown.getOrNull(i)?.let(::rowChoices) }
                })
            }
        })

        mapView.getMapAsync { m ->
            map = m
            val h = Roads.home(this)
            m.cameraPosition = CameraPosition.Builder().target(if (h != null) LatLng(h.lat, h.lon) else LatLng(36.154, -95.9928)).zoom(8.5).build()
            // The offline map when a state's map is on the phone (Settings), else OpenFreeMap online.
            m.setStyle(OfflineMap.style(this)?.let { Style.Builder().fromJson(it) } ?: Style.Builder().fromUri(STYLE)) { style -> addLayers(style); showLayers() }
            m.addOnMapClickListener { at -> tapped(m, at) }
        }
        openStates()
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
                AlertDialog.Builder(this).setTitle(hit.getStringProperty("name")).setMessage(about)
                    .setPositiveButton("Only this store") { _, _ -> filters["storeIds"] = Filter.Ids(listOf(id)); showFilterCount(); search() }
                    .setNeutralButton("Hide store") { _, _ ->
                        val hidden = (filters["excludeStoreIds"] as? Filter.Ids)?.values.orEmpty()
                        filters["excludeStoreIds"] = Filter.Ids(hidden + id)
                        showFilterCount()
                        search()
                    }
                    .setNegativeButton("Add to store list") { _, _ ->
                        Track.addStore(this, id, hit.getStringProperty("name") ?: "The store") { status.text = it }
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
    }

    private fun showStroke() {
        val line = if (stroke.size > 1) listOf(Feature.fromGeometry(LineString.fromLngLats(stroke.map { Point.fromLngLat(it[0], it[1]) }))) else emptyList()
        source("stroke")?.setGeoJson(FeatureCollection.fromFeatures(line))
    }

    private fun showPins(pins: List<Pin>) {
        val features = pins.map { p ->
            Feature.fromGeometry(Point.fromLngLat(p.lon, p.lat)).apply {
                addStringProperty("color", String.format("#%06X", p.argb and 0xFFFFFF))
                addStringProperty("name", p.name)
                addNumberProperty("id", p.id)
                addStringProperty("label", p.label)
                addStringProperty("matches", "${p.matches} matches")
            }
        }
        source("stores")?.setGeoJson(FeatureCollection.fromFeatures(features))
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
            PropertyFactory.circleStrokeColor(Color.WHITE), PropertyFactory.circleStrokeWidth(1.5f)))
        style.addLayer(CircleLayer("handles-dot", "handles").withProperties(PropertyFactory.circleRadius(6f),
            PropertyFactory.circleColor(Color.WHITE), PropertyFactory.circleStrokeColor(Color.rgb(47, 125, 79)), PropertyFactory.circleStrokeWidth(2f)))
    }

    // ---- searching ----

    private fun search() {
        val area = when {
            shapes.isNotEmpty() -> Area.Shapes(shapes.toList())
            pin != null -> Area.Point(pin!!.latitude, pin!!.longitude)
            else -> { status.text = "Drop a pin or draw an area on the map first."; return }
        }
        val all = LinkedHashMap<String, Filter>(filters)
        if (chosenType.isNotEmpty()) all["productTypes"] = Filter.Texts(listOf(chosenType))
        size.text.toString().toDoubleOrNull()?.let { all["sizesG"] = Filter.Numbers(listOf(it)) }
        if (onSale.isChecked) all["onSaleOnly"] = Filter.Yes
        val wants = Wants(
            milesValue(), nearest.text.toString().toIntOrNull() ?: 0, group.isChecked, words.text.toString(),
            SORTS[sort.selectedItemPosition].second, all,
            minutes.text.toString().toDoubleOrNull() ?: 0.0, driveTimes.isChecked,
        )
        run(Search.request("", area, wants, LIMIT))
        // Refresh by demand: the searched spot keeps its menus fresh on minime (a new one is filled right away).
        val at = pin ?: shapes.firstOrNull()?.let { s -> LatLng(s.sumOf { it[1] } / s.size, s.sumOf { it[0] } / s.size) }
        if (at != null) Thread { CheckIn.send(this, at.latitude to at.longitude) }.start()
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

    private fun show(found: Result<Found>, ms: Long) {
        rows.clear()
        shown = emptyList()
        found.onSuccess { f ->
            shown = f.rows
            val sq = if (f.squareMiles.isNaN()) "" else String.format(Locale.US, ", %,.0f sq mi", f.squareMiles)
            status.text = String.format(Locale.US, "%,d offers at %d stores%s: search %.0f ms, %d ms in all", f.offers, f.stores, sq, f.ms, ms) +
                f.warnings.joinToString("") { "\n⚠ $it" }
            rows.addAll(f.rows.map(::line))
            showPins(f.pins)
            lastPins = f.pins
            facets = f.facets
            // The type choices with their counts, the one chosen kept.
            val keep = chosenType
            types.clear()
            types.add(ALL_TYPES)
            types.addAll(f.facets["productTypes"].orEmpty().map { String.format(Locale.US, "%s (%,d)", it.value, it.count) })
            (type.adapter as ArrayAdapter<*>).notifyDataSetChanged()
            type.setSelection(types.indexOfFirst { it.substringBefore(" (") == keep }.coerceAtLeast(0))
        }.onFailure { status.text = it.message }
    }

    /** A row as today's results show it: M or R, the product, size and stock, the price (was, per gram, after tax),
     *  the typical price nearby, the store and source with its trust, the deal's reasons and any notes. */
    private fun line(r: Row): String {
        fun money(x: Double) = String.format(Locale.US, "$%.2f", x)
        val who = when (r.license) { "medical" -> "M · "; "recreational" -> "R · "; else -> "" }
        val size = r.label.ifEmpty { if (r.weightG.isNaN()) "" else String.format(Locale.US, "%s g", r.weightG) }
        val stock = when { r.stock == 0L -> " · sold out"; r.stock in 1..5 -> " · ${r.stock} left"; else -> "" }
        val thc = if (r.thc.isNaN()) "" else String.format(Locale.US, " · THC %s%s", r.thc, if (r.thcUnit == "percent") "%" else " ${r.thcUnit}")
        val was = if (!r.original.isNaN() && r.original > r.effPrice) " was ${money(r.original)}" else ""
        val perG = if (r.pricePerG.isNaN()) "" else " · ${money(r.pricePerG)}/g"
        val tax = if (r.afterTax.isNaN()) "" else " · ${money(r.afterTax)} after tax"
        val typical = if (r.typicalPerG.isNaN()) "" else " · typical ${money(r.typicalPerG)}/g"
        val others = if (r.groupOffers > 1) "\n${r.groupOffers} offers at ${r.groupStores} stores" else ""
        val brand = if (r.brand.isEmpty()) "" else "${r.brand} · "
        val trust = if (r.trust.isNaN()) "" else String.format(Locale.US, " · trust %.0f%%", r.trust)
        val reasons = if (r.reasons.isEmpty()) "" else "\n${r.reasons}"
        val notes = if (r.notes.isEmpty()) "" else "\nNotes: ${r.notes}"
        val drive = if (r.driveMin.isNaN()) "" else String.format(Locale.US, " · %.0f min drive", r.driveMin)
        return "$who${r.name}\n$brand$size$stock$thc\n${money(r.effPrice)}$was$perG$tax$typical\n" +
            "${r.store}, ${r.city} · ${r.miles} mi$drive$trust$others$reasons$notes"
    }

    /** A tapped row: its product page, or the cart. */
    private fun rowChoices(r: Row) {
        AlertDialog.Builder(this).setTitle(r.name)
            .setItems(arrayOf("Product page", "Add to trip", "Navigate to ${r.store}")) { _, i ->
                when (i) {
                    0 -> startActivity(Intent(this, ProductActivity::class.java).putExtra("item", r.itemId))
                    1 -> status.text = addToCart(r.itemId, r.tier).fold({ "Added to the trip: ${r.name} at ${r.store}" }, { it.message })
                    else -> openStore(r.storeId)
                }
            }.show()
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
        Roads.markAskedHome(this)
        val zip = EditText(this).apply { hint = "ZIP code"; inputType = InputType.TYPE_CLASS_NUMBER }
        AlertDialog.Builder(this).setTitle("Your home ZIP code")
            .setMessage("potHole keeps the stores around home fresh, and every road there for routing with no signal. You can change it in Settings.")
            .setView(zip)
            .setPositiveButton("Save") { _, _ ->
                val z = zip.text.toString().trim()
                if (!Regex("\\d{5}").matches(z)) { status.text = "A ZIP code is 5 digits: set it in Settings."; then(); return@setPositiveButton }
                work.execute {
                    val found = readPlaces(Core.places(WireOut().text(z).u8(0).bytes())).getOrNull()?.firstOrNull()
                    if (found != null) {
                        Roads.setHome(this, Home(z, found.label, found.lat, found.lon, 35.0))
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

    private fun openStates() = work.execute {
        val t = SystemClock.elapsedRealtime()
        var states = readStates(Core.open(filesDir.path))
        val ms = SystemClock.elapsedRealtime() - t
        // Downloaded road tiles route on the phone first (no-op when there are none).
        runCatching { Roads.load(this) }
        // State updates on their own from now on (a job already scheduled keeps its timing).
        updateInfo().onSuccess { Updates.schedule(this, it.every) }
        runOnUiThread {
            showStates(states, "opened in $ms ms")
            showLayers()
            reportFullyDrawn()
            // A new phone: ask its home ZIP once, then offer the state it's in to download.
            val offer = {
                if (states.getOrNull()?.isEmpty() == true) {
                    Updates.offerStates(this, { if (it.isNotEmpty()) status.text = it }) { showStates(readStates(Core.states()), "downloaded"); showLayers() }
                }
            }
            if (Roads.home(this) == null && !Roads.askedHome(this)) askHome(offer) else offer()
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

    private fun showStates(states: Result<List<Kept>>, how: String) {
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

    override fun onStart() { super.onStart(); mapView.onStart() }
    override fun onResume() { super.onResume(); mapView.onResume(); Search.withTimes = Search.times(this) }
    override fun onPause() { mapView.onPause(); super.onPause() }
    override fun onStop() { mapView.onStop(); super.onStop() }
    override fun onDestroy() { mapView.onDestroy(); super.onDestroy() }
    override fun onLowMemory() { super.onLowMemory(); mapView.onLowMemory() }
    override fun onSaveInstanceState(out: Bundle) { super.onSaveInstanceState(out); mapView.onSaveInstanceState(out) }

    private companion object {
        const val PICK = 1
        const val LOCATE = 2
        /** A tap this close to a Shape's first corner (in dp) closes it. */
        const val CLOSE_PX = 24
        const val LIMIT = 500
        const val ALL_TYPES = "All types"
        /** OpenFreeMap's style, as today's map uses. */
        const val STYLE = "https://tiles.openfreemap.org/styles/liberty"
        /** The search's deal kinds and store offers (model's `DealKind` and `Service`). */
        val DEALS = listOf("bogo", "bundle", "pct_off", "dollar_off", "loyalty", "sale")
        val SERVICES = listOf("storefront", "pickup", "delivery", "curbside")
        val SORTS = listOf("Cheapest per g" to "", "Price" to "price", "Distance" to "distance", "Drive time" to "drive", "Best deal" to "deal_score")
    }
}
