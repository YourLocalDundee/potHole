package com.pothole.app

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.TextView
import java.util.Locale
import java.util.concurrent.Executors

/** Small layout helpers the screens share: framework Views only. */
object Ui {
    /** Rust's calls run here, off the screen's thread. */
    val work = Executors.newSingleThreadExecutor()

    fun Context.dp(x: Int) = (x * resources.displayMetrics.density).toInt()

    fun Context.column(vararg views: View) = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(8), dp(8), dp(8), dp(8))
        fitsSystemWindows = true
        for (v in views) addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
    }

    fun Context.row(vararg views: View) = LinearLayout(this).apply {
        orientation = LinearLayout.HORIZONTAL
        for (v in views) addView(v, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
    }

    fun Context.button(label: String, onClick: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        setOnClickListener { onClick() }
    }

    fun Context.text(s: String = "", size: Float = 14f) = TextView(this).apply { text = s; textSize = size }

    /** A list that takes the room left in a column. */
    fun LinearLayout.fill(view: View) = addView(view, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))

    /** The screens, in a bar that scrolls sideways as today's does. */
    fun Activity.screens(): View {
        val bar = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        for ((label, screen) in listOf(
            "Search" to MainActivity::class.java, "Deals" to DealsActivity::class.java, "Cart" to CartActivity::class.java,
            "Trips" to TripsActivity::class.java, "Saved" to SavedActivity::class.java, "Reports" to ReportsActivity::class.java,
            "Settings" to SettingsActivity::class.java,
        )) {
            bar.addView(button(label) {
                if (this::class.java != screen) startActivity(Intent(this, screen).addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT))
            })
        }
        return HorizontalScrollView(this).apply { addView(bar) }
    }

    fun money(x: Double) = if (x.isNaN()) "" else String.format(Locale.US, "$%.2f", x)

    fun date(ms: Long): String = if (ms == Long.MIN_VALUE) "" else java.text.DateFormat.getDateInstance().format(java.util.Date(ms))

    /** A list of lines; [tint] gives a line's background (0 for none). */
    class Lines(context: Context, private val tint: (Int) -> Int = { 0 }) :
        ArrayAdapter<String>(context, android.R.layout.simple_list_item_1, mutableListOf()) {
        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            val v = super.getView(position, convertView, parent)
            v.setBackgroundColor(tint(position))
            return v
        }
    }

    fun Context.list(adapter: ArrayAdapter<String>) = ListView(this).apply { this.adapter = adapter }

    /** Darker medical (blue) and recreational (green) tints, told apart while scrolling (Joseph, 2026-10-25); deeper
     *  ones in the dark theme, so the text stays readable. */
    fun Context.licenseTint(license: String): Int {
        // Dark when the theme's text is light, whatever the phone's night setting.
        val attrs = obtainStyledAttributes(intArrayOf(android.R.attr.textColorPrimary))
        val textColor = attrs.getColor(0, Color.BLACK)
        attrs.recycle()
        val dark = Color.luminance(textColor) > 0.5f
        return when (license) {
            "medical" -> if (dark) Color.rgb(30, 58, 112) else Color.rgb(0xcf, 0xe0, 0xfc)
            "recreational" -> if (dark) Color.rgb(24, 84, 48) else Color.rgb(0xc8, 0xeb, 0xd3)
            else -> 0
        }
    }

    /** Directions in the maps app (`navigateUrl`). */
    fun Context.navigate(lat: Double, lon: Double) =
        startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://www.google.com/maps/dir/?api=1&destination=$lat,$lon&travelmode=driving")))
}
