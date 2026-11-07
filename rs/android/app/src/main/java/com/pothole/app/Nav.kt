package com.pothole.app

import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.Toast

/**
 * Handing the drive to the person's map app (HANDOFF.md "Navigation: links, not an engine", decided 2026-11-07):
 * potHole plans, the map app drives. The app is picked once, the first time directions are asked for, and changed in
 * Settings.
 * - Google Maps: the whole trip by link (CartActivity's parts), `google.navigation:` for one stop.
 * - MapQuest: the trip by its directions link, which takes addresses (country, state, city, ZIP and street as path
 *   parts; tested 2026-11-07: three stops routed, a stop without a ZIP only found its city, coordinates not taken).
 *   Its Surveillance Layer shows plate-reader cameras while driving; it doesn't route around them.
 * - DeFlock or FlockHopper (route around cameras): no link takes a destination, so the stop's address is copied and
 *   the app opened; the person pastes it. One stop at a time.
 * - My map app: `geo:`, whichever app the phone opens for it. One stop at a time.
 */
object Nav {
    /** A stop: its store id (0 when not known; then its place finds it), name and place. */
    class Place(val storeId: Int, val name: String, val lat: Double, val lon: Double)

    enum class App(val key: String, val label: String, val about: String, val pkg: String?) {
        GOOGLE("google", "Google Maps", "The whole trip in one link (in parts when it's long).", "com.google.android.apps.maps"),
        MAPQUEST("mapquest", "MapQuest",
            "The whole trip in one link. Turn on its Surveillance Layer (map options) to see plate-reader cameras while you drive; it doesn't route around them.",
            "com.mapquest.android.ace"),
        DEFLOCK("deflock", "DeFlock (routes around cameras)",
            "It can't be given a stop by link: potHole copies the stop's address and opens DeFlock; paste it there. One stop at a time.",
            "me.deflock.deflockapp"),
        FLOCKHOPPER("flockhopper", "FlockHopper (routes around cameras)",
            "It can't be given a stop by link: potHole copies the stop's address and opens FlockHopper; paste it there. One stop at a time.",
            "com.dontgetflocked.flockhopper"),
        GEO("geo", "My map app", "Whichever map app the phone opens for a place. One stop at a time.", null),
    }

    private const val PREFS = "nav"

    fun chosen(context: Context): App? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString("app", null)?.let { k -> App.values().firstOrNull { it.key == k } }

    private fun keep(context: Context, app: App) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString("app", app.key).apply()

    /** The choice screen: each app with what it does; [then] runs with the one picked. */
    fun choose(activity: Activity, then: ((App) -> Unit)? = null) {
        val apps = App.values()
        val items = apps.map { "${it.label}\n${it.about}" }.toTypedArray()
        val now = chosen(activity)
        AlertDialog.Builder(activity).setTitle("Which app drives you there?")
            .setSingleChoiceItems(items, apps.indexOf(now)) { d, i ->
                keep(activity, apps[i])
                d.dismiss()
                then?.invoke(apps[i])
            }
            .setNegativeButton("Cancel", null).show()
    }

    /** Runs [go] with the chosen app, asking first when none is chosen yet. */
    private fun withApp(activity: Activity, go: (App) -> Unit) {
        val app = chosen(activity)
        if (app == null) choose(activity, go) else go(app)
    }

    /** Directions to one stop in the chosen app. */
    fun one(activity: Activity, p: Place) = withApp(activity) { app ->
        when (app) {
            App.GOOGLE -> google(activity, p)
            App.MAPQUEST -> mapquest(activity, listOf(p)) ?: run {
                toast(activity, "MapQuest needs the store's address and ZIP, which this one lacks: opening Google Maps")
                google(activity, p)
            }
            App.DEFLOCK, App.FLOCKHOPPER -> handOff(activity, app, p)
            App.GEO -> geo(activity, p)
        }
    }

