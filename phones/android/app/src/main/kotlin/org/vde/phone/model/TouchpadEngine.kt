package org.vde.phone.model

import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

data class TouchPoint(
    val id: Int,
    val xMm: Double,
    val yMm: Double,
    val majorMm: Double = 0.0,
    val toolIsPalm: Boolean = false,
)

data class TouchpadConfig(
    val surfaceWidthMm: Double = 70.0,
    val surfaceHeightMm: Double = 110.0,
    val speed: Double = 0.0,
    val naturalScroll: Boolean = true,
    val edgeGuardMm: Double = 6.0,
    val palmMajorMm: Double = 22.0,
)

object TouchpadSpeedCurve {
    const val PIXELS_PER_MM: Double = 11.7
    private const val BASE: Double = 0.9
    private const val CREEPS_BELOW: Double = 7.0
    private const val USUAL_THRESHOLD: Double = 130.0
    private const val SLOPE: Double = 0.0025
    private const val MAX_FACTOR: Double = 2.5

    fun factor(speed: Double, mmPerSec: Double): Double {
        val clampedSpeed = if (speed.isFinite()) speed.coerceIn(-1.0, 1.0) else 0.0
        val whole = 2.0.pow(clampedSpeed)
        val threshold = USUAL_THRESHOLD * (1.0 - clampedSpeed * 0.3)
        val velocity = if (mmPerSec.isFinite()) mmPerSec.coerceAtLeast(0.0) else 0.0
        val baseFactor =
            when {
                velocity < CREEPS_BELOW -> min(0.1 * velocity + 0.3, BASE)
                velocity < threshold -> BASE
                else -> min(BASE + SLOPE * (velocity - threshold), MAX_FACTOR)
            }

        return baseFactor * whole
    }
}

private class HasteTracker {
    private val samples = ArrayDeque<Pair<Long, Double>>()

    fun after(distanceMm: Double, atMs: Long): Double {
        while (samples.isNotEmpty() && atMs - samples.first().first > WINDOW_MS) {
            samples.removeFirst()
        }

        samples.addLast(atMs to distanceMm)

        var covered = 0.0

        for ((_, dist) in samples) {
            covered += dist
        }

        val spanMs =
            if (samples.size == 1) {
                USUAL_STEP_MS
            } else {
                (atMs - samples.first().first).coerceAtLeast(1L)
            }

        return covered / (spanMs / 1000.0)
    }

    fun clear() {
        samples.clear()
    }

    companion object {
        private const val WINDOW_MS = 40L
        private const val USUAL_STEP_MS = 8L
    }
}

private class ScrollVelocityTracker {
    private val samples = ArrayDeque<Triple<Long, Double, Double>>()

    fun add(atMs: Long, dxPx: Double, dyPx: Double) {
        while (samples.isNotEmpty() && atMs - samples.first().first > WINDOW_MS) {
            samples.removeFirst()
        }

        samples.addLast(Triple(atMs, dxPx, dyPx))
    }

    fun velocityPxPerSec(nowMs: Long): Pair<Double, Double> {
        while (samples.isNotEmpty() && nowMs - samples.first().first > WINDOW_MS) {
            samples.removeFirst()
        }

        if (samples.size < 2) {
            return 0.0 to 0.0
        }

        val spanMs = (samples.last().first - samples.first().first).coerceAtLeast(8L)
        var sumX = 0.0
        var sumY = 0.0

        for (i in 1 until samples.size) {
            sumX += samples[i].second
            sumY += samples[i].third
        }

        val spanSec = spanMs / 1000.0

        return (sumX / spanSec) to (sumY / spanSec)
    }

    fun clear() {
        samples.clear()
    }

    companion object {
        private const val WINDOW_MS = 70L
    }
}

class TouchpadEngine(private var config: TouchpadConfig = TouchpadConfig()) {
    private data class TrackedFinger(
        val id: Int,
        var xMm: Double,
        var yMm: Double,
        var prevXMm: Double,
        var prevYMm: Double,
        var beganXMm: Double,
        var beganYMm: Double,
        var ignored: Boolean,
    )

