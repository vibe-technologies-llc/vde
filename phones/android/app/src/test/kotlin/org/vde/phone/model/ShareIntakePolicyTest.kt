package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShareIntakePolicyTest {
    @Test
    fun rejectsFileSchemeAndOwnAuthoritiesAndAllowsExternalContentUris() {
        assertEquals(
            ShareUriDecision.NonContentScheme,
            ShareIntakePolicy.validateUri("file", "", "org.vde.phone"),
        )
        assertEquals(
            ShareUriDecision.OwnAuthority,
            ShareIntakePolicy.validateUri("content", "org.vde.phone.fileprovider", "org.vde.phone"),
        )
        assertEquals(
            ShareUriDecision.OwnAuthority,
            ShareIntakePolicy.validateUri("content", "0@org.vde.phone.fileprovider", "org.vde.phone"),
        )
        assertEquals(
            ShareUriDecision.OwnAuthority,
            ShareIntakePolicy.validateUri("content", "org.vde.phone", "org.vde.phone"),
        )
        assertEquals(
            ShareUriDecision.MissingAuthority,
            ShareIntakePolicy.validateUri("content", "", "org.vde.phone"),
        )
        assertEquals(
            ShareUriDecision.Allowed,
            ShareIntakePolicy.validateUri("content", "media", "org.vde.phone"),
        )
        assertEquals(
            ShareUriDecision.Allowed,
            ShareIntakePolicy.validateUri("content", "org.example.photos.provider", "org.vde.phone"),
        )
    }

    @Test
    fun detectsPrivateDataDirectoryPathsAndEnforcesCountAndTextBounds() {
        assertTrue(
            ShareIntakePolicy.isPathInsideDirectory(
                "/data/user/0/org.vde.phone/files/tether_state.sealed",
                "/data/user/0/org.vde.phone",
            ),
        )
        assertFalse(
            ShareIntakePolicy.isPathInsideDirectory(
                "/data/user/0/org.vde.phone.other/files/a.txt",
                "/data/user/0/org.vde.phone",
            ),
        )
        assertEquals(ShareBatchError.EMPTY, ShareIntakePolicy.checkFileCount(0))
        assertEquals(
            ShareBatchError.TOO_MANY_FILES,
            ShareIntakePolicy.checkFileCount(ShareIntakePolicy.MAX_SHARED_FILES + 1),
        )
        assertNull(ShareIntakePolicy.checkFileCount(10))
        assertNull(ShareIntakePolicy.checkTextLength("   "))
        assertNull(ShareIntakePolicy.checkTextLength("x".repeat(ShareIntakePolicy.MAX_SHARED_TEXT_CHARS + 1)))
        assertEquals("hello", ShareIntakePolicy.checkTextLength(" hello "))
    }
}
