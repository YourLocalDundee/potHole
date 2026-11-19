package com.pothole.app

import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.IBinder

/**
 * Push messages, in a build without `app/google-services.json`: the names `src/push` has, doing nothing, so the rest
 * of the app is the same either way and no Firebase library is in the APK.
 */
object Push {
    fun sync(context: Context, states: List<String>) {}
}

/** Named in the manifest (switched off in this build). */
class PushService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null
}
