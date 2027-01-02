package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkSafetyTest {
    @Test
    fun onlyHttpAndHttpsWebLinksAreAllowedToOpen() {
        assertEquals("https://harbor-museum.example/tickets", LinkSafety.parseOpenableWebLink("  https://harbor-museum.example/tickets  "))
        assertEquals("http://192.168.1.20:8080/page", LinkSafety.parseOpenableWebLink("http://192.168.1.20:8080/page"))
        assertNull(LinkSafety.parseOpenableWebLink("javascript:alert(1)"))
        assertNull(LinkSafety.parseOpenableWebLink("file:///etc/passwd"))
        assertNull(LinkSafety.parseOpenableWebLink("content://contacts/people"))
        assertNull(LinkSafety.parseOpenableWebLink("intent://scan/#Intent;end"))
        assertNull(LinkSafety.parseOpenableWebLink("tel:+123456789"))
        assertNull(LinkSafety.parseOpenableWebLink("https://"))
        assertNull(LinkSafety.parseOpenableWebLink("https://example.org/a b"))
        assertFalse(LinkSafety.looksLikeWebLink("plain text without scheme"))
        assertTrue(LinkSafety.looksLikeWebLink("https://example.org"))
    }

    @Test
    fun displayHostAndPathStripsSchemeAndTrailingSlash() {
        assertEquals("harbor-museum.example/tickets", LinkSafety.displayHostAndPath("https://harbor-museum.example/tickets/"))
        assertEquals("example.org", LinkSafety.displayHostAndPath("http://example.org/"))
    }
}