    private enum class Mode {
        IDLE,
        UNDECIDED,
        MOVING,
        SCROLLING,
        SCROLL_LIFTING,
        SWIPING,
        SWIPE_DONE,
    }

    private enum class TapDrag {
        NONE,
        HOLD_PENDING,
        DRAGGING,
    }

    private val fingers = LinkedHashMap<Int, TrackedFinger>()
    private val haste = HasteTracker()
    private val scrollVelocity = ScrollVelocityTracker()

    private var mode = Mode.IDLE
    private var tapDrag = TapDrag.NONE
    private var tapHoldUntilMs = 0L
    private var gestureStartMs = 0L
    private var maxFingers = 0
    private var hasMoved = false
    private var swipeOriginXMm = 0.0
    private var swipeOriginYMm = 0.0
    private var lastDragKeepaliveMs = 0L

    private var scrollLiftUntilMs = 0L
    private var scrollLiftVxPx = 0.0
    private var scrollLiftVyPx = 0.0

    private var remMoveX = 0.0
    private var remMoveY = 0.0
    private var remScrollX = 0.0
    private var remScrollY = 0.0

    private var coasting = false
    private var coastVxPx = 0.0
    private var coastVyPx = 0.0
    private var coastLastMs = 0L

    fun updateConfig(newConfig: TouchpadConfig) {
        config = newConfig
    }

    fun isCoasting(): Boolean = coasting

    fun hasPendingTimer(): Boolean =
        coasting ||
            tapDrag == TapDrag.HOLD_PENDING ||
            tapDrag == TapDrag.DRAGGING ||
            mode == Mode.SCROLL_LIFTING

