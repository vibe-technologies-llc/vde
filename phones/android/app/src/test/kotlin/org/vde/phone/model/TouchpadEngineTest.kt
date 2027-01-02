package org.vde.phone.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TouchpadEngineTest {
    private data class Frame(
        val timeMs: Long,
        val points: List<TouchPoint>,
    )

    private fun runTable(
        engine: TouchpadEngine,
        frames: List<Frame>,
    ): List<SteeringOutput> {
        val out = mutableListOf<SteeringOutput>()

        for (frame in frames) {
            out.addAll(engine.onFrame(frame.timeMs, frame.points))
        }

        return out
    }

    @Test
    fun oneTwoAndThreeFingerTapsWithStaggeredLandingAndLiftoffProduceLeftRightMiddleClicks() {
        val oneEngine = TouchpadEngine()
        val oneOut =
            runTable(
                oneEngine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 30.0, 40.0))),
                    Frame(70L, emptyList()),
                ),
            ).toMutableList()

        oneOut.addAll(oneEngine.onTick(260L))

        assertEquals(
            listOf(
                SteeringOutput.Button(SteeringCodes.BTN_LEFT, true),
                SteeringOutput.Button(SteeringCodes.BTN_LEFT, false),
            ),
            oneOut,
        )

        val twoEngine = TouchpadEngine()
        val twoOut =
            runTable(
                twoEngine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 25.0, 40.0))),
                    Frame(14L, listOf(TouchPoint(0, 25.2, 40.0), TouchPoint(1, 40.0, 40.0))),
                    Frame(58L, listOf(TouchPoint(0, 25.2, 40.1))),
                    Frame(74L, emptyList()),
                ),
            )

        assertEquals(
            listOf(
                SteeringOutput.Button(SteeringCodes.BTN_RIGHT, true),
                SteeringOutput.Button(SteeringCodes.BTN_RIGHT, false),
            ),
            twoOut,
        )

        val threeEngine = TouchpadEngine()
        val threeOut =
            runTable(
                threeEngine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 20.0, 40.0))),
                    Frame(12L, listOf(TouchPoint(0, 20.1, 40.0), TouchPoint(1, 35.0, 40.0))),
                    Frame(
                        26L,
                        listOf(
                            TouchPoint(0, 20.1, 40.1),
                            TouchPoint(1, 35.0, 40.1),
                            TouchPoint(2, 50.0, 40.0),
                        ),
                    ),
                    Frame(68L, listOf(TouchPoint(0, 20.1, 40.1), TouchPoint(1, 35.0, 40.1))),
                    Frame(82L, listOf(TouchPoint(0, 20.1, 40.1))),
                    Frame(96L, emptyList()),
                ),
            )

        assertEquals(
            listOf(
                SteeringOutput.Button(SteeringCodes.BTN_MIDDLE, true),
                SteeringOutput.Button(SteeringCodes.BTN_MIDDLE, false),
            ),
            threeOut,
        )
    }

    @Test
    fun tapAndHoldThenMoveDragsWithLeftButtonAndReleasesOnLift() {
        val engine = TouchpadEngine()
        val out =
            runTable(
                engine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 30.0, 40.0))),
                    Frame(50L, emptyList()),
                    Frame(130L, listOf(TouchPoint(1, 30.0, 40.0))),
                    Frame(146L, listOf(TouchPoint(1, 33.0, 41.0))),
                    Frame(162L, listOf(TouchPoint(1, 38.0, 43.0))),
                    Frame(200L, emptyList()),
                ),
            )

        val firstPress = out.indexOf(SteeringOutput.Button(SteeringCodes.BTN_LEFT, true))
        val firstRelease = out.indexOf(SteeringOutput.Button(SteeringCodes.BTN_LEFT, false))
        val moves = out.filterIsInstance<SteeringOutput.Move>()

        assertTrue(firstPress >= 0)
        assertTrue(firstRelease > firstPress)
        assertTrue(moves.isNotEmpty())
        assertTrue(moves.all { it.rightFixed > 0 && it.downFixed > 0 })

        val moveIndices = out.indices.filter { out[it] is SteeringOutput.Move }

        assertTrue(moveIndices.all { it in (firstPress + 1) until firstRelease })
    }

    @Test
    fun twoFingerScrollCoastsWhenFingersLiftOneAfterAnotherWithoutPointerJump() {
        val engine = TouchpadEngine(TouchpadConfig(naturalScroll = true))
        val dragOut =
            runTable(
                engine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 25.0, 60.0))),
                    Frame(12L, listOf(TouchPoint(0, 25.0, 59.5), TouchPoint(1, 40.0, 60.0))),
                    Frame(28L, listOf(TouchPoint(0, 27.5, 55.0), TouchPoint(1, 42.5, 55.5))),
                    Frame(44L, listOf(TouchPoint(0, 30.5, 49.0), TouchPoint(1, 45.5, 49.5))),
                    Frame(60L, listOf(TouchPoint(0, 33.5, 43.0), TouchPoint(1, 48.5, 43.5))),
                    Frame(72L, listOf(TouchPoint(0, 34.0, 42.4))),
                    Frame(88L, emptyList()),
                ),
            )

        assertTrue(dragOut.filterIsInstance<SteeringOutput.Move>().isEmpty())

        val directScrolls = dragOut.filterIsInstance<SteeringOutput.Scroll>()

        assertTrue(directScrolls.isNotEmpty())
        assertTrue(directScrolls.any { it.rightFixed < 0 && it.downFixed > 0 && !it.isOver })
        assertFalse(directScrolls.any { it.isOver })
        assertTrue(engine.isCoasting())

        val coastOut = mutableListOf<SteeringOutput>()
        var t = 104L

        while (engine.isCoasting() && t < 3000L) {
            coastOut.addAll(engine.onTick(t))
            t += 16L
        }

        val coastScrolls = coastOut.filterIsInstance<SteeringOutput.Scroll>()

        assertFalse(engine.isCoasting())
        assertTrue(coastScrolls.count { !it.isOver } >= 3)
        assertEquals(SteeringOutput.Scroll(0, 0, isOver = true), coastScrolls.last())

        val engine2 = TouchpadEngine(TouchpadConfig(naturalScroll = true))

        runTable(
            engine2,
            listOf(
                Frame(0L, listOf(TouchPoint(0, 25.0, 60.0))),
                Frame(10L, listOf(TouchPoint(0, 25.0, 60.0), TouchPoint(1, 40.0, 60.0))),
                Frame(26L, listOf(TouchPoint(0, 25.0, 52.0), TouchPoint(1, 40.0, 52.0))),
                Frame(42L, listOf(TouchPoint(0, 25.0, 44.0), TouchPoint(1, 40.0, 44.0))),
                Frame(54L, listOf(TouchPoint(0, 25.0, 43.6))),
                Frame(68L, emptyList()),
            ),
        )
        assertTrue(engine2.isCoasting())

        val stopOut = engine2.onFrame(84L, listOf(TouchPoint(5, 35.0, 50.0)))

        assertFalse(engine2.isCoasting())
        assertTrue(stopOut.contains(SteeringOutput.Scroll(0, 0, isOver = true)))
    }

    @Test
    fun fingersStartingAtLeftOrRightEdgeMakeNoJumpOrClick() {
        val engine = TouchpadEngine(TouchpadConfig(surfaceWidthMm = 70.0, edgeGuardMm = 6.0))
        val out =
            runTable(
                engine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 2.0, 50.0))),
                    Frame(16L, listOf(TouchPoint(0, 12.0, 50.0))),
                    Frame(32L, listOf(TouchPoint(0, 26.0, 50.0))),
                    Frame(48L, emptyList()),
                    Frame(100L, listOf(TouchPoint(1, 67.5, 50.0))),
                    Frame(116L, listOf(TouchPoint(1, 55.0, 50.0))),
                    Frame(132L, emptyList()),
                ),
            )

        assertTrue(out.isEmpty())
    }

    @Test
    fun palmsMakeNoJumpOrClickEvenWhenFlaggedMidTouch() {
        val engine = TouchpadEngine(TouchpadConfig(palmMajorMm = 22.0))
        val out =
            runTable(
                engine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 35.0, 50.0, majorMm = 26.0))),
                    Frame(16L, listOf(TouchPoint(0, 45.0, 55.0, majorMm = 26.0))),
                    Frame(32L, emptyList()),
                    Frame(100L, listOf(TouchPoint(1, 35.0, 50.0, toolIsPalm = true))),
                    Frame(116L, listOf(TouchPoint(1, 50.0, 60.0, toolIsPalm = true))),
                    Frame(132L, emptyList()),
                ),
            )

        assertTrue(out.isEmpty())
    }

    @Test
    fun thirdFingerComingLateAndStaggeredSwipeLiftoffProduceCleanMiddleClickAndSwipes() {
        val lateTapEngine = TouchpadEngine()
        val tapOut =
            runTable(
                lateTapEngine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 20.0, 50.0))),
                    Frame(12L, listOf(TouchPoint(0, 20.0, 50.0), TouchPoint(1, 35.0, 50.0))),
                    Frame(
                        45L,
                        listOf(
                            TouchPoint(0, 20.0, 50.0),
                            TouchPoint(1, 35.0, 50.0),
                            TouchPoint(2, 50.0, 50.0),
                        ),
                    ),
                    Frame(85L, listOf(TouchPoint(0, 20.0, 50.0), TouchPoint(1, 35.0, 50.0))),
                    Frame(98L, listOf(TouchPoint(0, 20.0, 50.0))),
                    Frame(112L, emptyList()),
                ),
            )

        assertEquals(
            listOf(
                SteeringOutput.Button(SteeringCodes.BTN_MIDDLE, true),
                SteeringOutput.Button(SteeringCodes.BTN_MIDDLE, false),
            ),
            tapOut,
        )

        val swipeLeftEngine = TouchpadEngine()
        val leftOut =
            runTable(
                swipeLeftEngine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 40.0, 50.0))),
                    Frame(10L, listOf(TouchPoint(0, 39.8, 50.0), TouchPoint(1, 50.0, 50.0))),
                    Frame(24L, listOf(TouchPoint(0, 38.0, 50.0), TouchPoint(1, 48.0, 50.0))),
                    Frame(
                        42L,
                        listOf(
                            TouchPoint(0, 37.0, 50.0),
                            TouchPoint(1, 47.0, 50.0),
                            TouchPoint(2, 57.0, 50.0),
                        ),
                    ),
                    Frame(
                        74L,
                        listOf(
                            TouchPoint(0, 22.0, 50.0),
                            TouchPoint(1, 32.0, 50.0),
                            TouchPoint(2, 42.0, 50.0),
                        ),
                    ),
                    Frame(90L, listOf(TouchPoint(0, 20.0, 50.0), TouchPoint(1, 30.0, 50.0))),
                    Frame(104L, listOf(TouchPoint(0, 18.0, 50.0))),
                    Frame(118L, emptyList()),
                ),
            )

        assertTrue(leftOut.contains(SteeringOutput.Scroll(0, 0, isOver = true)))
        assertTrue(leftOut.filterIsInstance<SteeringOutput.Move>().isEmpty())
        assertTrue(
            leftOut.containsAll(
                listOf(
                    SteeringOutput.Key(SteeringCodes.KEY_LEFTCTRL, true),
                    SteeringOutput.Key(SteeringCodes.KEY_LEFTMETA, true),
                    SteeringOutput.Key(SteeringCodes.KEY_RIGHT, true),
                    SteeringOutput.Key(SteeringCodes.KEY_RIGHT, false),
                    SteeringOutput.Key(SteeringCodes.KEY_LEFTMETA, false),
                    SteeringOutput.Key(SteeringCodes.KEY_LEFTCTRL, false),
                ),
            ),
        )

        val swipeRightEngine = TouchpadEngine()
        val rightOut =
            runTable(
                swipeRightEngine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 15.0, 50.0))),
                    Frame(10L, listOf(TouchPoint(0, 15.0, 50.0), TouchPoint(1, 25.0, 50.0))),
                    Frame(
                        20L,
                        listOf(
                            TouchPoint(0, 15.0, 50.0),
                            TouchPoint(1, 25.0, 50.0),
                            TouchPoint(2, 35.0, 50.0),
                        ),
                    ),
                    Frame(
                        52L,
                        listOf(
                            TouchPoint(0, 32.0, 50.0),
                            TouchPoint(1, 42.0, 50.0),
                            TouchPoint(2, 52.0, 50.0),
                        ),
                    ),
                    Frame(68L, listOf(TouchPoint(0, 34.0, 50.0), TouchPoint(1, 44.0, 50.0))),
                    Frame(82L, listOf(TouchPoint(0, 35.5, 50.0))),
                    Frame(96L, emptyList()),
                ),
            )

        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_LEFTCTRL, true),
                SteeringOutput.Key(SteeringCodes.KEY_LEFTMETA, true),
                SteeringOutput.Key(SteeringCodes.KEY_LEFT, true),
                SteeringOutput.Key(SteeringCodes.KEY_LEFT, false),
                SteeringOutput.Key(SteeringCodes.KEY_LEFTMETA, false),
                SteeringOutput.Key(SteeringCodes.KEY_LEFTCTRL, false),
            ),
            rightOut,
        )

        val swipeUpEngine = TouchpadEngine()
        val upOut =
            runTable(
                swipeUpEngine,
                listOf(
                    Frame(0L, listOf(TouchPoint(0, 20.0, 70.0))),
                    Frame(10L, listOf(TouchPoint(0, 20.0, 70.0), TouchPoint(1, 35.0, 70.0))),
                    Frame(
                        20L,
                        listOf(
                            TouchPoint(0, 20.0, 70.0),
                            TouchPoint(1, 35.0, 70.0),
                            TouchPoint(2, 50.0, 70.0),
                        ),
                    ),
                    Frame(
                        56L,
                        listOf(
                            TouchPoint(0, 20.0, 52.0),
                            TouchPoint(1, 35.0, 52.0),
                            TouchPoint(2, 50.0, 52.0),
                        ),
                    ),
                    Frame(72L, listOf(TouchPoint(0, 20.0, 50.0), TouchPoint(1, 35.0, 50.0))),
                    Frame(86L, listOf(TouchPoint(0, 20.0, 49.0))),
                    Frame(100L, emptyList()),
                ),
            )

        assertEquals(
            listOf(
                SteeringOutput.Key(SteeringCodes.KEY_LEFTMETA, true),
                SteeringOutput.Key(SteeringCodes.KEY_TAB, true),
                SteeringOutput.Key(SteeringCodes.KEY_TAB, false),
                SteeringOutput.Key(SteeringCodes.KEY_LEFTMETA, false),
            ),
            upOut,
        )
    }

    @Test
    fun speedCurveIsMonotonicAcrossVelocitiesAndFollowsSpeedSetting() {
        for (speed in listOf(-1.0, -0.5, 0.0, 0.5, 1.0)) {
            var previous = 0.0

            for (step in 0..200) {
                val velocity = step * 3.0
                val factor = TouchpadSpeedCurve.factor(speed, velocity)

                assertTrue("factor=$factor at speed=$speed v=$velocity", factor > 0.0 && factor < 6.0)
                assertTrue("decreased at speed=$speed v=$velocity", factor >= previous)
                previous = factor
            }
        }

        val slow = TouchpadSpeedCurve.factor(-0.5, 60.0)
        val medium = TouchpadSpeedCurve.factor(0.0, 60.0)
        val fast = TouchpadSpeedCurve.factor(0.5, 60.0)

        assertTrue(slow < medium && medium < fast)
        assertTrue(TouchpadSpeedCurve.factor(0.0, 2.0) < TouchpadSpeedCurve.factor(0.0, 50.0))
        assertTrue(TouchpadSpeedCurve.factor(0.0, 50.0) < TouchpadSpeedCurve.factor(0.0, 400.0))
        assertEquals(TouchpadSpeedCurve.factor(0.0, 50.0), TouchpadSpeedCurve.factor(Double.NaN, 50.0), 1e-9)
    }

    @Test
    fun releaseAllClearsHeldDragButtonAndCoastingScroll() {
        val engine = TouchpadEngine()

        runTable(
            engine,
            listOf(
                Frame(0L, listOf(TouchPoint(0, 30.0, 40.0))),
                Frame(40L, emptyList()),
                Frame(100L, listOf(TouchPoint(1, 30.0, 40.0))),
                Frame(120L, listOf(TouchPoint(1, 35.0, 40.0))),
            ),
        )

        val released = engine.releaseAll()

        assertEquals(listOf(SteeringOutput.Button(SteeringCodes.BTN_LEFT, false)), released)
    }
}
