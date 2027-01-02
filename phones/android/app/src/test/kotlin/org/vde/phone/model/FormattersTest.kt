package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FormattersTest {
    @Test
    fun bytesSpeedAndDurationsFormatPlainly() {
        assertEquals("512\u00A0B", Formatters.formatBytes(512L))
        assertEquals("1.2\u00A0MB", Formatters.formatBytes(1_200_000L))
        assertEquals("11\u00A0MB", Formatters.formatBytes(11_000_000L))
        assertEquals("2.3\u00A0GB", Formatters.formatBytes(2_300_000_000L))
        assertEquals("48\u00A0MB/s", Formatters.formatSpeed(48_000_000L))
        assertEquals("19\u00A0s", Formatters.formatDuration(19L))
        assertEquals("2\u00A0min 5\u00A0s", Formatters.formatDuration(125L))
        assertEquals("1\u00A0h 30\u00A0min", Formatters.formatDuration(5400L))
    }

    @Test
    fun transferMetricsComputePercentSpeedAndEta() {
        val metrics = Formatters.computeTransferMetrics(1_400_000_000L, 2_300_000_000L, 29_166L)

        assertEquals(61, metrics.percent)
        assertTrue(metrics.speedBytesPerSec in 47_000_000L..49_000_000L)
        assertEquals(19L, metrics.remainingSeconds)
    }

    @Test
    fun typedAddressValidationAcceptsIpv4Ipv6AndPort() {
        assertEquals("10.0.2.2", Formatters.parseTypedAddress(" 10.0.2.2 "))
        assertEquals("192.168.1.20:23833", Formatters.parseTypedAddress("192.168.1.20:23833"))
        assertEquals("[fe80::1]:23833", Formatters.parseTypedAddress("[fe80::1]:23833"))
        assertNull(Formatters.parseTypedAddress(""))
        assertNull(Formatters.parseTypedAddress("10.0.2.2:99999"))
        assertNull(Formatters.parseTypedAddress("10.0.2.2:abc"))
        assertNull(Formatters.parseTypedAddress("bad host"))
        assertTrue(Formatters.isPairingCode("VDE-PHONE:ABCD"))
        assertFalse(Formatters.isPairingCode("10.0.2.2:23833"))
    }
}
