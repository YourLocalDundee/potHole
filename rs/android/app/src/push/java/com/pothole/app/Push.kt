package com.pothole.app

import android.content.Context
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage

/**
 * Push messages (Firebase Cloud Messaging): minime tells the phone the moment a state has a newer file, so the phone
 * needn't wait for its 15-minute job. Built in only when `app/google-services.json` is there (build.gradle.kts);
 * without it `src/nopush` gives the same names doing nothing.
 *
 * The phone follows one topic per state it keeps ("state-OK"). minime (`deploy/minime/push/push.py`) sends that topic
 * the state and its new number; nothing about the phone or its searches goes to Google beyond the app's own
 * installation id, which Firebase makes to deliver messages.
 */
object Push {
    private const val PREFS = "push"
    private const val TOPICS = "topics"

    fun topic(state: String) = "state-$state"

    /** Follows the states on the phone, and stops following ones no longer on it. Nothing when Firebase isn't set up
     *  for this build (the Play package with no entry in google-services.json) or the phone has no Play services. */
    fun sync(context: Context, states: List<String>) {
        runCatching {
            if (FirebaseApp.getApps(context).isEmpty()) return
            val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val had = prefs.getStringSet(TOPICS, emptySet()) ?: emptySet()
            val want = states.map(::topic).toSet()
            if (had == want) return
            val messaging = FirebaseMessaging.getInstance()
            (want - had).forEach { messaging.subscribeToTopic(it) }
            (had - want).forEach { messaging.unsubscribeFromTopic(it) }
            prefs.edit().putStringSet(TOPICS, want).apply()
        }
    }
}

/** A message from minime: `state` has file number `seq`. The update runs right here when the phone's is older. */
class PushService : FirebaseMessagingService() {
    override fun onMessageReceived(message: RemoteMessage) {
        val state = message.data["state"] ?: return
        val seq = message.data["seq"]?.toLongOrNull() ?: return
        Updates.open(this)
        val have = readStates(Core.states()).getOrDefault(emptyList()).firstOrNull { it.state == state } ?: return
        if (have.seq >= seq) return
        readUpdate(Core.update(updateRequest(true))).onSuccess {
            Updates.notifyAlerts(this, it.alerts)
            runCatching { CheapestWidget.refresh(this) }
        }
    }

    /** Topics belong to the installation, not the token: nothing to send anywhere when it changes. */
    override fun onNewToken(token: String) {}
}
