package org.soos.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The reachability rule of the heartbeat (GitHub #735, spec AI/architect_spec_android_twa.md
 * §3.2 `Heartbeat.kt`, matrix ATW4). Pure: no Android framework.
 *
 * - `ReachabilityTracker.isReachable(code)`: any HTTP response (status 100..599, including
 *   `403 login_required` over Funnel and a `502` from `tailscale serve`) is reachable; `null`
 *   (TLS or connect failure, timeout) or an invalid status (`-1`) is a failure.
 * - `ReachabilityTracker.shouldProbe(notificationsEnabled, validatedNetwork)`: the job skips
 *   without notifications or without a validated network (a skip is not a failure).
 * - `ReachabilityTracker(failures, alerted).record(reachable)`: two consecutive failures give one
 *   `Notice.UNREACHABLE`; the next success gives `Notice.REACHABLE_AGAIN`; nothing else notifies.
 *   `failures` and `alerted` are the state the job persists between runs.
 */
class ReachabilityTrackerTest {
    @Test
    fun anyHttpResponseIsReachable() {
        for (code in listOf(100, 200, 204, 301, 302, 401, 403, 404, 421, 429, 500, 502, 503, 504, 599)) {
            assertTrue("HTTP $code", ReachabilityTracker.isReachable(code))
        }
    }

    @Test
    fun noResponseIsAFailure() {
        for (code in listOf(null, -1, 0, 99, 600, 1000)) {
            assertFalse("code $code", ReachabilityTracker.isReachable(code))
        }
    }

    @Test
    fun probesOnlyWithNotificationsAndAValidatedNetwork() {
        assertTrue(ReachabilityTracker.shouldProbe(notificationsEnabled = true, validatedNetwork = true))
        assertFalse(ReachabilityTracker.shouldProbe(notificationsEnabled = false, validatedNetwork = true))
        assertFalse(ReachabilityTracker.shouldProbe(notificationsEnabled = true, validatedNetwork = false))
        assertFalse(ReachabilityTracker.shouldProbe(notificationsEnabled = false, validatedNetwork = false))
    }

    @Test
    fun twoConsecutiveFailuresNotifyOnce() {
        val tracker = ReachabilityTracker()
        assertNull(tracker.record(false))
        assertEquals(1, tracker.failures)
        assertFalse(tracker.alerted)
        assertEquals(Notice.UNREACHABLE, tracker.record(false))
        assertTrue(tracker.alerted)
        // Further failures never repeat the notification.
        repeat(5) { assertNull(tracker.record(false)) }
        assertTrue(tracker.alerted)
    }

    @Test
    fun theNextSuccessAfterTheAlertSaysReachableAgain() {
        val tracker = ReachabilityTracker()
        tracker.record(false)
        tracker.record(false)
        assertEquals(Notice.REACHABLE_AGAIN, tracker.record(true))
        assertEquals(0, tracker.failures)
        assertFalse(tracker.alerted)
        // Only once.
        assertNull(tracker.record(true))
        // A new outage alerts again.
        assertNull(tracker.record(false))
        assertEquals(Notice.UNREACHABLE, tracker.record(false))
    }

    @Test
    fun aSingleFailureBetweenSuccessesNeverNotifies() {
        val tracker = ReachabilityTracker()
        for (reachable in listOf(true, false, true, false, true, false, true)) {
            assertNull("reachable=$reachable", tracker.record(reachable))
        }
        assertEquals(0, tracker.failures)
        assertFalse(tracker.alerted)
    }

    @Test
    fun restoresThePersistedState() {
        // One failure stored by the previous run: the next failure alerts.
        assertEquals(Notice.UNREACHABLE, ReachabilityTracker(failures = 1, alerted = false).record(false))
        // An alert stored by the previous run: a failure stays silent, a success recovers.
        assertNull(ReachabilityTracker(failures = 2, alerted = true).record(false))
        assertEquals(Notice.REACHABLE_AGAIN, ReachabilityTracker(failures = 2, alerted = true).record(true))
        // A success without an alert is silent.
        assertNull(ReachabilityTracker(failures = 1, alerted = false).record(true))
    }

    @Test
    fun aCorruptStoredCounterIsClamped() {
        val negative = ReachabilityTracker(failures = -5, alerted = false)
        assertNull(negative.record(false))
        assertEquals(Notice.UNREACHABLE, negative.record(false))
        val huge = ReachabilityTracker(failures = Int.MAX_VALUE, alerted = true)
        assertNull(huge.record(false))
        assertTrue(huge.failures in 0..2)
    }

    /** Auditor C5: a (re-)pairing starts from a fresh state, also in the middle of an outage. */
    @Test
    fun resetStartsFresh() {
        val tracker = ReachabilityTracker(failures = 2, alerted = true)
        tracker.reset()
        assertEquals(0, tracker.failures)
        assertFalse(tracker.alerted)
        // No "reachable again" for an outage of the previous pairing, and a new outage needs
        // two fresh failures.
        assertNull(tracker.record(true))
        assertNull(tracker.record(false))
        assertEquals(Notice.UNREACHABLE, tracker.record(false))
        tracker.reset()
        assertNull(tracker.record(false))
    }

    @Test
    fun theNoticesHaveFixedTexts() {
        assertEquals("PC unreachable", Notice.UNREACHABLE.title)
        assertEquals("PC reachable again", Notice.REACHABLE_AGAIN.title)
        assertEquals(2, Notice.values().size)
    }
}
