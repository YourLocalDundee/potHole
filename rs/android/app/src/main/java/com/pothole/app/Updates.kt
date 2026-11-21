package com.pothole.app

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.Build
import java.util.Locale

/** One state's result of an update: the sequence it had (0 for none) and has now, bytes downloaded, and how. */
class StateResult(val state: String, val from: Long, val to: Long, val downloaded: Long, val how: String)

/** A state the server has: its sequence, when it was built and its whole file's bytes. */
class Offered(val state: String, val seq: Long, val builtAt: Long, val bytes: Long)

class UpdateOutcome(
    val reached: Boolean, val note: String, val offered: List<Offered>, val results: List<StateResult>, val alerts: Int,
    val lastCheck: Long, val next: Long,
)

/** [Core.update]'s request: 1 to download and apply (0 only looks), then the states to add. */
fun updateRequest(apply: Boolean, add: List<String> = emptyList()): ByteArray {
    val w = WireOut().u8(if (apply) 1 else 0).u32(add.size)
    add.forEach(w::text)
    return w.bytes()
}

fun readUpdate(bytes: ByteArray): Result<UpdateOutcome> = answer(bytes).map { r ->
    val (reached, note) = (r.u8() == 1) to r.text()
    val offered = List(r.u32()) { Offered(r.text(), r.i64(), r.i64(), r.i64()) }
    val results = List(r.u32()) { StateResult(r.text(), r.i64(), r.i64(), r.i64(), r.text()) }
    UpdateOutcome(reached, note, offered, results, r.u32(), r.i64(), r.i64())
}

/** The update settings (profile op 21): the server ("" for minime's), minime's, last check, last reached, the last
 *  note, how often, and the next update (ms). */
class UpdateInfo(
    val url: String, val minime: String, val lastCheck: Long, val lastOk: Long, val note: String, val every: Long, val next: Long,
    /** The miles around the phone its own refresh covers (0 for the whole state). */
    val backupMiles: Double,
)

fun readUpdateInfo(bytes: ByteArray): Result<UpdateInfo> = answer(bytes).map { r ->
    UpdateInfo(r.text(), r.text(), r.i64(), r.i64(), r.text(), r.i64(), r.i64(), r.f64())
}

fun updateInfo(): Result<UpdateInfo> = readUpdateInfo(Core.profile(WireOut().u8(21).bytes()))

/** What the running update is doing, or "" when none runs. */
fun updateProgress(): String = answer(Core.updateProgress()).map { it.text() }.getOrDefault("")

/** What the phone's own refresh from the sources is doing, or "" when none runs. */
fun backupProgress(): String = answer(Core.backupProgress()).map { it.text() }.getOrDefault("")

/** One state's part of a refresh from the sources ([Core.backup]). */
class BackupState(val state: String, val swapped: Boolean, val done: Int, val total: Int, val note: String)

fun readBackup(bytes: ByteArray): Result<Pair<List<BackupState>, Boolean>> = answer(bytes).map { r ->
    List(r.u32()) { BackupState(r.text(), r.u8() == 1, r.u32(), r.u32(), r.text()) } to (r.u8() == 1)
}

/** The state updates' job: every [UpdateInfo.every] with a network, kept across restarts. */
object Updates {
    private const val JOB = 12

    /** The refresh's slices take turns between two job ids: a slice schedules the next under the other one while it
     *  still runs (the same id would stop it, and a finished job can still look scheduled for a moment). */
    private val BACKUP = intArrayOf(13, 14)
    /** A slice of the refresh from the sources: under Android's ten minutes for a background job. */
    const val SLICE_SECONDS = 540
    /** Data this old, with minime out of reach, gets the phone's own refresh. */
    const val STALE_MS = 24 * 3_600_000L

