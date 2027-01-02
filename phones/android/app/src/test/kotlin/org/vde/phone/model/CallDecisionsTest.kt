package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CallDecisionsTest {
    @Test
    fun recognizesAllCallAudioModesAndIgnoresNormal() {
        assertFalse(CallDecisions.isCallMode(CallDecisions.MODE_NORMAL))
        assertTrue(CallDecisions.isCallMode(CallDecisions.MODE_RINGTONE))
        assertTrue(CallDecisions.isCallMode(CallDecisions.MODE_IN_CALL))
        assertTrue(CallDecisions.isCallMode(CallDecisions.MODE_IN_COMMUNICATION))
        assertTrue(CallDecisions.isCallMode(CallDecisions.MODE_CALL_SCREENING))
    }

    @Test
    fun requiresApi31ForCallDetection() {
        assertFalse(CallDecisions.supportsCallDetection(29))
        assertFalse(CallDecisions.supportsCallDetection(30))
        assertTrue(CallDecisions.supportsCallDetection(31))
        assertTrue(CallDecisions.supportsCallDetection(35))
    }

    @Test
    fun trackerEmitsOnlyOnCallStateTransitionsAndClearsWhenDisabledMidCall() {
        val tracker = CallStateTracker()

        assertNull(tracker.onModeChanged(CallDecisions.MODE_NORMAL, enabledInApp = true))
        assertEquals(true, tracker.onModeChanged(CallDecisions.MODE_RINGTONE, enabledInApp = true))
        assertNull(tracker.onModeChanged(CallDecisions.MODE_IN_CALL, enabledInApp = true))
        assertEquals(false, tracker.onModeChanged(CallDecisions.MODE_NORMAL, enabledInApp = true))
        assertNull(tracker.onModeChanged(CallDecisions.MODE_NORMAL, enabledInApp = true))

        assertEquals(true, tracker.onModeChanged(CallDecisions.MODE_IN_COMMUNICATION, enabledInApp = true))
        assertEquals(false, tracker.onEnabledChanged(enabledInApp = false))
        assertNull(tracker.onModeChanged(CallDecisions.MODE_IN_CALL, enabledInApp = false))
        assertEquals(true, tracker.onEnabledChanged(enabledInApp = true))
    }

    @Test
    fun sendsOnlyWhenSupportedEnabledNearAndAllowed() {
        assertTrue(
            CallDecisions.shouldSendToComputer(
                sdkInt = 31,
                enabledInApp = true,
                isNear = true,
                computerAllowsPauseForCalls = true,
            ),
        )
        assertFalse(
            CallDecisions.shouldSendToComputer(
                sdkInt = 30,
                enabledInApp = true,
                isNear = true,
                computerAllowsPauseForCalls = true,
            ),
        )
        assertFalse(
            CallDecisions.shouldSendToComputer(
                sdkInt = 31,
                enabledInApp = false,
                isNear = true,
                computerAllowsPauseForCalls = true,
            ),
        )
        assertFalse(
            CallDecisions.shouldSendToComputer(
                sdkInt = 31,
                enabledInApp = true,
                isNear = false,
                computerAllowsPauseForCalls = true,
            ),
        )
        assertFalse(
            CallDecisions.shouldSendToComputer(
                sdkInt = 31,
                enabledInApp = true,
                isNear = true,
                computerAllowsPauseForCalls = false,
            ),
        )
    }
}