    fun onFrame(timeMs: Long, points: List<TouchPoint>): List<SteeringOutput> {
        val out = mutableListOf<SteeringOutput>()
        val seenIds = HashSet<Int>(points.size)

        for (point in points) {
            seenIds.add(point.id)

            val existing = fingers[point.id]

            if (existing == null) {
                val atEdge =
                    point.xMm < config.edgeGuardMm ||
                        point.xMm > config.surfaceWidthMm - config.edgeGuardMm
                val isPalm = point.toolIsPalm || point.majorMm >= config.palmMajorMm

                fingers[point.id] =
                    TrackedFinger(
                        id = point.id,
                        xMm = point.xMm,
                        yMm = point.yMm,
                        prevXMm = point.xMm,
                        prevYMm = point.yMm,
                        beganXMm = point.xMm,
                        beganYMm = point.yMm,
                        ignored = atEdge || isPalm,
                    )
            } else {
                existing.prevXMm = existing.xMm
                existing.prevYMm = existing.yMm
                existing.xMm = point.xMm
                existing.yMm = point.yMm
                if (point.toolIsPalm || point.majorMm >= config.palmMajorMm) {
                    existing.ignored = true
                }
            }
        }

        val iterator = fingers.entries.iterator()

        while (iterator.hasNext()) {
            val entry = iterator.next()

            if (!seenIds.contains(entry.key)) {
                iterator.remove()
            }
        }

        val active = fingers.values.filter { !it.ignored }
        val count = active.size

        if (count == 0) {
            if (mode != Mode.IDLE) {
                onAllLifted(timeMs, out)
            }
            return out
        }

        if (coasting) {
            stopCoasting(out)
        }

        if (mode == Mode.IDLE) {
            mode = Mode.UNDECIDED
            gestureStartMs = timeMs
            maxFingers = count
            hasMoved = false
            haste.clear()
            scrollVelocity.clear()
            remMoveX = 0.0
            remMoveY = 0.0
            remScrollX = 0.0
            remScrollY = 0.0

            if (tapDrag == TapDrag.HOLD_PENDING) {
                if (timeMs <= tapHoldUntilMs && count == 1) {
                    tapDrag = TapDrag.DRAGGING
                    lastDragKeepaliveMs = timeMs
                } else {
                    tapDrag = TapDrag.NONE
                    out.add(SteeringOutput.Button(SteeringCodes.BTN_LEFT, false))
                }
            }
        }

        if (mode == Mode.SWIPE_DONE) {
            return out
        }

        if (mode == Mode.SCROLL_LIFTING) {
            when {
                count == 2 -> {
                    mode = Mode.SCROLLING
                    scrollLiftVxPx = 0.0
                    scrollLiftVyPx = 0.0
                }

                count >= 3 -> {
                    out.add(SteeringOutput.Scroll(0, 0, isOver = true))
                    scrollVelocity.clear()
                    mode = Mode.UNDECIDED
                    resetBegan(active)
                }

                else -> {
                    val remaining = active[0]
                    val movedMm = hypot(remaining.xMm - remaining.beganXMm, remaining.yMm - remaining.beganYMm)

                    if (timeMs >= scrollLiftUntilMs || movedMm >= SCROLL_LIFT_BREAK_MM) {
                        out.add(SteeringOutput.Scroll(0, 0, isOver = true))
                        scrollVelocity.clear()
                        mode = Mode.UNDECIDED
                        resetBegan(active)
                    } else {
                        return out
                    }
                }
            }
        }

        if (mode == Mode.SCROLLING && count == 1) {
            val (vx, vy) = scrollVelocity.velocityPxPerSec(timeMs)

            scrollLiftVxPx = vx
            scrollLiftVyPx = vy
            scrollLiftUntilMs = timeMs + SCROLL_LIFT_GRACE_MS
            mode = Mode.SCROLL_LIFTING
            resetBegan(active)
            return out
        }

        val activeModeFingers =
            when (mode) {
                Mode.IDLE, Mode.UNDECIDED, Mode.SCROLL_LIFTING, Mode.SWIPE_DONE -> 0
                Mode.MOVING -> 1
                Mode.SCROLLING -> 2
                Mode.SWIPING -> 3
            }

        if (count != activeModeFingers && mode != Mode.UNDECIDED) {
            val fingerAdded = count > activeModeFingers
            val earlyChange = timeMs - gestureStartMs < LATE_FINGER_WINDOW_MS

            if (fingerAdded || mode != Mode.MOVING || earlyChange) {
                val maxDisp = maxDisplacementFromBegan(active)

                leaveCurrentMode(timeMs, startCoast = false, out = out)
                mode = Mode.UNDECIDED
                haste.clear()
                scrollVelocity.clear()
                if (fingerAdded && earlyChange && maxDisp < TAP_SLOP_MM) {
                    hasMoved = false
                }
                resetBegan(active)
            }
        }

        if (count > maxFingers) {
            maxFingers = count
        }

        if (mode == Mode.UNDECIDED) {
            decideMode(active)
        }

        applyMode(active, timeMs, out)

        return out
    }

    fun onTick(timeMs: Long): List<SteeringOutput> {
        val out = mutableListOf<SteeringOutput>()

        if (tapDrag == TapDrag.HOLD_PENDING && timeMs >= tapHoldUntilMs) {
            tapDrag = TapDrag.NONE
            out.add(SteeringOutput.Button(SteeringCodes.BTN_LEFT, false))
        }

        if (tapDrag == TapDrag.DRAGGING && timeMs - lastDragKeepaliveMs >= DRAG_KEEPALIVE_MS) {
            lastDragKeepaliveMs = timeMs
            out.add(SteeringOutput.Move(0, 0))
        }

        if (mode == Mode.SCROLL_LIFTING && timeMs >= scrollLiftUntilMs) {
            out.add(SteeringOutput.Scroll(0, 0, isOver = true))
            scrollVelocity.clear()
            mode = Mode.UNDECIDED
            resetBegan(fingers.values.filter { !it.ignored })
        }

        if (coasting) {
            val dtSec = ((timeMs - coastLastMs).coerceAtLeast(1L)) / 1000.0

            coastLastMs = timeMs

            val decay = exp(-COAST_FRICTION * dtSec)
            val integral = (1.0 - decay) / COAST_FRICTION
            val dxPx = coastVxPx * integral
            val dyPx = coastVyPx * integral

            coastVxPx *= decay
            coastVyPx *= decay

            val fixedX = accumulateFixed(dxPx * SteeringCodes.FIXED_SCALE, isScroll = true, isX = true)
            val fixedY = accumulateFixed(dyPx * SteeringCodes.FIXED_SCALE, isScroll = true, isX = false)

            if (fixedX != 0 || fixedY != 0) {
                out.add(SteeringOutput.Scroll(fixedX, fixedY, isOver = false))
            }

            if (hypot(coastVxPx, coastVyPx) < STOP_FLING_SPEED_PX) {
                stopCoasting(out)
            }
        }

        return out
    }

