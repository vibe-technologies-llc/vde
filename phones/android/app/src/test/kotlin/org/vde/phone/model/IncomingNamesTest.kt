package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class IncomingNamesTest {
    @Test
    fun pathTraversalAndControlCharactersNeverLeaveDownloads() {
        assertEquals("passwd", IncomingNames.safeFileName(listOf("..", "..", "etc", "passwd")))
        assertEquals("file", IncomingNames.sanitizeSegment(".."))
        assertEquals("file", IncomingNames.sanitizeSegment("."))
        assertEquals("file", IncomingNames.sanitizeSegment("   "))
        assertEquals("a_b_c.txt", IncomingNames.sanitizeSegment("a/b\\c.txt"))
        assertEquals("bad_name.pdf", IncomingNames.sanitizeSegment("bad\u0000name.pdf"))
        assertFalse(IncomingNames.sanitizeSegment("../evil").contains(".."))
        assertFalse(IncomingNames.sanitizeSegment("a/b").contains("/"))
    }

    @Test
    fun uniqueNameNeverOverwritesExistingFiles() {
        val existing = setOf("timetable.pdf", "timetable (1).pdf", "readme")

        assertEquals("timetable (2).pdf", IncomingNames.uniqueName("timetable.pdf", existing))
        assertEquals("readme (1)", IncomingNames.uniqueName("readme", existing))
        assertEquals("fresh.png", IncomingNames.uniqueName("fresh.png", existing))
    }

    @Test
    fun longFilenamePreservesExtensionWithinByteLimit() {
        val longName = "a".repeat(200) + ".tar.gz"
        val sanitized = IncomingNames.sanitizeSegment(longName)

        assert(sanitized.toByteArray(Charsets.UTF_8).size <= 120)
        assert(sanitized.endsWith(".gz"))
    }
}
