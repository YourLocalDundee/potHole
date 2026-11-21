package com.pothole.app

import android.app.Activity
import android.app.Application
import android.content.res.Configuration
import android.os.Bundle
import android.os.Handler
import android.os.Looper

/**
 * Keeps `Ui.dark` in step with the phone's dark mode, so the app's own colors follow it (res/values-night), and asks
 * the server for newer state files once a minute while any screen is open ([Updates.whileOpen]). When the last screen
 * is left, the state files' memory is let go ([Core.rest]); it's read in again when a screen comes back. With no
 * connection every screen is covered by a notice ([Online]).
 */
class PotHoleApp : Application() {
    /** The screens started and not stopped: the minute's check runs while there's one. */
    private var open = 0
    private val handler = Handler(Looper.getMainLooper())
    private var mapLoading = false

    /** Starts loading the map's native library, once, when the map's screen is being made (before its own code
     *  runs on Android 10 and later, during it on older phones). */
    private fun loadMap(a: Activity) {
        if (mapLoading || a !is MainActivity) return
        mapLoading = true
        Thread { runCatching { System.loadLibrary("maplibre") } }.start()
    }

    /** The state files' memory was let go, and no screen has come back since. */
    private var resting = false
    private val rest = Runnable {
        resting = true
        Thread { runCatching { Core.rest(byteArrayOf(0)) } }.start()
    }
    private val check = object : Runnable {
        override fun run() {
            if (open == 0) return
            Updates.whileOpen(this@PotHoleApp)
            handler.postDelayed(this, Updates.OPEN_EVERY_MS)
        }
    }

    override fun onCreate() {
        super.onCreate()
        // potHole's native library loads off the main thread while the first screen is built. The map's (10.8 MB,
        // 75 to 135 ms when MapLibre loaded it on the main thread; emulator, 2026-11-20) loads the same way once the
        // map's screen is being made ([loadMap]): a background job's process never needs it.
        Thread { runCatching { Class.forName("com.pothole.app.Core") } }.start()
        Ui.dark = Ui.isDark(this)
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            override fun onActivityStarted(a: Activity) {
                // The first check a little after opening, once the states are open; then every minute.
                if (open++ == 0) {
                    Online.watch(this@PotHoleApp)
                    handler.postDelayed(check, FIRST_CHECK_MS)
                    handler.removeCallbacks(rest)
                    if (resting) {
                        resting = false
                        Thread { runCatching { Core.rest(byteArrayOf(1)) } }.start()
                    }
                }
                shown = true
            }
            override fun onActivityStopped(a: Activity) {
                if (--open <= 0) {
                    open = 0
                    shown = false
                    Online.unwatch(this@PotHoleApp)
                    handler.removeCallbacks(check)
                    // A moment later, so turning the phone (one screen stops, its twin starts) lets nothing go.
                    // Not longer: Android may freeze a hidden app within seconds.
                    handler.postDelayed(rest, REST_AFTER_MS)
                }
            }
            override fun onActivityPreCreated(a: Activity, saved: Bundle?) = loadMap(a)
            override fun onActivityCreated(a: Activity, saved: Bundle?) = loadMap(a)
            override fun onActivityResumed(a: Activity) = Online.front(a)
            override fun onActivityPaused(a: Activity) = Online.left(a)
            override fun onActivitySaveInstanceState(a: Activity, out: Bundle) {}
            override fun onActivityDestroyed(a: Activity) {}
        })
    }

    companion object {
        private const val FIRST_CHECK_MS = 10_000L
        private const val REST_AFTER_MS = 2_000L

        /** A screen of the app is started. Background jobs read it to keep the state files out of memory. */
        @Volatile var shown = false
            private set

        /** After a background job: lets go of what its searches read in, unless a screen is open. */
        fun restIfHidden() {
            if (!shown) runCatching { Core.rest(byteArrayOf(0)) }
        }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        Ui.dark = newConfig.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    }
}