    /** A slice of the phone's own refresh (`BackupJob`), as soon as there's a network: the next one after the slice
     *  [after] (its job id), or, with none, a first one unless a refresh is already scheduled or running. */
    fun scheduleBackup(context: Context, after: Int? = null) {
        val js = context.getSystemService(JobScheduler::class.java)
        if (after == null && BACKUP.any { js.getPendingJob(it) != null }) return
        val id = if (after == BACKUP[0]) BACKUP[1] else BACKUP[0]
        js.schedule(JobInfo.Builder(id, ComponentName(context, BackupJob::class.java)).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).build())
    }

    /** After an update that couldn't reach the server: the phone refreshes itself when its data is over a day old. */
    fun backupIfStale(context: Context, o: UpdateOutcome) {
        if (o.reached) return
        val oldest = readStates(Core.states()).getOrDefault(emptyList()).minOfOrNull { it.builtAt } ?: return
        if (System.currentTimeMillis() - oldest > STALE_MS) scheduleBackup(context)
    }

    /** Schedules the job once (a job already scheduled keeps its timing, unless its period changed: 3 h to 15 min). */
    fun schedule(context: Context, every: Long) {
        val js = context.getSystemService(JobScheduler::class.java)
        val pending = js.getPendingJob(JOB)
        if (pending != null && pending.intervalMillis == every) return
        if (pending != null) js.cancel(JOB)
        js.schedule(
            JobInfo.Builder(JOB, ComponentName(context, UpdateJob::class.java))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setPeriodic(every)
                .setPersisted(true)
                .build(),
        )
    }

    /** While a screen is open, the server is asked this often for newer state files (the job's 15 minutes is the
     *  shortest Android allows in the background). A check that finds nothing new is a few hundred bytes and about
     *  10 ms. A minute until 0.6.11. */
    const val OPEN_EVERY_MS = 30_000L

    /** One check while a screen is open: newer state files are taken in, and the saved searches' alerts told. Nothing
     *  when the states aren't opened yet or none is on the phone; an update already running is left to finish. */
    fun whileOpen(context: Context) {
        Thread {
            if (readStates(Core.states()).getOrDefault(emptyList()).isEmpty()) return@Thread
            // With no connection there's nothing to ask ([Online] covers the screen until it's back).
            if (!Online.network(context)) return@Thread
            readUpdate(Core.update(updateRequest(true))).onSuccess {
                notifyAlerts(context, it.alerts)
                // A network that Android hasn't confirmed and that doesn't reach the server counts as none.
                Online.checkFailed = !it.reached
                Online.again()
            }
        }.start()
    }

    /** Rust's state files, opened if the app hasn't (the job can start with no screen open: then nothing is read
     *  into memory for a first search, which only a screen needs). */
    fun open(context: Context) {
        if (answer(Core.states()).isFailure) {
            if (PotHoleApp.shown) Core.open(context.filesDir.path) else Core.openQuiet(context.filesDir.path)
        }
    }

    /** Where the phone is, when location is allowed and it has a fix. */
    fun here(context: Context): android.location.Location? {
        if (context.checkSelfPermission(Manifest.permission.ACCESS_COARSE_LOCATION) != PackageManager.PERMISSION_GRANTED) return null
        val lm = context.getSystemService(LocationManager::class.java)
        return lm.getProviders(true).mapNotNull { runCatching { lm.getLastKnownLocation(it) }.getOrNull() }.maxByOrNull { it.time }
    }

    /** A slice of the phone's own refresh: the area around where it is (Rust: the last search's middle when unknown,
     *  and the miles set in Settings). */
    fun backupRequest(context: Context): ByteArray {
        val at = here(context)
        return WireOut().u32(SLICE_SECONDS).f64(at?.latitude ?: Double.NaN).f64(at?.longitude ?: Double.NaN).f64(Double.NaN).bytes()
    }

    /** The state to offer first: the home ZIP's state when one is set, else where the phone is (location allowed and
     *  a fix); null otherwise. Off the screen's thread. */
    private fun stateHere(context: Context): String? {
        HomeArea.home(context)?.let { h -> at(h.lat, h.lon)?.let { return it } }
        val fix = here(context) ?: return null
        return at(fix.latitude, fix.longitude)
    }

    /** The state a spot is in (two letters), or null off the map. Off the screen's thread. */
    fun at(lat: Double, lon: Double) = answer(Core.stateAt(WireOut().f64(lat).f64(lon).bytes())).map { it.text() }.getOrNull()?.ifEmpty { null }

    /**
     * A search in [state] with no file for it on the phone: offers that one state to download, and [done] runs on the
     * screen's thread once it's in (or [skip] on "Search anyway", or when the server doesn't have it).
     */
    fun offerFor(activity: Activity, state: String, say: (String) -> Unit, skip: () -> Unit, done: (UpdateOutcome) -> Unit) {
        say("$state isn't on the phone yet. Asking the server…")
        Ui.work.execute {
            val r = readUpdate(Core.update(updateRequest(false)))
            activity.runOnUiThread {
                val o = r.getOrNull()
                val it = o?.offered?.firstOrNull { it.state == state }
                if (o == null || !o.reached || it == null) {
                    say(if (o != null && o.reached) "The server has no file for $state yet." else "$state isn't on the phone, and the server can't be reached: ${o?.note ?: r.exceptionOrNull()?.message ?: ""}")
                    return@runOnUiThread
                }
                AlertDialog.Builder(activity).setTitle("Download $state?")
                    .setMessage(String.format(Locale.US, "That spot is in %s, which isn't on the phone yet. %.1f MB, data from %s.", state, it.bytes / 1e6, Ui.date(it.builtAt)))
                    .setPositiveButton("Download") { _, _ -> add(activity, state, say, done) }
                    .setNegativeButton("Search anyway") { _, _ -> skip() }
                    .setOnCancelListener { say("") }
                    .show()
            }
        }
    }

    /**
     * Offers the server's states not on the phone, the one the phone is in first, and adds the one picked. [say] gets
     * what to show while it asks and after; [done] runs on the screen's thread once a state is added.
     */
    fun offerStates(activity: Activity, say: (String) -> Unit, done: (UpdateOutcome) -> Unit = {}) {
        say("Asking the server which states it has…")
        Ui.work.execute {
            val r = readUpdate(Core.update(updateRequest(false)))
            val have = readStates(Core.states()).getOrDefault(emptyList()).map { it.state }.toSet()
            val here = stateHere(activity)
            activity.runOnUiThread {
                r.onFailure { say(it.message ?: "") }.onSuccess { o ->
                    if (!o.reached) return@onSuccess say(o.note)
                    val choices = o.offered.filter { it.state !in have }.sortedBy { if (it.state == here) 0 else 1 }
                    if (choices.isEmpty()) return@onSuccess say("Every state the server has is on the phone already.")
                    say("")
                    // Home's state on the server: offer just that one; the full list only on "Another state".
                    val mine = choices.firstOrNull { it.state == here }
                    if (mine != null) {
                        AlertDialog.Builder(activity).setTitle("Download ${mine.state}?")
                            .setMessage(String.format(Locale.US, "%s is your home state. %.1f MB, data from %s.", mine.state, mine.bytes / 1e6, Ui.date(mine.builtAt)))
                            .setPositiveButton("Download") { _, _ -> add(activity, mine.state, say, done) }
                            .setNeutralButton("Another state") { _, _ -> pick(activity, choices, here, say, done) }
                            .setNegativeButton("Not now", null).show()
                        return@onSuccess
                    }
                    pick(activity, choices, here, say, done)
                }
            }
        }
    }

    private fun pick(activity: Activity, choices: List<Offered>, here: String?, say: (String) -> Unit, done: (UpdateOutcome) -> Unit) {
        val labels = choices.map {
            String.format(Locale.US, "%s%s (%.1f MB, data from %s)", it.state, if (it.state == here) ", home" else "", it.bytes / 1e6, Ui.date(it.builtAt))
        }
        AlertDialog.Builder(activity).setTitle("Download a state")
            .setItems(labels.toTypedArray()) { _, i -> add(activity, choices[i].state, say, done) }
            .setNegativeButton("Cancel", null).show()
    }

    private fun add(activity: Activity, state: String, say: (String) -> Unit, done: (UpdateOutcome) -> Unit) {
        say("Downloading $state…")
        Ui.work.execute {
            val r = readUpdate(Core.update(updateRequest(true, listOf(state))))
            activity.runOnUiThread {
                r.onFailure { say(it.message ?: "") }.onSuccess { o ->
                    val s = o.results.firstOrNull { it.state == state }
                    say(if (s != null && s.to > 0 && s.to != s.from) "$state downloaded (update #${s.to})." else o.note.ifEmpty { s?.how ?: "" })
                    done(o)
                }
            }
        }
    }

    /** Tells the phone about alerts an update raised in the background; a tap opens the Saved screen. */
    fun notifyAlerts(context: Context, count: Int) {
        if (count <= 0) return
        if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(ALERTS, "Price alerts", NotificationManager.IMPORTANCE_DEFAULT))
        val open = PendingIntent.getActivity(context, 0, Intent(context, SavedActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE)
        nm.notify(
            ALERTS_ID,
            Notification.Builder(context, ALERTS)
                .setSmallIcon(android.R.drawable.stat_notify_more)
                .setContentTitle("$count new price alert${if (count == 1) "" else "s"}")
                .setContentText("Your saved searches found something after the update.")
                .setContentIntent(open)
                .setAutoCancel(true)
                .build(),
        )
    }

    private const val ALERTS = "alerts"
    private const val ALERTS_ID = 1
}

