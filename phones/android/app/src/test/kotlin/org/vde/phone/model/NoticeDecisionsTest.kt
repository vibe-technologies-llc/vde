package org.vde.phone.model

import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class NoticeDecisionsTest {
    @Test
    fun ownOngoingAndSummaryNotificationsAreNotMirrored() {
        assertFalse(
            NoticeDecisions.shouldMirrorLocalNotification(
                packageName = "org.vde.phone",
                ownPackageName = "org.vde.phone",
                isOngoing = false,
                isGroupSummary = false,
                isForegroundService = false,
                isLocalOnly = false,
                isPhoneLookedAt = false,
                isAlreadyMirrored = false,
                title = "Connected",
                text = "Studio",
            ),
        )
        assertFalse(
            NoticeDecisions.shouldMirrorLocalNotification(
                packageName = "org.example.mail",
                ownPackageName = "org.vde.phone",
                isOngoing = true,
                isGroupSummary = false,
                isForegroundService = false,
                isLocalOnly = false,
                isPhoneLookedAt = false,
                isAlreadyMirrored = false,
                title = "Syncing",
                text = "Mail",
            ),
        )
        assertFalse(
            NoticeDecisions.shouldMirrorLocalNotification(
                packageName = "org.example.mail",
                ownPackageName = "org.vde.phone",
                isOngoing = false,
                isGroupSummary = true,
                isForegroundService = false,
                isLocalOnly = false,
                isPhoneLookedAt = false,
                isAlreadyMirrored = false,
                title = "2 messages",
                text = "",
            ),
        )
        assertTrue(
            NoticeDecisions.shouldMirrorLocalNotification(
                packageName = "org.example.mail",
                ownPackageName = "org.vde.phone",
                isOngoing = false,
                isGroupSummary = false,
                isForegroundService = false,
                isLocalOnly = false,
                isPhoneLookedAt = false,
                isAlreadyMirrored = false,
                title = "Ada",
                text = "See you at eight?",
            ),
        )
    }

    @Test
    fun newNotificationsHoldBackWhileLookedAtButUpdatesAndFreshReannouncementsPass() {
        assertFalse(
            NoticeDecisions.shouldMirrorLocalNotification(
                packageName = "org.example.mail",
                ownPackageName = "org.vde.phone",
                isOngoing = false,
                isGroupSummary = false,
                isForegroundService = false,
                isLocalOnly = false,
                isPhoneLookedAt = true,
                isAlreadyMirrored = false,
                title = "Ada",
                text = "See you at eight?",
            ),
        )
        assertTrue(
            NoticeDecisions.shouldMirrorLocalNotification(
                packageName = "org.example.mail",
                ownPackageName = "org.vde.phone",
                isOngoing = false,
                isGroupSummary = false,
                isForegroundService = false,
                isLocalOnly = false,
                isPhoneLookedAt = true,
                isAlreadyMirrored = true,
                title = "Ada",
                text = "Updated message",
            ),
        )
        assertTrue(
            NoticeDecisions.shouldMirrorLocalNotification(
                packageName = "org.example.mail",
                ownPackageName = "org.vde.phone",
                isOngoing = false,
                isGroupSummary = false,
                isForegroundService = false,
                isLocalOnly = false,
                isPhoneLookedAt = false,
                isAlreadyMirrored = false,
                title = "Ada",
                text = "See you at eight?",
            ),
        )
    }

    @Test
    fun remoteNotificationIdsStayInDedicatedRangeAndDistinguishKeys() {
        val a = NoticeDecisions.remoteNotificationId("c1", "mail-1")
        val b = NoticeDecisions.remoteNotificationId("c1", "mail-2")

        assertTrue(a in 30_000..59_999)
        assertTrue(b in 30_000..59_999)
        assertNotEquals(a, b)
    }
}
