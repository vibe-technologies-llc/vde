package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ExternalPairGateTest {
    private fun encodeTestCode(name: String?, port: Int, ipv4: ByteArray?): String {
        val out = mutableListOf<Byte>()

        fun putVarint(v: Long) {
            var n = v

            while (true) {
                val low = (n and 0x7FL).toInt()

                n = n ushr 7
                if (n == 0L) {
                    out.add(low.toByte())
                    return
                }
                out.add((low or 0x80).toByte())
            }
        }

        fun putBytes(field: Int, data: ByteArray) {
            putVarint((field.toLong() shl 1) or 1L)
            putVarint(data.size.toLong())
            data.forEach { out.add(it) }
        }

        fun putNumber(field: Int, value: Long) {
            putVarint(field.toLong() shl 1)
            putVarint(value)
        }

        putBytes(1, ByteArray(32) { 0x11 })
        putBytes(2, ByteArray(16) { 0x22 })
        putNumber(3, port.toLong())
        if (ipv4 != null) {
            putBytes(4, ipv4)
        }
        if (name != null) {
            putBytes(5, name.toByteArray(Charsets.UTF_8))
        }

        val alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"
        val raw = out.toByteArray()
        val sb = StringBuilder("VDE-PHONE:")
        var i = 0

        while (i < raw.size) {
            val chunk = raw.copyOfRange(i, minOf(i + 5, raw.size))
            var bits = 0L

            for (b in chunk) {
                bits = (bits shl 8) or (b.toInt() and 0xFF).toLong()
            }

            val totalBits = chunk.size * 8
            val letters = (totalBits + 4) / 5
            val shiftPad = letters * 5 - totalBits
            val padded = bits shl shiftPad

            for (p in 0 until letters) {
                val idx = ((padded ushr (5 * (letters - 1 - p))) and 31L).toInt()

                sb.append(alphabet[idx])
            }
            i += 5
        }

        return sb.toString()
    }

    @Test
    fun parsesComputerNamePortAndAddressesWithoutNetwork() {
        val code = encodeTestCode("Studio", 23833, byteArrayOf(192.toByte(), 168.toByte(), 1, 20))
        val parsed = PairingCodeParser.parse(code)

        assertNotNull(parsed)
        assertEquals("Studio", parsed!!.computerName)
        assertEquals(23833, parsed.port)
        assertEquals(listOf("192.168.1.20:23833"), parsed.addresses)
        assertNull(PairingCodeParser.parse("https://example.org"))
        assertNull(PairingCodeParser.parse("vde-phone:NOTVALID1"))
    }

    @Test
    fun aNameFromAStrangerLosesWhatCannotBeSeenAndIsBounded() {
        val hidden = encodeTestCode("St\u202Eud\u200Bio\n\u2066", 23833, null)
        val onlyHidden = encodeTestCode("\u202E\u200B", 23833, null)
        val long = encodeTestCode("a".repeat(100), 23833, null)

        assertEquals("Studio", PairingCodeParser.parse(hidden)!!.computerName)
        assertNull(PairingCodeParser.parse(onlyHidden)!!.computerName)
        assertEquals("a".repeat(64), PairingCodeParser.parse(long)!!.computerName)
    }

    @Test
    fun pendingQuestionIsNotReplacedByAnotherLinkAndBlocksEarlyAndObscuredTaps() {
        val firstCode = encodeTestCode("Studio", 23833, byteArrayOf(10, 0, 2, 2))
        val attackerCode = encodeTestCode("Stranger", 23833, byteArrayOf(10, 0, 2, 9))
        val pending = ExternalPairGate.offer(null, firstCode, 1_000L)

        assertNotNull(pending)
        assertEquals("Studio", pending!!.preview.computerName)

        val afterSecond = ExternalPairGate.offer(pending, attackerCode, 1_100L)

        assertEquals(pending, afterSecond)
        assertFalse(ExternalPairGate.isPairEnabled(pending, 1_499L))
        assertNull(ExternalPairGate.accept(pending, 1_499L))
        assertTrue(ExternalPairGate.isPairEnabled(pending, 1_500L))
        assertEquals(firstCode, ExternalPairGate.accept(pending, 1_500L))
        assertTrue(ExternalPairGate.isTouchObscured(0x1, 0x1, 0x2))
        assertTrue(ExternalPairGate.isTouchObscured(0x2, 0x1, 0x2))
        assertFalse(ExternalPairGate.isTouchObscured(0x0, 0x1, 0x2))
    }
}
