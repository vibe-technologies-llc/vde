package org.vde.phone

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class UnsentAfterKillTest {
    private val computer = ComputerClient()

    @Test
    fun phase1PairGoAwayAndQueueUnsentLinkAndFile() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val app = context.applicationContext as VdeApplication

        app.controller.resetAllForTesting()
        computer.start(fresh = true, name = "Studio", port = 23833, codeLives = 300, place = "10.0.2.2")
        computer.order("invite")

        val code = computer.waitFor("code ")

        app.controller.pairWithCode(code)
        computer.waitFor("paired ", 25.0)
        computer.waitFor("near ", 25.0)
        waitUntil("paired") { app.controller.state.value.activeComputer?.isNear == true }

        val computerId = app.controller.state.value.activeComputer!!.id

        computer.order("go-away")
        computer.waitFor("gone", 15.0)
        waitUntil("away") { app.controller.state.value.activeComputer?.isNear == false }

        assertTrue(app.controller.sendLink("https://example.org/survived-kill", computerId))

        val smallFile = File(context.cacheDir, "after-kill.txt").apply { writeText("survived kill") }

        app.controller.sendLocalFiles(listOf(smallFile), computerId)
        waitUntil("items persisted in outbox") {
            app.controller.outboxStorage.load().size >= 2
        }
    }

    @Test
    fun phase2AfterAppKilledVerifyQueuedItemsDelivered() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val app = context.applicationContext as VdeApplication

        app.controller.startEngineBlocking()
        assertTrue("Expected queued items on disk after kill", app.controller.outboxStorage.load().size >= 2)

        computer.order("come-back")
        computer.waitFor("near ", 25.0)
        assertEquals("https://example.org/survived-kill", computer.waitFor("link ", 25.0))

        val arrived = computer.waitFor("arrived ", 25.0)

        assertTrue(arrived.contains("after-kill.txt"))
        waitUntil("outbox empty") { app.controller.outboxStorage.load().isEmpty() }
    }

    private fun waitUntil(description: String, timeoutMs: Long = 20_000L, predicate: () -> Boolean) {
        val deadline = System.currentTimeMillis() + timeoutMs

        while (System.currentTimeMillis() < deadline) {
            if (predicate()) {
                return
            }

            Thread.sleep(50L)
        }

        throw AssertionError("Timed out waiting for: $description")
    }
}
