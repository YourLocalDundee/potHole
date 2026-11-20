package com.pothole.app

import android.app.Activity
import android.app.Application
import android.content.res.Configuration
import android.os.Bundle
import android.os.Handler
import android.os.Looper

/**
 * Keeps `Ui.dark` in step with the phone's dark mode, so the app's own colors follow it (res/values-night), and asks
 * the server for newer state files once a minute while any screen is open ([Updates.whileOpen]).
 */
class PotHoleApp : Application() {
    /** The screens started and not stopped: the minute's check runs while there's one. */
    private var open = 0
    private val handler = Handler(Looper.getMainLooper())
    private val check = object : Runnable {
        override fun run() {
            if (open == 0) return
            Updates.whileOpen(this@PotHoleApp)
            handler.postDelayed(this, Updates.OPEN_EVERY_MS)
        }
    }

    override fun onCreate() {
        super.onCreate()
        // The map's and potHole's native libraries load off the main thread while the first screen is built: the
        // map's (10.8 MB) took 75 to 135 ms of the screen's start when MapLibre loaded it there (emulator, 2026-11-20).
        Thread { runCatching { System.loadLibrary("maplibre") }; runCatching { Class.forName("com.pothole.app.Core") } }.start()
        Ui.dark = Ui.isDark(this)
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            override fun onActivityStarted(a: Activity) {
                // The first check a little after opening, once the states are open; then every minute.
                if (open++ == 0) handler.postDelayed(check, FIRST_CHECK_MS)
            }
            override fun onActivityStopped(a: Activity) {
                if (--open <= 0) { open = 0; handler.removeCallbacks(check) }
            }
            override fun onActivityCreated(a: Activity, saved: Bundle?) {}
            override fun onActivityResumed(a: Activity) {}
            override fun onActivityPaused(a: Activity) {}
            override fun onActivitySaveInstanceState(a: Activity, out: Bundle) {}
            override fun onActivityDestroyed(a: Activity) {}
        })
    }

    private companion object {
        const val FIRST_CHECK_MS = 10_000L
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        Ui.dark = newConfig.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    }
}
