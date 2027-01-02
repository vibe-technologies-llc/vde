package org.vde.phone.model

import java.util.Locale
import kotlin.math.roundToInt

data class TransferMetrics(
    val percent: Int,
    val speedBytesPerSec: Long,
    val remainingSeconds: Long?,
)

object Formatters {
    private const val NBSP = '\u00A0'

    fun formatBytes(bytes: Long): String {
        val safe = bytes.coerceAtLeast(0L)

        if (safe < 1000L) {
            return "$safe${NBSP}B"
        }

        val units = arrayOf("KB", "MB", "GB", "TB")
        var value = safe.toDouble()
        var unitIndex = -1

        while (value >= 1000.0 && unitIndex < units.lastIndex) {
            value /= 1000.0
            unitIndex += 1
        }

        val formatted =
            if (value >= 10.0 || value == value.toLong().toDouble()) {
                String.format(Locale.US, "%.0f", value)
            } else {
                String.format(Locale.US, "%.1f", value)
            }

        return "$formatted${NBSP}${units[unitIndex]}"
    }

    fun formatSpeed(bytesPerSec: Long): String = "${formatBytes(bytesPerSec)}/s"

    fun formatDuration(seconds: Long): String {
        val safe = seconds.coerceAtLeast(1L)

        if (safe < 60L) {
            return "${safe}${NBSP}s"
        }

        val minutes = safe / 60L
        val remSeconds = safe % 60L

        if (minutes < 60L) {
            return if (remSeconds == 0L) {
                "${minutes}${NBSP}min"
            } else {
                "${minutes}${NBSP}min ${remSeconds}${NBSP}s"
            }
        }

        val hours = minutes / 60L
        val remMinutes = minutes % 60L

        return if (remMinutes == 0L) {
            "${hours}${NBSP}h"
        } else {
            "${hours}${NBSP}h ${remMinutes}${NBSP}min"
        }
    }

    fun computeTransferMetrics(
        transferredBytes: Long,
        totalBytes: Long,
        elapsedMs: Long,
    ): TransferMetrics {
        val safeTransferred = transferredBytes.coerceAtLeast(0L)
        val safeTotal = totalBytes.coerceAtLeast(0L)
        val percent =
            if (safeTotal == 0L) {
                0
            } else {
                ((safeTransferred.toDouble() / safeTotal.toDouble()) * 100.0)
                    .roundToInt()
                    .coerceIn(0, 100)
            }

        val speed =
            if (elapsedMs > 200L && safeTransferred > 0L) {
                (safeTransferred * 1000L) / elapsedMs
            } else {
                0L
            }

        val remaining =
            if (speed > 0L && safeTotal > safeTransferred) {
                ((safeTotal - safeTransferred) + speed - 1L) / speed
            } else {
                null
            }

        return TransferMetrics(
            percent = percent,
            speedBytesPerSec = speed,
            remainingSeconds = remaining,
        )
    }

    fun parseTypedAddress(raw: String): String? {
        val trimmed = raw.trim()

        if (trimmed.isEmpty() || trimmed.any { it.isWhitespace() }) {
            return null
        }

        if (trimmed.startsWith("[")) {
            val close = trimmed.indexOf(']')

            if (close <= 1) {
                return null
            }

            val host = trimmed.substring(1, close)
            val rest = trimmed.substring(close + 1)

            if (host.isBlank()) {
                return null
            }

            if (rest.isEmpty()) {
                return trimmed
            }

            if (!rest.startsWith(":")) {
                return null
            }

            val port = rest.substring(1).toIntOrNull() ?: return null

            return if (port in 1..65535) trimmed else null
        }

        val colonCount = trimmed.count { it == ':' }

        if (colonCount > 1) {
            return trimmed
        }

        if (colonCount == 1) {
            val idx = trimmed.indexOf(':')
            val host = trimmed.substring(0, idx)
            val port = trimmed.substring(idx + 1).toIntOrNull() ?: return null

            return if (host.isNotBlank() && port in 1..65535) trimmed else null
        }

        return trimmed
    }

    fun isPairingCode(raw: String): Boolean {
        val trimmed = raw.trim()

        return trimmed.startsWith("vde-phone:", ignoreCase = true)
    }
}