    fun onCancel(timeMs: Long): List<SteeringOutput> {
        val out = mutableListOf<SteeringOutput>()

        fingers.clear()
        leaveCurrentMode(timeMs, startCoast = false, out = out)

        if (coasting) {
            stopCoasting(out)
        }

        if (tapDrag != TapDrag.NONE) {
            tapDrag = TapDrag.NONE
            out.add(SteeringOutput.Button(SteeringCodes.BTN_LEFT, false))
        }

        mode = Mode.IDLE
        maxFingers = 0
        hasMoved = false
        haste.clear()
        scrollVelocity.clear()
        return out
    }

    fun releaseAll(): List<SteeringOutput> = onCancel(0L)

    private fun resetBegan(active: List<TrackedFinger>) {
        for (finger in active) {
            finger.beganXMm = finger.xMm
            finger.beganYMm = finger.yMm
        }
    }

    private fun maxDisplacementFromBegan(active: List<TrackedFinger>): Double {
        var farthest = 0.0

        for (finger in active) {
            val dist = hypot(finger.xMm - finger.beganXMm, finger.yMm - finger.beganYMm)

            if (dist > farthest) {
                farthest = dist
            }
        }

        return farthest
    }

    private fun decideMode(active: List<TrackedFinger>) {
        val farthest = maxDisplacementFromBegan(active)

        when {
            active.size == 1 -> {
                if (farthest >= MOVE_SLOP_MM) {
                    mode = Mode.MOVING
                    hasMoved = true
                }
            }

            active.size == 2 -> {
                if (farthest >= SCROLL_SLOP_MM) {
                    mode = Mode.SCROLLING
                    hasMoved = true
                    scrollVelocity.clear()
                }
            }

            active.size >= 3 -> {
                if (farthest >= SWIPE_START_MM) {
                    mode = Mode.SWIPING
                    hasMoved = true
                    swipeOriginXMm = active.map { it.beganXMm }.average()
                    swipeOriginYMm = active.map { it.beganYMm }.average()
                }
            }
        }
    }

