package com.pothole.app

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.widget.RemoteViews
import java.util.Locale

/**
 * The home screen widget: the cheapest eighth (3.5 g of flower, flagged prices left out) within 25 miles of the home
 * ZIP. `refresh` runs a search after each background update and when the app opens; the widget shows the last one.
 * A tap opens the app.
 */
class CheapestWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) = draw(context, manager, ids)

    companion object {
        private const val PREFS = "widget"

        private fun draw(context: Context, manager: AppWidgetManager, ids: IntArray) {
            val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val views = RemoteViews(context.packageName, R.layout.widget)
            views.setTextViewText(R.id.widget_price, p.getString("price", null) ?: "Open potHole to set your home ZIP")
            views.setTextViewText(R.id.widget_where, p.getString("where", "") ?: "")
            val open = PendingIntent.getActivity(context, 4, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            views.setOnClickPendingIntent(R.id.widget_root, open)
            for (id in ids) manager.updateAppWidget(id, views)
        }

        /** Searches for the cheapest eighth near home and redraws any widgets. Off the screen's thread. */
        fun refresh(context: Context) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, CheapestWidget::class.java))
            if (ids.isEmpty()) return
            val home = HomeArea.home(context)
            if (home != null) {
                val wants = Wants(25.0, 0, false, "", "price:asc", mapOf(
                    "productTypes" to Filter.Texts(listOf("Flower")), "sizesG" to Filter.Numbers(listOf(3.5)), "hideFlagged" to Filter.Yes,
                ))
                val best = Search.read(Core.search(Search.request("", Area.Point(home.lat, home.lon), wants, 5))).getOrNull()?.rows?.firstOrNull()
                if (best != null) {
                    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                        .putString("price", String.format(Locale.US, "$%.2f · %s", best.effPrice, best.name))
                        .putString("where", String.format(Locale.US, "%s, %s · %.1f mi · %s", best.store, best.city, best.miles,
                            java.text.SimpleDateFormat("MMM d, h:mm a", Locale.US).format(java.util.Date())))
                        .apply()
                }
            }
            draw(context, manager, ids)
        }
    }
}
