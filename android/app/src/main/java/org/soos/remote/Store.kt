package org.soos.remote

import android.content.Context
import androidx.core.content.edit

/**
 * Everything the app keeps (GitHub #735): the paired origin, the heartbeat switch and the
 * heartbeat state between two runs, and the owner's last choice for the phone token (GitHub
 * #913; `null` until it is first set). Nothing else.
 */
class Store(context: Context) {
    private val prefs = context.getSharedPreferences("soos", Context.MODE_PRIVATE)

    var origin: String?
        get() = prefs.getString(ORIGIN, null)
        set(value) = prefs.edit { putString(ORIGIN, value) }

    var heartbeat: Boolean
        get() = prefs.getBoolean(HEARTBEAT, false)
        set(value) = prefs.edit { putBoolean(HEARTBEAT, value) }

    var token: Boolean?
        get() = if (prefs.contains(TOKEN)) prefs.getBoolean(TOKEN, false) else null
        set(value) = prefs.edit { if (value == null) remove(TOKEN) else putBoolean(TOKEN, value) }

    var tracker: ReachabilityTracker
        get() = ReachabilityTracker(prefs.getInt(FAILURES, 0), prefs.getBoolean(ALERTED, false))
        set(value) = prefs.edit {
            putInt(FAILURES, value.failures)
            putBoolean(ALERTED, value.alerted)
        }

    private companion object {
        const val ORIGIN = "origin"
        const val HEARTBEAT = "heartbeat"
        const val FAILURES = "failures"
        const val ALERTED = "alerted"
        const val TOKEN = "token"
    }
}
