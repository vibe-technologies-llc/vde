package org.vde.phone

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import android.view.MotionEvent
import android.view.WindowManager
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.vde.phone.data.StageSharedResult
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.ShareIntakePolicy
import org.vde.phone.service.NotificationActionReceiver
import org.vde.phone.service.PhoneNotifications

@RunWith(AndroidJUnit4::class)
class SecurityReviewTest {
    private lateinit var context: Context
    private lateinit var app: VdeApplication
    private val computer = ComputerClient()

    @Before
    fun setUp() {
        context = InstrumentationRegistry.getInstrumentation().targetContext
        app = context.applicationContext as VdeApplication
        app.controller.resetAllForTesting()
    }

    @Test
    fun externalPairLinkRequiresConfirmationDropsIntentBlocksReplacementAndObscuredTouches() {
        computer.start(fresh = true, name = "Studio", port = 23833, codeLives = 300, place = "10.0.2.2")
        computer.order("invite")

        val firstCode = computer.waitFor("code ")
        val launchIntent =
            Intent(Intent.ACTION_VIEW, Uri.parse(firstCode.lowercase())).apply {
                setClass(context, MainActivity::class.java)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            }
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val activity = instrumentation.startActivitySync(launchIntent) as MainActivity

        try {
            waitUntil("pending external pair shown") {
                app.controller.state.value.pendingExternalPair != null
            }

            val firstPending = app.controller.state.value.pendingExternalPair!!

            assertEquals("Studio", firstPending.preview.computerName)
            assertEquals(listOf("10.0.2.2:23833"), firstPending.preview.addresses)
            assertTrue("Must not pair before user presses Pair", app.controller.state.value.computers.isEmpty())

            instrumentation.runOnMainSync {
                assertNull("Code URI must be dropped from Intent", activity.intent.data)
                assertTrue(activity.window.decorView.filterTouchesWhenObscured)
                assertTrue((activity.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE) != 0)
            }

            assertFalse(
                "Pair must not accept within first 500 ms",
                app.controller.confirmExternalPair(firstPending.receivedAtElapsedMs + 200L),
            )

            computer.order("invite")
            val secondCode = computer.waitFor("code ")

            assertFalse(
                "Second incoming link must not replace standing question",
                app.controller.offerExternalPairCode(secondCode),
            )
            assertEquals(firstPending.rawCode, app.controller.state.value.pendingExternalPair?.rawCode)

            Thread.sleep(550L)
            assertTrue(app.controller.confirmExternalPair())
            assertNull(app.controller.state.value.pendingExternalPair)
        } finally {
            instrumentation.runOnMainSync { activity.finish() }
        }
    }

    @Test
    fun exportedMainActivityIgnoresNoticePressAndOpenFilesExtrasAndInternalComponentsAreUnexported() {
        val pm = context.packageManager
        val internalActivity = pm.getActivityInfo(ComponentName(context, InternalActionActivity::class.java), 0)
        val actionReceiver = pm.getReceiverInfo(ComponentName(context, NotificationActionReceiver::class.java), 0)

        assertFalse(internalActivity.exported)
        assertFalse(actionReceiver.exported)

        computer.start(fresh = true, name = "Studio", port = 23833, codeLives = 300, place = "10.0.2.2")
        computer.order("invite")

        val code = computer.waitFor("code ")

        app.controller.pairWithCode(code)
        computer.waitFor("paired ", 25.0)
        computer.waitFor("near ", 25.0)
        waitUntil("paired near") { app.controller.state.value.activeComputer?.isNear == true }

        val computerId = app.controller.state.value.activeComputer!!.id

        app.controller.setPowerAllowed(computerId, ComputerPower.SHOW_NOTICES, true)
        computer.order("notice mail-1 Ada|Check")
        waitUntil("remote notice received") {
            app.noticeBridge.currentRemoteNotice(computerId, "mail-1") != null
        }
        computer.drain()

        val forged =
            Intent(PhoneNotifications.ACTION_NOTICE_PRESS).apply {
                setClass(context, MainActivity::class.java)
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                putExtra(PhoneNotifications.EXTRA_COMPUTER_ID, computerId)
                putExtra(PhoneNotifications.EXTRA_NOTICE_KEY, "mail-1")
                putExtra(PhoneNotifications.EXTRA_OPEN_FILES, true)
            }
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val activity = instrumentation.startActivitySync(forged)

        try {
            Thread.sleep(300L)
            assertFalse(app.controller.state.value.openFilesRequested)
        } finally {
            instrumentation.runOnMainSync { activity.finish() }
        }

        app.controller.sendClipboardText("probe-after-forged", computerId)
        assertEquals("probe-after-forged", computer.waitFor("clipboard ", 15.0))
    }

    @Test
    fun shareRejectsFileUrisOwnAuthoritiesAndNoFileProviderIsRegistered() {
        val provider = context.packageManager.resolveContentProvider("${context.packageName}.fileprovider", 0)

        assertNull("Unused FileProvider must not be registered", provider)

        computer.start(fresh = true, name = "Studio", port = 23833, codeLives = 300, place = "10.0.2.2")
        computer.order("invite")

        val code = computer.waitFor("code ")

        app.controller.pairWithCode(code)
        computer.waitFor("paired ", 25.0)
        computer.waitFor("near ", 25.0)
        waitUntil("paired near") { app.controller.state.value.activeComputer?.isNear == true }

        val sealedFile = app.controller.store.sealedFileForTesting()

        assertTrue(sealedFile.exists())
        assertEquals(
            StageSharedResult.Rejected,
            app.controller.outboxStorage.stageSharedUri(
                Uri.fromFile(sealedFile),
                ShareIntakePolicy.MAX_SHARED_TOTAL_BYTES,
            ),
        )
        assertEquals(
            StageSharedResult.Rejected,
            app.controller.outboxStorage.stageSharedUri(
                Uri.parse("content://${context.packageName}.fileprovider/staged_files/secret"),
                ShareIntakePolicy.MAX_SHARED_TOTAL_BYTES,
            ),
        )

        val maliciousShare =
            Intent(Intent.ACTION_SEND).apply {
                setClass(context, ShareActivity::class.java)
                type = "application/octet-stream"
                putExtra(Intent.EXTRA_STREAM, Uri.fromFile(sealedFile))
            }

        ActivityScenario.launch<ShareActivity>(maliciousShare).use {
            Thread.sleep(300L)
        }

        assertTrue(app.controller.outboxStorage.load().isEmpty())
    }

    @Test
    fun corruptedSealedStoreRecoversCleanlyWithKeyLostNoticeWithoutCrashing() {
        computer.start(fresh = true, name = "Studio", port = 23833, codeLives = 300, place = "10.0.2.2")
        computer.order("invite")

        val code = computer.waitFor("code ")

        app.controller.pairWithCode(code)
        computer.waitFor("paired ", 25.0)
        waitUntil("paired computer saved") { app.controller.state.value.computers.isNotEmpty() }

        val sealedFile = app.controller.store.sealedFileForTesting()

        assertTrue(sealedFile.exists())
        app.controller.stopEngine()
        sealedFile.writeBytes(byteArrayOf(1, 12, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 1, 2, 3))

        assertTrue(app.controller.startEngineBlocking())
        assertTrue(app.controller.state.value.keyLostNotice)
        assertTrue(app.controller.state.value.computers.isEmpty())
        assertNotNull(sealedFile)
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
