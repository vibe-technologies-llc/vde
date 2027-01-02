package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PresentationRemoteTest {
    @Test
    fun presentationActionsProduceStandardSlideKeys() {
        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_RIGHT, true),
                SteeringOutput.Key(SteeringCodes.KEY_RIGHT, false),
            ),
            PresentationRemote.outputsFor(PresentationAction.NEXT),
        )
        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_LEFT, true),
                SteeringOutput.Key(SteeringCodes.KEY_LEFT, false),
            ),
            PresentationRemote.outputsFor(PresentationAction.PREVIOUS),
        )
        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_B, true),
                SteeringOutput.Key(SteeringCodes.KEY_B, false),
            ),
            PresentationRemote.outputsFor(PresentationAction.BLACK_SCREEN),
        )
        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_LEFTSHIFT, true),
                SteeringOutput.Key(SteeringCodes.KEY_F5, true),
                SteeringOutput.Key(SteeringCodes.KEY_F5, false),
                SteeringOutput.Key(SteeringCodes.KEY_LEFTSHIFT, false),
            ),
            PresentationRemote.outputsFor(PresentationAction.START_FROM_HERE),
        )
        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_ESC, true),
                SteeringOutput.Key(SteeringCodes.KEY_ESC, false),
            ),
            PresentationRemote.outputsFor(PresentationAction.END),
        )
    }

    @Test
    fun volumeKeysAdvanceOnlyWhenEnabledAllowedAndNotRepeating() {
        assertEquals(
            PresentationAction.NEXT,
            PresentationRemote.volumeKeyAction(
                isVolumeDown = true,
                enabled = true,
                canSteer = true,
                repeatCount = 0,
            ),
        )
        assertEquals(
            PresentationAction.PREVIOUS,
            PresentationRemote.volumeKeyAction(
                isVolumeDown = false,
                enabled = true,
                canSteer = true,
                repeatCount = 0,
            ),
        )
        assertNull(
            PresentationRemote.volumeKeyAction(
                isVolumeDown = true,
                enabled = false,
                canSteer = true,
                repeatCount = 0,
            ),
        )
        assertNull(
            PresentationRemote.volumeKeyAction(
                isVolumeDown = true,
                enabled = true,
                canSteer = false,
                repeatCount = 0,
            ),
        )
        assertNull(
            PresentationRemote.volumeKeyAction(
                isVolumeDown = true,
                enabled = true,
                canSteer = true,
                repeatCount = 1,
            ),
        )
    }

    @Test
    fun talkClockTracksElapsedTimeAcrossPauseResumeAndReset() {
        val clock = TalkClock()

        assertFalse(clock.isRunning())
        assertEquals("00:00", PresentationRemote.formatElapsed(clock.elapsedMs(1000L)))

        clock.start(1000L)
        assertTrue(clock.isRunning())
        assertEquals("01:05", PresentationRemote.formatElapsed(clock.elapsedMs(66_000L)))

        clock.pause(66_000L)
        assertFalse(clock.isRunning())
        assertEquals("01:05", PresentationRemote.formatElapsed(clock.elapsedMs(99_000L)))

        clock.start(100_000L)
        assertEquals("1:01:05", PresentationRemote.formatElapsed(clock.elapsedMs(3_700_000L)))

        clock.reset()
        assertFalse(clock.isRunning())
        assertEquals("00:00", PresentationRemote.formatElapsed(clock.elapsedMs(4_000_000L)))
    }
}
