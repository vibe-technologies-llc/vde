package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class OutboxPolicyTest {
    private val oneWeek = OutboxPolicy.RETENTION_MS

    @Test
    fun itemsWaitForAWeekAndExpireAfterSevenDays() {
        val now = 1_000_000_000L
        val fresh = QueuedItem("1", "c1", now - oneWeek + 1_000L, QueuedKind.Link("https://example.org"))
        val expired = QueuedItem("2", "c1", now - oneWeek, QueuedKind.Link("https://old.example"))
        val partition = OutboxPolicy.partitionExpired(listOf(fresh, expired), now)

        assertEquals(listOf(fresh), partition.active)
        assertEquals(listOf(expired), partition.expired)
        assertFalse(OutboxPolicy.isExpired(fresh, now))
        assertTrue(OutboxPolicy.isExpired(expired, now))
    }

    @Test
    fun clipboardReplacesOlderQueuedClipboardForSameComputer() {
        val first = QueuedItem("1", "c1", 10L, QueuedKind.Clipboard("old"))
        val other = QueuedItem("2", "c2", 11L, QueuedKind.Clipboard("keep"))
        val newer = QueuedItem("3", "c1", 12L, QueuedKind.Clipboard("new"))

        val items = OutboxPolicy.enqueue(listOf(first, other), newer)

        assertEquals(listOf(other, newer), items)
    }

    @Test
    fun transferIdAndProgressArePreservedForResumingAndPausing() {
        val file = QueuedFile("film.mp4", "/staged/film.mp4", "video/mp4", 250_000_000L, 100L)
        val item = QueuedItem("q1", "c1", 100L, QueuedKind.Files(listOf(file)))

        val withId = OutboxPolicy.attachTransferId(listOf(item), "q1", "abcd1234")
        val withProgress = OutboxPolicy.recordTransferProgress(withId, "abcd1234", 44)
        val paused = OutboxPolicy.markPaused(withProgress, "abcd1234", 44)

        assertTrue(OutboxPolicy.dueForComputer(paused, "c1", 200L).isEmpty())

        val resumed = OutboxPolicy.markResumed(paused, "q1")
        val found = OutboxPolicy.findByTransferId(resumed, "abcd1234")
        val filesKind = found?.kind as QueuedKind.Files

        assertEquals("abcd1234", filesKind.transferId)
        assertEquals(44, filesKind.lastPercent)
        assertFalse(filesKind.paused)
        assertEquals(1, OutboxPolicy.dueForComputer(resumed, "c1", 200L).size)
    }

    @Test
    fun reorderingFilesOnlyMovesFilesForThatComputer() {
        val link = QueuedItem("l1", "c1", 1L, QueuedKind.Link("https://example.org"))
        val f1 = QueuedItem("f1", "c1", 2L, QueuedKind.Files(listOf(QueuedFile("a.jpg", "/a", null, 10L))))
        val f2 = QueuedItem("f2", "c1", 3L, QueuedKind.Files(listOf(QueuedFile("b.zip", "/b", null, 20L))))

        val reordered = OutboxPolicy.reorderFiles(listOf(link, f1, f2), "c1", 0, 1)

        assertEquals(listOf("l1", "f2", "f1"), reordered.map { it.id })
    }
}
