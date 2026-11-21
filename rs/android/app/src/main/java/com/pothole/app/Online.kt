package com.pothole.app

import android.app.Activity
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import com.pothole.app.Ui.button
import com.pothole.app.Ui.dp

/**
 * potHole needs a connection (Joseph, 2026-11-20): prices and stock are only worth showing while the phone can ask
 * for the newest, so with no connection every screen is covered by a notice until it's back. Nothing is searched or
 * shown from what the phone last downloaded.
 */
object Online {
    private val main = Handler(Looper.getMainLooper())
    private var watching: ConnectivityManager.NetworkCallback? = null
    /** What the watcher last heard of the phone's network (null for none), once it has heard anything: asking
     *  Android from inside its callbacks can still give the network that was just lost. */
    @Volatile private var heard = false
    @Volatile private var live: NetworkCapabilities? = null
    /** The screen in front, which the notice covers. */
    private var front: Activity? = null

    /** The last check for newer state files didn't reach the server ([Updates.whileOpen]). */
    @Volatile var checkFailed = false

    /** The phone has a network to the internet. One Android hasn't confirmed yet (a sign-in page, or a network that
     *  blocks Android's test) counts until a check of ours fails on it. */
    fun now(context: Context): Boolean {
        val caps = caps(context) ?: return false
        return caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) || !checkFailed
    }

    /** The phone has a network at all, confirmed or not: worth a check of ours. */
    fun network(context: Context) = caps(context) != null

    private fun caps(context: Context): NetworkCapabilities? {
        val caps = if (heard) live else {
            val cm = context.getSystemService(ConnectivityManager::class.java) ?: return null
            cm.getNetworkCapabilities(cm.activeNetwork ?: return null)
        }
        return caps?.takeIf { it.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) }
    }

    /** A screen came to the front: it's covered when there's no connection. */
    fun front(a: Activity) {
        front = a
        show(a)
    }

    fun left(a: Activity) {
        if (front === a) front = null
    }

    /** Follows the connection while a screen is open. */
    fun watch(context: Context) {
        if (watching != null) return
        val cm = context.getSystemService(ConnectivityManager::class.java) ?: return
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onLost(network: Network) {
                live = null
                heard = true
                again()
            }
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                live = caps
                heard = true
                again()
            }
        }
        runCatching { cm.registerDefaultNetworkCallback(cb) }.onSuccess { watching = cb }
    }

    fun unwatch(context: Context) {
        val cb = watching ?: return
        watching = null
        heard = false
        runCatching { context.getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(cb) }
    }

    /** The connection may have changed: the front screen's notice follows. From any thread. */
    fun again() {
        main.post { front?.let(::show) }
    }

    private fun show(a: Activity) {
        val root = a.window?.decorView as? ViewGroup ?: return
        val notice = root.findViewWithTag<View>(TAG)
        if (now(a)) {
            notice?.let(root::removeView)
            return
        }
        if (notice != null) return
        val words = LinearLayout(a).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(a.dp(28), 0, a.dp(28), 0)
            addView(TextView(a).apply {
                text = "No connection"
                textSize = 22f
                gravity = Gravity.CENTER
                setTextColor(Ui.NAV)
                typeface = android.graphics.Typeface.DEFAULT_BOLD
            }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
            addView(TextView(a).apply {
                text = "potHole shows today's prices and what's in stock, so it needs the internet. Connect to continue."
                textSize = 16f
                gravity = Gravity.CENTER
                setTextColor(Ui.MUTED)
            }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(0, a.dp(10), 0, a.dp(18)) })
            addView(a.button("Try again", primary = true) {
                checkFailed = false
                show(a)
                Updates.whileOpen(a.applicationContext)
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        }
        root.addView(FrameLayout(a).apply {
            tag = TAG
            setBackgroundColor(Ui.SURFACE)
            // Over everything on the screen, and taking its touches and keys.
            elevation = a.dp(64).toFloat()
            isClickable = true
            isFocusable = true
            isFocusableInTouchMode = true
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
            addView(words, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER))
            // The header's green behind the status bar, whose icons are white on every screen.
            val bar = View(a).apply { setBackgroundColor(Ui.BAR) }
            addView(bar, FrameLayout.LayoutParams(MATCH_PARENT, 0, Gravity.TOP))
            setOnApplyWindowInsetsListener { _, ins ->
                @Suppress("DEPRECATION")
                bar.layoutParams = bar.layoutParams.apply { height = ins.systemWindowInsetTop }
                ins
            }
            requestFocus()
        }, ViewGroup.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        root.requestApplyInsets()
        // The keyboard a field had open goes.
        a.getSystemService(android.view.inputmethod.InputMethodManager::class.java)?.hideSoftInputFromWindow(root.windowToken, 0)
    }

    private const val TAG = "no-connection"
}