    /**
     * The whole trip in the chosen app. [googleTrip] opens it in Google Maps (CartActivity's links, in parts when
     * long). Apps that take one stop at a time get [next], the first stop with something left.
     */
    fun trip(activity: Activity, stops: List<Place>, next: Place?, googleTrip: () -> Unit) = withApp(activity) { app ->
        when (app) {
            App.GOOGLE -> googleTrip()
            App.MAPQUEST -> mapquest(activity, stops) ?: run {
                toast(activity, "A stop has no address and ZIP for MapQuest: opening Google Maps")
                googleTrip()
            }
            App.DEFLOCK, App.FLOCKHOPPER, App.GEO -> {
                if (next == null) return@withApp toast(activity, "Every stop is done")
                toast(activity, "${app.label.substringBefore(" (")} takes one stop at a time: ${next.name} first")
                if (app == App.GEO) geo(activity, next) else handOff(activity, app, next)
            }
        }
    }

    private fun installed(context: Context, pkg: String) =
        runCatching { context.packageManager.getPackageInfo(pkg, 0); true }.getOrDefault(false)

    /** Turn-by-turn to one place in Google Maps; its directions link in a browser when the app isn't there. */
    private fun google(activity: Activity, p: Place) {
        val maps = App.GOOGLE.pkg!!
        if (installed(activity, maps)) {
            val nav = Intent(Intent.ACTION_VIEW, Uri.parse("google.navigation:q=${p.lat},${p.lon}")).setPackage(maps)
            if (runCatching { activity.startActivity(nav) }.isSuccess) return
        }
        view(activity, "https://www.google.com/maps/dir/?api=1&destination=${p.lat},${p.lon}&travelmode=driving")
    }

    private fun geo(activity: Activity, p: Place) {
        val label = Uri.encode(p.name.replace("(", "").replace(")", ""))
        val geo = Intent(Intent.ACTION_VIEW, Uri.parse("geo:${p.lat},${p.lon}?q=${p.lat},${p.lon}($label)"))
        if (runCatching { activity.startActivity(geo) }.isFailure) {
            toast(activity, "No map app opens places on this phone: opening Google Maps in the browser")
            view(activity, "https://www.google.com/maps/dir/?api=1&destination=${p.lat},${p.lon}&travelmode=driving")
        }
    }

    /** A store's address parts from the phone's state files: street, city, state code, state name, ZIP. */
    private class Address(val street: String, val city: String, val st: String, val stateName: String, val zip: String) {
        fun line() = listOf(street, city, listOf(st, zip).filter { it.isNotEmpty() }.joinToString(" ")).filter { it.isNotEmpty() }.joinToString(", ")
    }

    private fun address(p: Place): Address? {
        val r = answer(Core.profile(WireOut().u8(24).u32(p.storeId).f64(p.lat).f64(p.lon).bytes())).getOrNull() ?: return null
        val a = Address(r.text(), r.text(), r.text(), r.text(), r.text())
        return a.takeIf { it.street.isNotEmpty() || it.city.isNotEmpty() }
    }

    /** "220 S 1st St" to "220-s-1st-st", as MapQuest's own links write it. */
    private fun slug(s: String) = s.lowercase().replace(Regex("[^a-z0-9]+"), "-").trim('-')

    /**
     * MapQuest's directions link through [stops] (`/directions/to/us/<state>/<city>/<zip>/<street>/to/...`; the start
     * is left for the person, as MapQuest asks where they're starting). Null when a stop lacks the street, city or
     * ZIP the link needs. The Surveillance Layer reminder shows as it opens.
     */
    private fun mapquest(activity: Activity, stops: List<Place>): Unit? {
        if (stops.isEmpty()) return null
        val parts = stops.map { p ->
            val a = address(p) ?: return null
            val zip = a.zip.take(5)
            if (a.street.isEmpty() || a.city.isEmpty() || a.stateName.isEmpty() || zip.length != 5) return null
            "to/us/${slug(a.stateName)}/${slug(a.city)}/$zip/${slug(a.street)}"
        }
        toast(activity, "In MapQuest, set where you're starting. Turn on its Surveillance Layer to see cameras.")
        view(activity, "https://www.mapquest.com/directions/" + parts.joinToString("/"))
        return Unit
    }

    /** DeFlock or FlockHopper: the stop's address copied, then the app opened (its Play page when it isn't there). */
    private fun handOff(activity: Activity, app: App, p: Place) {
        val a = address(p)
        val text = a?.line()?.takeIf { it.isNotEmpty() } ?: "${p.lat}, ${p.lon}"
        val clip = activity.getSystemService(ClipboardManager::class.java)
        clip.setPrimaryClip(ClipData.newPlainText("${p.name} address", text))
        val name = app.label.substringBefore(" (")
        val pkg = app.pkg!!
        val launch = activity.packageManager.getLaunchIntentForPackage(pkg)
        if (launch != null) {
            toast(activity, "Copied ${p.name}'s address: paste it in $name")
            activity.startActivity(launch)
        } else {
            toast(activity, "Copied ${p.name}'s address. $name isn't installed: opening its Play page")
            val market = Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=$pkg"))
            if (runCatching { activity.startActivity(market) }.isFailure) view(activity, "https://play.google.com/store/apps/details?id=$pkg")
        }
    }

    private fun view(activity: Activity, url: String) {
        android.util.Log.i("potHole", "directions: $url")
        runCatching { activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
            .onFailure { toast(activity, "Nothing on this phone opens $url") }
    }

    private fun toast(context: Context, text: String) = Toast.makeText(context, text, Toast.LENGTH_LONG).show()
}
