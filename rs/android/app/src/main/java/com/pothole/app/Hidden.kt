package com.pothole.app

import android.content.Context

/**
 * Prices marked wrong on this phone ("This price is wrong: hide it" on a result): left out of the results here. Kept
 * on the phone only; nothing is sent (Joseph didn't want price reports from strangers). Settings brings them back.
 */
object Hidden {
    private const val PREFS = "hidden-prices"

    private fun key(itemId: Long, tier: Int) = "$itemId:$tier"

    fun all(context: Context): Set<String> = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getStringSet("keys", emptySet()).orEmpty()

    fun hide(context: Context, itemId: Long, tier: Int) {
        val p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        p.edit().putStringSet("keys", all(context) + key(itemId, tier)).apply()
    }

    fun clear(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove("keys").apply()

    /** The rows without the hidden prices. */
    fun filter(context: Context, rows: List<Row>): List<Row> {
        val h = all(context)
        return if (h.isEmpty()) rows else rows.filter { key(it.itemId, it.tier) !in h }
    }
}
