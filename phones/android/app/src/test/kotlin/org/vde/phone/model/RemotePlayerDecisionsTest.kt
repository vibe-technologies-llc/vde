package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RemotePlayerDecisionsTest {
    private fun samplePlayer(
        positionMs: Long? = 60_000L,
        lengthMs: Long? = 240_000L,
        isPlaying: Boolean = true,
    ): RemotePlayerState =
        RemotePlayerState(
            computerId = "desk-1",
            key = "org.mpris.MediaPlayer2.tidepool",
            name = "Tidepool",
            title = "Evening on the Harbour",
            artist = "The Lantern Keepers",
            album = "Harbour Nights",
            isPlaying = isPlaying,
            positionMs = positionMs,
            lengthMs = lengthMs,
            artPictureId = "art-1",
            artBytes = null,
            canPlayPause = true,
            canNext = true,
            canPrevious = true,
            canSeek = true,
        )

    @Test
    fun progressFractionIsBoundedAndHandlesMissingOrZeroLength() {
        assertEquals(0.25f, samplePlayer(60_000L, 240_000L).progressFraction, 0.001f)
        assertEquals(1.0f, samplePlayer(300_000L, 240_000L).progressFraction, 0.001f)
        assertEquals(0.0f, samplePlayer(null, 240_000L).progressFraction, 0.001f)
        assertEquals(0.0f, samplePlayer(60_000L, 0L).progressFraction, 0.001f)
        assertEquals(0.0f, samplePlayer(60_000L, null).progressFraction, 0.001f)
    }

    @Test
    fun homeModeBecomesConnectedWhenComputerHasActivePlayer() {
        val computer =
            ComputerUi(
                id = "desk-1",
                name = "Desk",
                isNear = true,
            )
        val idle =
            AppUiState(
                computers = listOf(computer),
                selectedComputerId = "desk-1",
            )
        val playing =
            idle.copy(
                playerByComputer = mapOf("desk-1" to samplePlayer()),
            )

        assertEquals(HomeMode.EMPTY, PageStateDecisions.homeMode(idle))
        assertEquals(HomeMode.CONNECTED, PageStateDecisions.homeMode(playing))
        assertTrue(playing.playerByComputer["desk-1"]!!.isPlaying)
        assertFalse(samplePlayer(isPlaying = false).isPlaying)
    }
}
