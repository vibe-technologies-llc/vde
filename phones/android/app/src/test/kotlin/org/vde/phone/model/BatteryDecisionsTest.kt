package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BatteryDecisionsTest {
    @Test
    fun batteryLevelIsClampedAndDeduplicated() {
        val valid = BatteryDecisions.normalize(68, 100, false)

        assertEquals(BatterySnapshot(68, false), valid)
        assertNull(BatteryDecisions.normalize(-1, 100, false))
        assertNull(BatteryDecisions.normalize(50, 0, false))
        assertEquals(BatterySnapshot(100, true), BatteryDecisions.normalize(120, 100, true))

        assertTrue(BatteryDecisions.shouldReport(null, BatterySnapshot(68, false)))
        assertFalse(BatteryDecisions.shouldReport(BatterySnapshot(68, false), BatterySnapshot(68, false)))
        assertTrue(BatteryDecisions.shouldReport(BatterySnapshot(68, false), BatterySnapshot(69, false)))
        assertTrue(BatteryDecisions.shouldReport(BatterySnapshot(68, false), BatterySnapshot(68, true)))
    }
}
