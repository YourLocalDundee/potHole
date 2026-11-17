package com.pothole.app

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.widget.LinearLayout
import android.widget.ScrollView
import com.pothole.app.Ui.button
import com.pothole.app.Ui.column
import com.pothole.app.Ui.fill
import com.pothole.app.Ui.row
import com.pothole.app.Ui.screens
import com.pothole.app.Ui.stack
import com.pothole.app.Ui.text

/**
 * A store's page (the website's store panel): open now and today's hours, address, Call, Website and Navigate, the
 * week's hours, license and services, its deals, how each source lists it (with "Check the menu yourself" and when
 * potHole last read it), flags and the last 60 days' events. All from the state file (`Phone::store_page`).
 */
class StoreActivity : Activity() {
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val id = intent.getIntExtra("store", -1)
        val body = stack()
        setContentView(column(screens()).apply { fill(ScrollView(this@StoreActivity).apply { addView(body) }) })
        val r = answer(Core.store(WireOut().u32(id).bytes())).getOrElse { body.addView(text(it.message ?: "No store page")); return }

        val name = r.text()
        val place = r.text()
        val phone = r.text()
        val website = r.text()
        val open = r.u8()
        val status = r.text()
        val week = List(r.u32()) { r.text() }
        val license = r.text()
        val services = r.text()
        val flags = List(r.u32()) { r.text() }
        class Src(val source: String, val name: String, val url: String, val fetched: Long, val status: String, val note: String)
        val sources = List(r.u32()) { Src(r.text(), r.text(), r.text(), r.i64(), r.text(), r.text()) }
        class Deal(val title: String, val kind: String, val label: String, val detail: String, val who: String, val days: String, val ends: Long)
        val deals = List(r.u32()) { Deal(r.text(), r.text(), r.text(), r.text(), r.text(), r.text(), r.i64()) }
        class Ev(val kind: String, val detail: String, val at: Long)
        val events = List(r.u32()) { Ev(r.text(), r.text(), r.i64()) }
        val lat = r.f64()
        val lon = r.f64()
        val items = r.u32()

        body.addView(text(name, 20f))
        val openLine = when (open) { 1 -> "Open now"; 0 -> "Closed now"; else -> "" }
        body.addView(text(listOf(openLine, status.takeIf { it != "Hours unknown" || open == 2 }.orEmpty()).filter { it.isNotEmpty() }.joinToString(" · ")).apply {
            setTextColor(if (open == 1) Ui.PRICE else Ui.MUTED)
            typeface = android.graphics.Typeface.DEFAULT_BOLD
        })
        if (place.isNotEmpty()) body.addView(text(place))
        body.addView(text("$items item${if (items == 1) "" else "s"} on its menu").apply { setTextColor(Ui.MUTED) })

        val actions = mutableListOf<android.view.View>()
        if (phone.isNotEmpty()) actions += button("Call") { view("tel:${phone.filter { it.isDigit() || it == '+' }}") }
        if (website.isNotEmpty()) actions += button("Website") { view(if (website.startsWith("http")) website else "https://$website") }
        if (!lat.isNaN()) actions += button("Navigate", primary = true) { Nav.one(this, Nav.Place(id, name, lat, lon)) }
        if (actions.isNotEmpty()) body.addView(row(*actions.toTypedArray()))
        // A favorite: listed on the Saved screen, and its new deals come as a notification.
        fun favLabel() = if (Favorites.has(this, id)) "★ Favorite (tap to remove)" else "☆ Add to favorites"
        body.addView(button(favLabel()) {}.apply { setOnClickListener { Favorites.toggle(this@StoreActivity, id, name); text = favLabel() } })

        if (week.isNotEmpty()) {
            body.addView(text("Hours", 16f))
            body.addView(text(week.joinToString("\n")))
        }
        if (license.isNotEmpty() || services.isNotEmpty()) {
            body.addView(text("License and services", 16f))
            body.addView(text(listOf(license.takeIf { it.isNotEmpty() }?.let { "License: $it" }, services.takeIf { it.isNotEmpty() })
                .filterNotNull().joinToString("\n")))
        }
        body.addView(text("Deals", 16f))
        if (deals.isEmpty()) body.addView(text("No deals listed right now").apply { setTextColor(Ui.MUTED) })
        for (d in deals) {
            val lines = listOfNotNull(
                listOf(d.kind, d.title).filter { it.isNotEmpty() }.joinToString(": "),
                d.label.takeIf { it.isNotEmpty() && it != d.title },
                d.detail.takeIf { it.isNotEmpty() && it != d.label },
                d.who.takeIf { it.isNotEmpty() }?.let { "For $it" },
                d.days.takeIf { it.isNotEmpty() }?.let { "On $it" },
                d.ends.takeIf { it != Long.MIN_VALUE }?.let { "Ends ${Ui.date(it)}" },
            )
            body.addView(card(lines.joinToString("\n")))
        }
        // Where potHole's prices come from, so anyone can check them against the source's own menu.
        body.addView(text("Where the prices come from", 16f))
        for (s in sources) {
            val when_ = if (s.fetched == Long.MIN_VALUE) "menu not read yet" else "menu read ${ago(s.fetched)}"
            val lines = listOfNotNull(
                "${label(s.source)}${if (s.name.isNotEmpty() && s.name != name) " as \"${s.name}\"" else ""}",
                when_,
                s.status.takeIf { it.isNotEmpty() && it !in setOf("ok", "fresh", "same", "unchanged") }?.let { "Menu: $it" },
                s.note.takeIf { it.isNotEmpty() },
            )
            body.addView(card(lines.joinToString("\n")))
            if (s.url.isNotEmpty()) body.addView(button("Check the ${label(s.source)} menu yourself") { view(s.url) })
        }
        if (flags.isNotEmpty()) {
            body.addView(text("Worth knowing", 16f))
            body.addView(text(flags.joinToString("\n") { "· $it" }).apply { setTextColor(0xffc2410c.toInt()) })
        }
        if (events.isNotEmpty()) {
            body.addView(text("Recent changes", 16f))
            body.addView(text(events.joinToString("\n") { e ->
                "${Ui.date(e.at)}: ${e.kind}${if (e.detail.isEmpty()) "" else " (${e.detail})"}"
            }))
        }
        body.addView(text(" "))
    }

    private fun card(s: String) = text(s).apply {
        background = Ui.run { context.rounded(if (Ui.dark) 0xff222b26.toInt() else 0xfff1f5f2.toInt(), radius = 10) }
        setPadding(Ui.run { context.dp(10) }, Ui.run { context.dp(8) }, Ui.run { context.dp(10) }, Ui.run { context.dp(8) })
        layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
    }

    private fun label(source: String) = when (source) {
        "weedmaps" -> "Weedmaps"; "leafly" -> "Leafly"; "dutchie" -> "Dutchie"; "jane" -> "Jane"
        "registry" -> "the state license list"; "website" -> "the store's website"
        else -> source.replaceFirstChar { it.uppercase() }
    }

    private fun ago(ms: Long): String {
        val mins = (System.currentTimeMillis() - ms) / 60_000
        return when {
            mins < 60 -> "$mins min ago"
            mins < 48 * 60 -> "${mins / 60} h ago"
            else -> "${mins / 1440} days ago (${Ui.date(ms)})"
        }
    }

    private fun view(url: String) {
        runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
    }
}
