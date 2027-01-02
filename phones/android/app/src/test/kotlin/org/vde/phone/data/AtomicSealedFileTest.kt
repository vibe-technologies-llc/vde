package org.vde.phone.data

import java.io.File
import java.io.IOException
import java.nio.file.Files
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class AtomicSealedFileTest {
    @Test
    fun failedRenameKeepsPreviousSealedFileIntactAndCleansUpTempFile() {
        val dir = Files.createTempDirectory("vde-atomic-test").toFile()

        try {
            val target = File(dir, "tether_state.sealed")
            val goodWriter = AtomicSealedFile(target)
            val original = byteArrayOf(1, 12, 3, 4, 5, 6)

            goodWriter.writeBytesAtomically(original)
            assertArrayEquals(original, goodWriter.readBytesOrNull())

            val failingWriter = AtomicSealedFile(target) { _, _ -> false }

            try {
                failingWriter.writeBytesAtomically(byteArrayOf(9, 9, 9))
                fail("expected IOException when atomic rename fails")
            } catch (_: IOException) {
            }

            assertArrayEquals(original, goodWriter.readBytesOrNull())
            assertFalse(File(dir, "tether_state.sealed.tmp").exists())
            assertTrue(goodWriter.existsNonEmpty())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun aFileSetAsideIsKeptBesideWhatIsWrittenNext() {
        val dir = Files.createTempDirectory("vde-aside-test").toFile()

        try {
            val target = File(dir, "tether_state.sealed")
            val sealed = AtomicSealedFile(target)
            val spoilt = byteArrayOf(1, 2, 3)
            val fresh = byteArrayOf(4, 5, 6)

            sealed.writeBytesAtomically(spoilt)
            sealed.setAside()

            assertFalse(sealed.existsNonEmpty())

            sealed.writeBytesAtomically(fresh)

            assertArrayEquals(fresh, sealed.readBytesOrNull())
            assertArrayEquals(spoilt, File(dir, "tether_state.sealed.unreadable").readBytes())
        } finally {
            dir.deleteRecursively()
        }
    }
}
