package org.vde.phone.model

enum class PresentationAction {
    NEXT,
    PREVIOUS,
    BLACK_SCREEN,
    START_FROM_HERE,
    END,
}

object PresentationRemote {
    fun outputsFor(action: PresentationAction): List<SteeringOutput> =
        when (action) {
            PresentationAction.NEXT ->
                listOf(
                    SteeringOutput.Key(SteeringCodes.KEY_RIGHT, true),
                    SteeringOutput.Key(SteeringCodes.KEY_RIGHT, false),
                )

            PresentationAction.PREVIOUS ->
                listOf(
                    SteeringOutput.Key(SteeringCodes.KEY_LEFT, true),
                    SteeringOutput.Key(SteeringCodes.KEY_LEFT, false),
                )

            PresentationAction.BLACK_SCREEN ->
                listOf(
                    SteeringOutput.Key(SteeringCodes.KEY_B, true),
                    SteeringOutput.Key(SteeringCodes.KEY_B, false),
                )

            PresentationAction.START_FROM_HERE ->
                listOf(
                    SteeringOutput.Key(SteeringCodes.KEY_LEFTSHIFT, true),
                    SteeringOutput.Key(SteeringCodes.KEY_F5, true),
                    SteeringOutput.Key(SteeringCodes.KEY_F5, false),
                    SteeringOutput.Key(SteeringCodes.KEY_LEFTSHIFT, false),
                )

            PresentationAction.END ->
                listOf(
                    SteeringOutput.Key(SteeringCodes.KEY_ESC, true),
                    SteeringOutput.Key(SteeringCodes.KEY_ESC, false),
                )
        }

    fun volumeKeyAction(
        isVolumeDown: Boolean,
        enabled: Boolean,
        canSteer: Boolean,
        repeatCount: Int,
    ): PresentationAction? {
        if (!enabled || !canSteer || repeatCount > 0) {
            return null
        }

        return if (isVolumeDown) PresentationAction.NEXT else PresentationAction.PREVIOUS
    }

    fun formatElapsed(elapsedMs: Long): String {
        val totalSeconds = (elapsedMs.coerceAtLeast(0L)) / 1000L
        val hours = totalSeconds / 3600L
        val minutes = (totalSeconds % 3600L) / 60L
        val seconds = totalSeconds % 60L

        return if (hours > 0L) {
            "%d:%02d:%02d".format(hours, minutes, seconds)
        } else {
            "%02d:%02d".format(minutes, seconds)
        }
    }
}

class TalkClock {
    private var accumulatedMs = 0L
    private var startedAtMs: Long? = null

    fun isRunning(): Boolean = startedAtMs != null

    fun start(nowMs: Long) {
        if (startedAtMs == null) {
            startedAtMs = nowMs
        }
    }

    fun pause(nowMs: Long) {
        val start = startedAtMs ?: return

        accumulatedMs += (nowMs - start).coerceAtLeast(0L)
        startedAtMs = null
    }

    fun reset() {
        accumulatedMs = 0L
        startedAtMs = null
    }

    fun elapsedMs(nowMs: Long): Long {
        val start = startedAtMs ?: return accumulatedMs

        return accumulatedMs + (nowMs - start).coerceAtLeast(0L)
    }
}