    private fun applyMode(
        active: List<TrackedFinger>,
        timeMs: Long,
        out: MutableList<SteeringOutput>,
    ) {
        when (mode) {
            Mode.IDLE, Mode.UNDECIDED, Mode.SCROLL_LIFTING, Mode.SWIPE_DONE -> Unit

            Mode.MOVING -> {
                var bestDx = 0.0
                var bestDy = 0.0
                var bestLen = 0.0

                for (finger in active) {
                    val dx = finger.xMm - finger.prevXMm
                    val dy = finger.yMm - finger.prevYMm
                    val len = hypot(dx, dy)

                    if (len > bestLen) {
                        bestDx = dx
                        bestDy = dy
                        bestLen = len
                    }
                }

                if (bestLen > 0.0) {
                    val velocityMmPerSec = haste.after(bestLen, timeMs)
                    val scale =
                        TouchpadSpeedCurve.factor(config.speed, velocityMmPerSec) *
                            TouchpadSpeedCurve.PIXELS_PER_MM *
                            SteeringCodes.FIXED_SCALE
                    val fixedX = accumulateFixed(bestDx * scale, isScroll = false, isX = true)
                    val fixedY = accumulateFixed(bestDy * scale, isScroll = false, isX = false)

                    if (fixedX != 0 || fixedY != 0) {
                        out.add(SteeringOutput.Move(fixedX, fixedY))
                        if (tapDrag == TapDrag.DRAGGING) {
                            lastDragKeepaliveMs = timeMs
                        }
                    }
                }
            }

            Mode.SCROLLING -> {
                val meanDxMm = active.map { it.xMm - it.prevXMm }.average()
                val meanDyMm = active.map { it.yMm - it.prevYMm }.average()

                if (meanDxMm != 0.0 || meanDyMm != 0.0) {
                    val sign = if (config.naturalScroll) -1.0 else 1.0
                    val dxPx = sign * meanDxMm * TouchpadSpeedCurve.PIXELS_PER_MM
                    val dyPx = sign * meanDyMm * TouchpadSpeedCurve.PIXELS_PER_MM

                    scrollVelocity.add(timeMs, dxPx, dyPx)

                    val fixedX =
                        accumulateFixed(dxPx * SteeringCodes.FIXED_SCALE, isScroll = true, isX = true)
                    val fixedY =
                        accumulateFixed(dyPx * SteeringCodes.FIXED_SCALE, isScroll = true, isX = false)

                    if (fixedX != 0 || fixedY != 0) {
                        out.add(SteeringOutput.Scroll(fixedX, fixedY, isOver = false))
                    }
                }
            }

            Mode.SWIPING -> {
                if (active.size < 3) {
                    return
                }

                val totalDx = active.map { it.xMm }.average() - swipeOriginXMm
                val totalDy = active.map { it.yMm }.average() - swipeOriginYMm

                if (abs(totalDx) >= SWIPE_TRIGGER_MM && abs(totalDx) >= abs(totalDy)) {
                    mode = Mode.SWIPE_DONE
                    if (totalDx < 0.0) {
                        emitChord(
                            out,
                            SteeringCodes.KEY_LEFTCTRL,
                            SteeringCodes.KEY_LEFTMETA,
                            SteeringCodes.KEY_RIGHT,
                        )
                    } else {
                        emitChord(
                            out,
                            SteeringCodes.KEY_LEFTCTRL,
                            SteeringCodes.KEY_LEFTMETA,
                            SteeringCodes.KEY_LEFT,
                        )
                    }
                } else if (totalDy <= -SWIPE_TRIGGER_MM && abs(totalDy) > abs(totalDx)) {
                    mode = Mode.SWIPE_DONE
                    emitChord(
                        out,
                        SteeringCodes.KEY_LEFTMETA,
                        SteeringCodes.KEY_TAB,
                    )
                }
            }
        }
    }

    private fun onAllLifted(timeMs: Long, out: MutableList<SteeringOutput>) {
        val wasShort = timeMs - gestureStartMs <= MAX_TAP_MS
        val wasTap = wasShort && !hasMoved && mode != Mode.SWIPE_DONE && mode != Mode.SCROLL_LIFTING
        val tappedFingers = maxFingers

        leaveCurrentMode(timeMs, startCoast = true, out = out)
        mode = Mode.IDLE
        maxFingers = 0
        hasMoved = false

        if (tapDrag == TapDrag.DRAGGING) {
            tapDrag = TapDrag.NONE
            out.add(SteeringOutput.Button(SteeringCodes.BTN_LEFT, false))
            if (wasTap && tappedFingers == 1) {
                out.add(SteeringOutput.Button(SteeringCodes.BTN_LEFT, true))
                out.add(SteeringOutput.Button(SteeringCodes.BTN_LEFT, false))
            }
            return
        }

        if (!wasTap) {
            return
        }

        when (tappedFingers) {
            1 -> {
                out.add(SteeringOutput.Button(SteeringCodes.BTN_LEFT, true))
                tapDrag = TapDrag.HOLD_PENDING
                tapHoldUntilMs = timeMs + TAP_DRAG_WINDOW_MS
            }

            2 -> {
                out.add(SteeringOutput.Button(SteeringCodes.BTN_RIGHT, true))
                out.add(SteeringOutput.Button(SteeringCodes.BTN_RIGHT, false))
            }

            3 -> {
                out.add(SteeringOutput.Button(SteeringCodes.BTN_MIDDLE, true))
                out.add(SteeringOutput.Button(SteeringCodes.BTN_MIDDLE, false))
            }
        }
    }

