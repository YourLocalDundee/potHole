package com.pothole.app

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context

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
class UpdateInfo(val url: String, val minime: String, val lastCheck: Long, val lastOk: Long, val note: String, val every: Long, val next: Long)

fun readUpdateInfo(bytes: ByteArray): Result<UpdateInfo> = answer(bytes).map { r ->
    UpdateInfo(r.text(), r.text(), r.i64(), r.i64(), r.text(), r.i64(), r.i64())
}

fun updateInfo(): Result<UpdateInfo> = readUpdateInfo(Core.profile(WireOut().u8(21).bytes()))

/** What the running update is doing, or "" when none runs. */
fun updateProgress(): String = answer(Core.updateProgress()).map { it.text() }.getOrDefault("")

/** The state updates' job: every [UpdateInfo.every] with a network, kept across restarts. */
object Updates {
    private const val JOB = 12

    /** Schedules the job once (a job already scheduled keeps its timing). */
    fun schedule(context: Context, every: Long) {
        val js = context.getSystemService(JobScheduler::class.java)
        if (js.getPendingJob(JOB) != null) return
        js.schedule(
            JobInfo.Builder(JOB, ComponentName(context, UpdateJob::class.java))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setPeriodic(every)
                .setPersisted(true)
                .build(),
        )
    }

    /** Rust's state files, opened if the app hasn't (the job can start with no screen open). */
    fun open(context: Context) {
        if (answer(Core.states()).isFailure) Core.open(context.filesDir.path)
    }
}

/** Runs an update in the background (`Core.update`), off the main thread. */
class UpdateJob : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            Updates.open(this)
            Core.update(updateRequest(true))
            jobFinished(params, false)
        }.start()
        return true
    }

    /** Rust finishes or fails the download on its own; the next run catches up. */
    override fun onStopJob(params: JobParameters): Boolean = false
}
