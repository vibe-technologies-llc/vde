package org.vde.phone.service

import java.io.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class PatientStartTest {
    @Test
    fun aBriefFailureIsTriedAgain() {
        val slept = mutableListOf<Long>()
        var tries = 0

        val started =
            startPatiently(listOf(10L, 20L), { it is IOException }, slept::add) {
                tries += 1
                if (tries < 3) throw IOException("busy")
                "started"
            }

        assertEquals("started", started)
        assertEquals(listOf(10L, 20L), slept)
    }

    @Test
    fun aLastingFailureIsToldAfterTheLastTry() {
        var tries = 0

        assertThrows(IOException::class.java) {
            startPatiently(listOf(10L, 20L), { it is IOException }, {}) {
                tries += 1
                throw IOException("gone")
            }
        }

        assertEquals(3, tries)
    }

    @Test
    fun whatAnotherTryCannotMendIsToldAtOnce() {
        var tries = 0

        assertThrows(IllegalStateException::class.java) {
            startPatiently(listOf(10L, 20L), { it is IOException }, {}) {
                tries += 1
                throw IllegalStateException("spoilt")
            }
        }

        assertEquals(1, tries)
    }
}
