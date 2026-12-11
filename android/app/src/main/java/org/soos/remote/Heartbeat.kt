package org.soos.remote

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
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import java.io.IOException
import java.net.URL
import javax.net.ssl.HttpsURLConnection

/**
 * The opt-in "PC unreachable" heartbeat (GitHub #735, spec §3.2): a persisted job every
 * 15 minutes probes `GET <origin>/api/status` and notifies after two failures in a row, then
 * once when the PC answers again. Any HTTP response means reachable; only no response fails.
 */
class Heartbeat : JobService() {
    override fun onStartJob(params: JobParameters): Boolean {
        Thread {
            try {
                run()
            } catch (_: RuntimeException) {
                // Never crash the app from the job thread; the next run probes again.
            } finally {
                jobFinished(params, false)
            }
        }.start()
        return true
    }

    override fun onStopJob(params: JobParameters) = false

    private fun run() {
        val store = Store(this)
        val origin = OriginPolicy.parse(store.origin.orEmpty())
        if (origin == null || !store.heartbeat) {
            cancel(this)
            return
        }
        val notifications = getSystemService(NotificationManager::class.java)
        val network = getSystemService(ConnectivityManager::class.java)
        val validated = network.getNetworkCapabilities(network.activeNetwork)
            ?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true
        if (!ReachabilityTracker.shouldProbe(notifications.areNotificationsEnabled(), validated)) return
        val tracker = store.tracker
        val notice = tracker.record(ReachabilityTracker.isReachable(probe("$origin/api/status")))
        store.tracker = tracker
        if (notice != null) {
            val open = PendingIntent.getActivity(
                this, 0, Intent(this, Launcher::class.java), PendingIntent.FLAG_IMMUTABLE,
            )
            val notification = Notification.Builder(this, CHANNEL)
                .setSmallIcon(R.drawable.ic_launcher_monochrome)
                .setContentTitle(notice.title)
                .setContentIntent(open)
                .setAutoCancel(true)
                .build()
            notifications.notify(NOTIFICATION_ID, notification)
        }
    }

    /** The status code of one GET, or `null` without a response. The body is never read. */
    private fun probe(url: String): Int? {
        val connection = try {
            URL(url).openConnection() as? HttpsURLConnection
        } catch (e: IOException) {
            null
        } ?: return null
        return try {
            connection.requestMethod = "GET"
            connection.instanceFollowRedirects = false
            connection.useCaches = false
            connection.connectTimeout = TIMEOUT_MS
            connection.readTimeout = TIMEOUT_MS
            connection.responseCode
        } catch (e: IOException) {
            null
        } catch (e: RuntimeException) {
            null
        } finally {
            connection.disconnect()
        }
    }

    companion object {
        private const val JOB_ID = 1
        private const val NOTIFICATION_ID = 1
        private const val CHANNEL = "heartbeat"
        private const val PERIOD_MS = 900_000L
        private const val TIMEOUT_MS = 5_000

        /** Creates the notification channel, then schedules the persisted periodic job. */
        fun schedule(context: Context) {
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL, "PC offline alerts", NotificationManager.IMPORTANCE_DEFAULT),
            )
            val job = JobInfo.Builder(JOB_ID, ComponentName(context, Heartbeat::class.java))
                .setPeriodic(PERIOD_MS)
                .setPersisted(true)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .build()
            context.getSystemService(JobScheduler::class.java).schedule(job)
        }

        fun cancel(context: Context) = context.getSystemService(JobScheduler::class.java).cancel(JOB_ID)
    }
}

/** The two notifications of the heartbeat, with fixed texts only. */
enum class Notice(val title: String) {
    UNREACHABLE("PC unreachable"),
    REACHABLE_AGAIN("PC reachable again"),
}

/**
 * The reachability rule (pure, pinned by `ReachabilityTrackerTest`): two consecutive failures
 * give one [Notice.UNREACHABLE], the next success one [Notice.REACHABLE_AGAIN]. [failures] and
 * [alerted] are the state persisted between runs; a corrupt stored counter is clamped.
 */
class ReachabilityTracker(failures: Int = 0, alerted: Boolean = false) {
    var failures = failures.coerceIn(0, ALERT_AFTER)
        private set
    var alerted = alerted
        private set

    fun record(reachable: Boolean): Notice? {
        if (reachable) {
            val notice = if (alerted) Notice.REACHABLE_AGAIN else null
            reset()
            return notice
        }
        failures = (failures + 1).coerceAtMost(ALERT_AFTER)
        if (failures < ALERT_AFTER || alerted) return null
        alerted = true
        return Notice.UNREACHABLE
    }

    fun reset() {
        failures = 0
        alerted = false
    }

    companion object {
        private const val ALERT_AFTER = 2

        fun isReachable(code: Int?) = code != null && code in 100..599

        fun shouldProbe(notificationsEnabled: Boolean, validatedNetwork: Boolean) =
            notificationsEnabled && validatedNetwork
    }
}