/** Runs an update in the background (`Core.update`), off the main thread. */
class UpdateJob : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            Updates.open(this)
            CheckIn.send(this)
            AppUpdate.notifyIfNewer(this)
            runCatching { Morning.maybeNotify(this) }
            runCatching { Favorites.check(this) }
            runCatching { CheapestWidget.refresh(this) }
            readUpdate(Core.update(updateRequest(true))).onSuccess {
                Updates.notifyAlerts(this, it.alerts)
                Updates.backupIfStale(this, it)
            }
            PotHoleApp.restIfHidden()
            jobFinished(params, false)
        }.start()
        return true
    }

    /** Rust finishes or fails the download on its own; the next run catches up. */
    override fun onStopJob(params: JobParameters): Boolean = false
}

/**
 * The phone's own refresh from the sources (`Core.backup`), one slice a run; a slice that leaves work schedules the
 * next. Rust keeps its place between them.
 */
class BackupJob : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            Updates.open(this)
            val more = readBackup(Core.backup(Updates.backupRequest(this))).map { it.second }.getOrDefault(false)
            // The next slice first, under the other id, then this one ends.
            if (more) Updates.scheduleBackup(this, params.jobId)
            PotHoleApp.restIfHidden()
            jobFinished(params, false)
        }.start()
        return true
    }

    /** Android ended the slice early: Rust keeps its place, so the next slice goes on. */
    override fun onStopJob(params: JobParameters): Boolean = true
}
