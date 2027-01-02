package org.vde.phone.model

data class BatterySnapshot(
    val percent: Int,
    val isCharging: Boolean,
)

object BatteryDecisions {
    fun normalize(level: Int, scale: Int, statusChargingOrFull: Boolean): BatterySnapshot? {
        if (level < 0 || scale <= 0) {
            return null
        }

        val percent = ((level * 100) / scale).coerceIn(0, 100)

        return BatterySnapshot(percent = percent, isCharging = statusChargingOrFull)
    }

    fun shouldReport(previous: BatterySnapshot?, current: BatterySnapshot): Boolean =
        previous == null || previous != current
}