    private fun leaveCurrentMode(
        timeMs: Long,
        startCoast: Boolean,
        out: MutableList<SteeringOutput>,
    ) {
        when (mode) {
            Mode.SCROLLING -> {
                if (startCoast) {
                    val (vx, vy) = scrollVelocity.velocityPxPerSec(timeMs)

                    if (startCoastingIfFast(timeMs, vx, vy)) {
                        return
                    }
                }

                scrollVelocity.clear()
                out.add(SteeringOutput.Scroll(0, 0, isOver = true))
            }

            Mode.SCROLL_LIFTING -> {
                val vx = scrollLiftVxPx
                val vy = scrollLiftVyPx

                scrollLiftVxPx = 0.0
                scrollLiftVyPx = 0.0

                if (startCoast && timeMs <= scrollLiftUntilMs && startCoastingIfFast(timeMs, vx, vy)) {
                    return
                }

                scrollVelocity.clear()
                out.add(SteeringOutput.Scroll(0, 0, isOver = true))
            }

            else -> Unit
        }
    }

    private fun startCoastingIfFast(timeMs: Long, vx: Double, vy: Double): Boolean {
        if (hypot(vx, vy) < MIN_FLING_SPEED_PX) {
            return false
        }

        coasting = true
        coastVxPx = vx.coerceIn(-MAX_FLING_SPEED_PX, MAX_FLING_SPEED_PX)
        coastVyPx = vy.coerceIn(-MAX_FLING_SPEED_PX, MAX_FLING_SPEED_PX)
        coastLastMs = timeMs
        scrollVelocity.clear()
        return true
    }

    private fun stopCoasting(out: MutableList<SteeringOutput>) {
        coasting = false
        coastVxPx = 0.0
        coastVyPx = 0.0
        remScrollX = 0.0
        remScrollY = 0.0
        out.add(SteeringOutput.Scroll(0, 0, isOver = true))
    }

    private fun accumulateFixed(deltaFixed: Double, isScroll: Boolean, isX: Boolean): Int {
        val total =
            when {
                !isScroll && isX -> remMoveX + deltaFixed
                !isScroll && !isX -> remMoveY + deltaFixed
                isScroll && isX -> remScrollX + deltaFixed
                else -> remScrollY + deltaFixed
            }
        val rounded = total.roundToInt()
        val remainder = total - rounded

        when {
            !isScroll && isX -> remMoveX = remainder
            !isScroll && !isX -> remMoveY = remainder
            isScroll && isX -> remScrollX = remainder
            else -> remScrollY = remainder
        }

        return rounded
    }

    private fun emitChord(out: MutableList<SteeringOutput>, vararg keys: Int) {
        for (key in keys) {
            out.add(SteeringOutput.Key(key, true))
        }

        for (i in keys.indices.reversed()) {
            out.add(SteeringOutput.Key(keys[i], false))
        }
    }

    companion object {
        private const val MOVE_SLOP_MM = 0.8
        private const val TAP_SLOP_MM = 2.5
        private const val SCROLL_SLOP_MM = 1.2
        private const val SWIPE_START_MM = 1.5
        private const val SWIPE_TRIGGER_MM = 12.0
        private const val SCROLL_LIFT_BREAK_MM = 4.0
        private const val MAX_TAP_MS = 220L
        private const val TAP_DRAG_WINDOW_MS = 180L
        private const val LATE_FINGER_WINDOW_MS = 80L
        private const val SCROLL_LIFT_GRACE_MS = 90L
        private const val DRAG_KEEPALIVE_MS = 1000L
        private const val MIN_FLING_SPEED_PX = 40.0
        private const val MAX_FLING_SPEED_PX = 4000.0
        private const val STOP_FLING_SPEED_PX = 12.0
        private const val COAST_FRICTION = 4.5
    }
}
