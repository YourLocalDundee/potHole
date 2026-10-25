package com.pothole.app

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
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
import org.maplibre.android.geometry.LatLng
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
    private lateinit var words: EditText
    private lateinit var size: EditText
    private lateinit var group: CheckBox
    private lateinit var onSale: CheckBox
    private lateinit var several: CheckBox
    private lateinit var type: Spinner
    private lateinit var sort: Spinner
    private lateinit var draw: View
    private lateinit var rows: ArrayAdapter<String>
    private val types = mutableListOf(ALL_TYPES)
    private var chosenType = ""

    /** The area: a pin, or whole shapes. A finished shape never changes; only Clear, Undo or a new one replaces it. */
    private var pin: LatLng? = null
    private val shapes = mutableListOf<List<DoubleArray>>()
    /** The outline being drawn: a Freehand stroke, or a Shape's corners so far. */
    private val stroke = mutableListOf<DoubleArray>()
    private var mode = Mode.MOVE
    /** Earlier areas, for Undo. */
    private val history = ArrayDeque<Pair<LatLng?, List<List<DoubleArray>>>>()

    private enum class Mode { MOVE, PIN, FREEHAND, SHAPE }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        MapLibre.getInstance(this)
        val pad = (8 * resources.displayMetrics.density).toInt()
        val number = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
        fun field(hint: String, value: String, input: Int) = EditText(this).apply { this.hint = hint; setText(value); inputType = input }
        fun button(label: String, onClick: () -> Unit) = Button(this).apply { text = label; isAllCaps = false; setOnClickListener { onClick() } }
        fun row(vararg views: View) = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            for (v in views) addView(v, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        }

        status = TextView(this).apply { text = "Opening…" }
        mapView = MapView(this).apply { onCreate(saved) }
        // Freehand: while drawing, this layer over the map takes the touches, so the map doesn't move.
        draw = View(this).apply { visibility = View.GONE; setOnTouchListener { _, e -> freehand(e) } }
        val mapBox = FrameLayout(this).apply {
            addView(mapView, MATCH_PARENT, MATCH_PARENT)
            addView(draw, MATCH_PARENT, MATCH_PARENT)
        }
        miles = field("Miles", "25", number)
        nearest = field("Or nearest N", "", InputType.TYPE_CLASS_NUMBER)
        size = field("Size g", "", number)
        words = field("What (blue dream, sativa eighth under 40…)", "", InputType.TYPE_CLASS_TEXT)
        group = CheckBox(this).apply { text = "Each product once" }
        onSale = CheckBox(this).apply { text = "On sale" }
        several = CheckBox(this).apply { text = "Several areas" }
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
        rows = ArrayAdapter(this, android.R.layout.simple_list_item_1, mutableListOf())

        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, pad)
            fitsSystemWindows = true
            addView(status)
            addView(mapBox, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1.1f))
            addView(row(button("Pin") { setMode(Mode.PIN) }, button("Shape") { setMode(Mode.SHAPE) },
                button("Freehand") { setMode(Mode.FREEHAND) }, button("Undo") { undo() }, button("Clear") { clearArea() }))
            addView(row(button("My location") { here() }, button("State file") { pick() }, several))
            addView(row(miles, nearest, size))
            addView(words, MATCH_PARENT, WRAP_CONTENT)
            addView(row(type, sort))
            addView(row(group, onSale, button("Search") { search() }))
            addView(ListView(this@MainActivity).apply { adapter = rows }, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        })

        mapView.getMapAsync { m ->
            map = m
            m.cameraPosition = CameraPosition.Builder().target(LatLng(36.154, -95.9928)).zoom(8.5).build()
            m.setStyle(Style.Builder().fromUri(STYLE)) { style -> addLayers(style) }
            m.addOnMapClickListener { at -> tapped(m, at) }
        }
        openStates()
    }

    // ---- the area ----

    private fun setMode(m: Mode) {
        mode = m
        draw.visibility = if (m == Mode.FREEHAND) View.VISIBLE else View.GONE
        status.text = when (m) {
            Mode.PIN -> "Tap the map to drop a pin"
            Mode.FREEHAND -> "Draw the area with your finger"
            Mode.SHAPE -> "Tap each corner; tap the first corner to close the shape"
            Mode.MOVE -> status.text
        }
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
            Mode.FREEHAND -> {}
            Mode.MOVE -> {
                val hit = m.queryRenderedFeatures(m.projection.toScreenLocation(at), "stores-dot").firstOrNull() ?: return false
                status.text = listOf(hit.getStringProperty("name"), hit.getStringProperty("label"), hit.getStringProperty("matches"))
                    .filter { !it.isNullOrEmpty() }.joinToString(" · ")
            }
        }
        return true
    }

    /** Keeps the area as it is, for Undo. */
    private fun remember() {
        history.addLast(pin to shapes.toList())
        if (history.size > 50) history.removeFirst()
    }

    private fun undo() {
        val (p, s) = history.removeLastOrNull() ?: return
        pin = p
        shapes.clear()
        shapes.addAll(s)
        stroke.clear()
        showStroke()
        setMode(Mode.MOVE)
        showArea()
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
        for (s in shapes) features.add(polygon(s))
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
                addStringProperty("label", p.label)
                addStringProperty("matches", "${p.matches} matches")
            }
        }
        source("stores")?.setGeoJson(FeatureCollection.fromFeatures(features))
    }

    private fun polygon(ring: List<DoubleArray>) = Feature.fromGeometry(Polygon.fromLngLats(listOf(ring.map { Point.fromLngLat(it[0], it[1]) })))

    private fun source(id: String) = map?.style?.getSourceAs<GeoJsonSource>(id)

    private fun addLayers(style: Style) {
        for (id in listOf("area", "stroke", "stores")) style.addSource(GeoJsonSource(id))
        style.addLayer(FillLayer("area-fill", "area").withProperties(PropertyFactory.fillColor(Color.rgb(47, 125, 79)), PropertyFactory.fillOpacity(0.12f)))
        style.addLayer(LineLayer("area-line", "area").withProperties(PropertyFactory.lineColor(Color.rgb(47, 125, 79)), PropertyFactory.lineWidth(2f)))
        style.addLayer(LineLayer("stroke-line", "stroke").withProperties(PropertyFactory.lineColor(Color.rgb(124, 58, 237)), PropertyFactory.lineWidth(3f)))
        style.addLayer(CircleLayer("stores-dot", "stores").withProperties(
            PropertyFactory.circleRadius(7f), PropertyFactory.circleColor(Expression.toColor(Expression.get("color"))),
            PropertyFactory.circleStrokeColor(Color.WHITE), PropertyFactory.circleStrokeWidth(1.5f)))
    }

    // ---- searching ----

    private fun search() {
        val area = when {
            shapes.isNotEmpty() -> Area.Shapes(shapes.toList())
            pin != null -> Area.Point(pin!!.latitude, pin!!.longitude)
            else -> { status.text = "Drop a pin or draw an area on the map first."; return }
        }
        val wants = Wants(
            milesValue(), nearest.text.toString().toIntOrNull() ?: 0, group.isChecked, words.text.toString(), listOfNotNull(chosenType.ifEmpty { null }),
            listOfNotNull(size.text.toString().toDoubleOrNull()), emptyList(), onSale.isChecked, SORTS[sort.selectedItemPosition].second,
        )
        val req = Search.request("", area, wants, LIMIT)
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
        found.onSuccess { f ->
            val sq = if (f.squareMiles.isNaN()) "" else String.format(Locale.US, ", %,.0f sq mi", f.squareMiles)
            status.text = String.format(Locale.US, "%,d offers at %d stores%s: search %.0f ms, %d ms in all", f.offers, f.stores, sq, f.ms, ms)
            rows.addAll(f.rows.map(::line))
            showPins(f.pins)
            // The type choices with their counts, the one chosen kept.
            val keep = chosenType
            types.clear()
            types.add(ALL_TYPES)
            types.addAll(f.types.map { String.format(Locale.US, "%s (%,d)", it.value, it.count) })
            (type.adapter as ArrayAdapter<*>).notifyDataSetChanged()
            type.setSelection(types.indexOfFirst { it.substringBefore(" (") == keep }.coerceAtLeast(0))
        }.onFailure { status.text = it.message }
    }

    private fun line(r: Row): String {
        fun money(x: Double) = String.format(Locale.US, "$%.2f", x)
        val size = r.label.ifEmpty { if (r.weightG.isNaN()) "" else String.format(Locale.US, "%s g", r.weightG) }
        val perG = if (r.pricePerG.isNaN()) "" else " (${money(r.pricePerG)}/g)"
        val others = if (r.groupOffers > 1) "\n${r.groupOffers} offers at ${r.groupStores} stores" else ""
        val brand = if (r.brand.isEmpty()) "" else "${r.brand} · "
        return "${r.name}\n$brand$size  ${money(r.effPrice)}$perG\n${r.store}, ${r.city} · ${r.miles} mi · ${r.source}$others"
    }

    // ---- state files ----

    private fun openStates() = work.execute {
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

    private fun showStates(states: Result<List<Kept>>, how: String) {
        status.text = states.fold(
            { list ->
                if (list.isEmpty()) "No state downloaded yet: tap State file ($how)."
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
    override fun onResume() { super.onResume(); mapView.onResume() }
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
        val SORTS = listOf("Cheapest per g" to "", "Price" to "price", "Distance" to "distance", "Best deal" to "deal_score")
    }
}
