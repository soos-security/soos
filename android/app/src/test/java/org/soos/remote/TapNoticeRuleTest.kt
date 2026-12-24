package org.soos.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The one steady "Unlock <PC>?" notification (GitHub #913, owner's real-phone test: the always-on
 * display flashed on every re-post; spec AI/architect_spec_tap_unlock_hardware_findings.md §3.6,
 * matrix THF10). Pure: `TapNoticeRule` against a simulated clock. No Android framework.
 */
class TapNoticeRuleTest {
    private val pc = Any()
    private val other = Any()

    /** The PC's cadence: a challenge every 2 s, each live 5 s; checks as the service does them. */
    private class Run(val rule: TapNoticeRule = TapNoticeRule()) {
        val steps = mutableListOf<TapNoticeStep>()
        var liveUntil = 0L
        var source: Any? = null

        fun challenge(from: Any, now: Long) {
            source = from
            liveUntil = now + 5_000
            check(now)
        }

        fun check(now: Long) {
            val live = if (now < liveUntil) source else null
            steps += rule.at(live, if (live != null) liveUntil else now, now)
        }

        fun count(step: TapNoticeStep) = steps.count { it == step }
    }

    @Test
    fun challengesEveryTwoSecondsForAMinutePostOnceAndNeverCancel() {
        val run = Run()
        var now = 0L
        while (now < 60_000) {
            run.challenge(pc, now)
            run.check(now + 1_000)
            now += 2_000
        }
        assertEquals(1, run.count(TapNoticeStep.POST))
        assertEquals(0, run.count(TapNoticeStep.CANCEL))
        assertEquals(TapNoticeStep.POST, run.steps.first())
    }

    @Test
    fun nineSecondsWithoutALiveChallengeCancelOnceThenANewChallengePostsOnce() {
        val run = Run()
        var now = 0L
        while (now < 60_000) {
            run.challenge(pc, now)
            now += 2_000
        }
        val lastExpiry = run.liveUntil
        // Checks every 500 ms through 9 s with no live challenge.
        var t = lastExpiry
        while (t <= lastExpiry + 9_000) {
            run.check(t)
            t += 500
        }
        assertEquals(1, run.count(TapNoticeStep.POST))
        assertEquals(1, run.count(TapNoticeStep.CANCEL))
        assertEquals(TapNoticeStep.NONE, run.steps.last())
        run.challenge(pc, t + 1_000)
        assertEquals(2, run.count(TapNoticeStep.POST))
        assertEquals(TapNoticeStep.POST, run.steps.last())
    }

    @Test
    fun theGracePeriodKeepsTheNotificationAfterTheLastChallengeExpires() {
        val rule = TapNoticeRule()
        assertEquals(TapNoticeStep.POST, rule.at(pc, 5_000, 0))
        assertEquals(TapNoticeStep.KEEP, rule.at(null, 5_000, 5_000))
        assertEquals(TapNoticeStep.KEEP, rule.at(null, 12_999, 12_999))
        assertEquals(TapNoticeStep.CANCEL, rule.at(null, 13_000, 13_000))
        assertEquals(TapNoticeStep.NONE, rule.at(null, 14_000, 14_000))
        assertEquals(8_000L, TapNoticeRule.GRACE_MS)
    }

    @Test
    fun anotherCentralReplacesTheNotification() {
        val rule = TapNoticeRule()
        assertEquals(TapNoticeStep.POST, rule.at(pc, 5_000, 0))
        assertEquals(TapNoticeStep.KEEP, rule.at(pc, 7_000, 2_000))
        assertEquals(TapNoticeStep.POST, rule.at(other, 9_000, 4_000))
        assertEquals(TapNoticeStep.KEEP, rule.at(other, 11_000, 6_000))
    }

    @Test
    fun clearCancelsOnceAndALaterChallengePostsAgain() {
        val rule = TapNoticeRule()
        assertEquals(TapNoticeStep.NONE, rule.clear())
        assertEquals(TapNoticeStep.POST, rule.at(pc, 5_000, 0))
        assertEquals(TapNoticeStep.CANCEL, rule.clear())
        assertEquals(TapNoticeStep.NONE, rule.clear())
        assertEquals(TapNoticeStep.NONE, rule.at(null, 6_000, 6_000))
        assertEquals(TapNoticeStep.POST, rule.at(pc, 9_000, 4_000))
    }

    @Test
    fun theNextCheckIsTheExpiryWhileLiveThenTheEndOfTheGrace() {
        val rule = TapNoticeRule()
        rule.at(pc, 5_000, 1_000)
        assertEquals(4_000L, rule.delay(1_000))
        rule.at(null, 5_000, 5_000)
        assertEquals(8_000L, rule.delay(5_000))
        assertEquals(1_000L, rule.delay(12_000))
        assertTrue(rule.delay(20_000) >= 1)
    }
}
