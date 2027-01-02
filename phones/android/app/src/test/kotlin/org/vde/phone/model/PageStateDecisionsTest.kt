package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PageStateDecisionsTest {
    private val studio = ComputerUi(id = "c1", name = "Studio", isNear = true, pairedAtMs = 1_000L)

    @Test
    fun homeModeReflectsEmptyConnectedAndAwayStates() {
        val emptyState = AppUiState(computers = listOf(studio), selectedComputerId = "c1")

        assertEquals(HomeMode.EMPTY, PageStateDecisions.homeMode(emptyState))

        val withClipboard = emptyState.copy(copiedByComputer = mapOf("c1" to "Platform 4, 17:42"))

        assertEquals(HomeMode.CONNECTED, PageStateDecisions.homeMode(withClipboard))

        val awayState = emptyState.copy(computers = listOf(studio.copy(isNear = false)))

        assertEquals(HomeMode.AWAY, PageStateDecisions.homeMode(awayState))
    }

    @Test
    fun setupCardsDisappearOnceGrantedOrAdded() {
        val initial = AppUiState(notificationAccessGranted = false, tileAdded = false)

        assertTrue(PageStateDecisions.shouldShowNotificationSetupCard(initial))
        assertTrue(PageStateDecisions.shouldShowTileSetupCard(initial))

        val configured = initial.copy(notificationAccessGranted = true, tileAdded = true)

        assertFalse(PageStateDecisions.shouldShowNotificationSetupCard(configured))
        assertFalse(PageStateDecisions.shouldShowTileSetupCard(configured))
    }

    @Test
    fun recentlyPairedWindowExpiresAfterTwoMinutes() {
        assertTrue(PageStateDecisions.isRecentlyPaired(studio, 60_000L))
        assertFalse(PageStateDecisions.isRecentlyPaired(studio, 200_000L))
    }
}
