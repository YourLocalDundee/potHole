package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.MediaStore
import android.text.InputType
import android.widget.EditText
import com.pothole.app.Ui.column
import com.pothole.app.Ui.fill
import com.pothole.app.Ui.list
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.text
import java.util.Locale

/**
 * Finished trips (`TripsView`): what each cost at each store, the estimated tax, what was paid (filled in from the
 * receipts), receipt photos, and totals by month. Rust keeps them and does the sums (`Core.profile`).
 */
class TripsActivity : Activity() {
    private class StopRow(val trip: Int, val stop: Int, val title: String)

    private class TripRow(val index: Int, val text: String, val stops: List<StopRow>, val photos: List<String>)

    private lateinit var status: android.widget.TextView
    private lateinit var lines: Ui.Lines
    private var trips: List<TripRow> = emptyList()
    private var photoFor = -1
    private var photoUri: Uri? = null

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        status = text()
        lines = Ui.Lines(this)
        val list = list(lines).apply { setOnItemClickListener { _, _, i, _ -> trips.getOrNull(i)?.let(::open) } }
        setContentView(column(screens(), status).apply { fill(list) })
    }

    override fun onResume() {
        super.onResume()
        show(Core.profile(WireOut().u8(16).bytes()))
    }

    private fun show(bytes: ByteArray) {
        val r = answer(bytes).getOrElse { status.text = it.message; return }
        trips = List(r.u32()) {
            val index = r.u32()
            val at = r.i64()
            val (total, tax, paid) = Triple(r.f64(), r.f64(), r.f64())
            val stops = List(r.u32()) { s ->
                val (store, city, items) = Triple(r.text(), r.text(), r.text())
                val (sub, stax, spaid) = Triple(r.f64(), r.f64(), r.f64())
                val paidText = if (spaid.isNaN()) "paid not entered" else "paid ${Ui.money(spaid)}"
                StopRow(index, s, "$store${if (city.isEmpty()) "" else ", $city"}: ${Ui.money(sub)} + about ${Ui.money(stax)} tax, $paidText\n  $items")
            }
            val photos = List(r.u32()) { r.text() }
            val head = "${Ui.date(at)}: ${Ui.money(total)} + about ${Ui.money(tax)} tax" +
                (if (paid.isNaN()) "" else ", paid ${Ui.money(paid)}") + (if (photos.isEmpty()) "" else ", ${photos.size} photo${if (photos.size > 1) "s" else ""}")
            TripRow(index, head + "\n" + stops.joinToString("\n") { it.title }, stops, photos)
        }
        val months = List(r.u32()) {
            val (month, n) = r.text() to r.u32()
            val (total, paid) = r.f64() to r.f64()
            val saved = r.f64()
            String.format(Locale.US, "%s: %d trip%s, %s with tax%s%s", month, n, if (n > 1) "s" else "", Ui.money(total),
                if (paid > 0) ", ${Ui.money(paid)} paid" else "", if (saved > 0) ", saved ${Ui.money(saved)} against typical prices" else "")
        }
        status.text = if (trips.isEmpty()) "No trips yet: finish one from the cart." else "By month:\n" + months.joinToString("\n") + "\nTap a trip to fill in what you paid or add a receipt photo."
        lines.clear()
        lines.addAll(trips.map { it.text })
    }

    private fun open(t: TripRow) {
        val choices = t.stops.map { "What I paid at ${it.title.substringBefore(':')}" } + "Add a receipt photo" +
            t.photos.mapIndexed { i, _ -> "Receipt photo ${i + 1}" } + "Remove this trip"
        AlertDialog.Builder(this).setItems(choices.toTypedArray()) { _, i ->
            when {
                i < t.stops.size -> paid(t.stops[i])
                i == t.stops.size -> photo(t.index)
                i == choices.size - 1 -> AlertDialog.Builder(this).setMessage("Remove this trip and its totals? Receipt photos stay in the photo library.")
                    .setPositiveButton("Remove") { _, _ -> show(Core.profile(WireOut().u8(26).u32(t.index).bytes())) }
                    .setNegativeButton("Cancel", null).show()
                else -> startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(t.photos[i - t.stops.size - 1])).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
            }
        }.show()
    }

    private fun paid(s: StopRow) {
        val input = EditText(this).apply { inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL; hint = "Receipt total" }
        AlertDialog.Builder(this).setTitle(s.title.substringBefore(':')).setView(input).setPositiveButton("Save") { _, _ ->
            show(Core.profile(WireOut().u8(17).u32(s.trip).u32(s.stop).f64(input.text.toString().toDoubleOrNull() ?: Double.NaN).bytes()))
        }.setNegativeButton("Cancel", null).show()
    }

    /** The camera saves the photo to the phone's photo library; the trip keeps a link to it. */
    private fun photo(trip: Int) {
        val values = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, "potHole receipt ${System.currentTimeMillis()}.jpg")
            put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg")
        }
        val uri = contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: return
        photoFor = trip
        photoUri = uri
        @Suppress("DEPRECATION")
        startActivityForResult(Intent(MediaStore.ACTION_IMAGE_CAPTURE).putExtra(MediaStore.EXTRA_OUTPUT, uri), PHOTO)
    }

    @Deprecated("Framework Activity results")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(request, result, data)
        val uri = photoUri ?: return
        if (request != PHOTO) return
        if (result == RESULT_OK) show(Core.profile(WireOut().u8(18).u32(photoFor).text(uri.toString()).bytes()))
        else contentResolver.delete(uri, null, null)
        photoUri = null
    }

    private companion object {
        const val PHOTO = 3
    }
}
