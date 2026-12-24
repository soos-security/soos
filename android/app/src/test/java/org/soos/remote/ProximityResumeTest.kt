package org.soos.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The pure parts of the tap unlock findings of the first real-hardware run (GitHub #913, spec
 * AI/architect_spec_tap_unlock_hardware_findings.md §3, matrix THF5, THF6 and THF8). No Android
 * framework.
 *
 * - `TokenResume.wanted`: the token resumes after an app update or a reboot only when the owner
 *   left it on and nothing it needs is missing.
 * - `TapLabel.sent`: the short confirmation after a sent answer.
 */
class ProximityResumeTest {
    private val boot = "android.intent.action.BOOT_COMPLETED"
    private val updated = "android.intent.action.MY_PACKAGE_REPLACED"

    @Test
    fun bothBroadcastsResumeWhenTheOwnerLeftItOnAndEverythingIsThere() {
        assertTrue(TokenResume.wanted(boot, true, granted = true, bluetooth = true, screenLock = true))
        assertTrue(TokenResume.wanted(updated, true, granted = true, bluetooth = true, screenLock = true))
        assertEquals(setOf(boot, updated), TokenResume.ACTIONS)
    }

    @Test
    fun eachMissingConditionAloneKeepsItOff() {
        for (action in listOf(boot, updated)) {
            assertFalse(TokenResume.wanted(action, false, granted = true, bluetooth = true, screenLock = true))
            assertFalse(TokenResume.wanted(action, null, granted = true, bluetooth = true, screenLock = true))
            assertFalse(TokenResume.wanted(action, true, granted = false, bluetooth = true, screenLock = true))
            assertFalse(TokenResume.wanted(action, true, granted = true, bluetooth = false, screenLock = true))
            assertFalse(TokenResume.wanted(action, true, granted = true, bluetooth = true, screenLock = false))
        }
    }

    @Test
    fun noOtherBroadcastEverResumesIt() {
        for (action in listOf(
            null,
            "",
            "android.intent.action.LOCKED_BOOT_COMPLETED",
            "android.intent.action.PACKAGE_REPLACED",
            "android.intent.action.MAIN",
            "android.intent.action.boot_completed",
            "org.soos.remote.proximity.START",
        )) {
            assertFalse(action, TokenResume.wanted(action, true, granted = true, bluetooth = true, screenLock = true))
        }
    }

    @Test
    fun aFirstInstallWithoutAStoredChoiceNeverResumes() {
        assertFalse(TokenResume.wanted(updated, null, granted = true, bluetooth = true, screenLock = true))
        assertFalse(TokenResume.wanted(boot, null, granted = true, bluetooth = true, screenLock = true))
    }

    @Test
    fun theConfirmationNamesThePcOrAFallback() {
        assertEquals("Unlock sent to mypc.", TapLabel.sent("https://mypc.tail1234.ts.net"))
        assertEquals("Unlock sent to your PC.", TapLabel.sent(null))
        assertEquals("Unlock sent to your PC.", TapLabel.sent("https://-bad.example"))
    }
}
