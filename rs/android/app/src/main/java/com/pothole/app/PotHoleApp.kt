package com.pothole.app

import android.app.Application
import android.content.res.Configuration

/** Keeps `Ui.dark` in step with the phone's dark mode, so the app's own colors follow it (res/values-night). */
class PotHoleApp : Application() {
    override fun onCreate() {
        super.onCreate()
        Ui.dark = Ui.isDark(this)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        Ui.dark = newConfig.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    }
}
