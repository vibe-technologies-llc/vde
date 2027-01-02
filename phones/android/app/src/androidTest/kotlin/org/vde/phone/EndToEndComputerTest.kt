package org.vde.phone

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.RemoteInput
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.Color
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.core.app.NotificationCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.vde.phone.model.ActivityKind
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.PairingErrorKind
import org.vde.phone.model.PairingState
import org.vde.phone.model.TransferDirection
import org.vde.phone.model.TransferStatus
import org.vde.phone.service.NotificationActionReceiver
import org.vde.phone.service.PhoneNotifications
import org.vde.phone.service.QrCodeDecoder
import vde.bridge.PlayerCommand
import vde.bridge.Word

@RunWith(AndroidJUnit4::class)
class EndToEndComputerTest {
    private lateinit var app: VdeApplication
    private lateinit var context: Context
    private val computer = ComputerClient()

    @Before
    fun setUp() {
        context = InstrumentationRegistry.getInstrumentation().targetContext
        app = context.applicationContext as VdeApplication
        app.controller.resetAllForTesting()
    }

    private fun pairFreshComputer(
        place: String = "10.0.2.2",
        typedAddress: String? = null,
        codeLives: Int = 300,
    ): String {
        computer.start(fresh = true, name = "Studio", port = 23833, codeLives = codeLives, place = place)
        computer.order("invite")

        val code = computer.waitFor("code ")

        app.controller.pairWithCode(code, typedAddress)
        computer.waitFor("paired ", 25.0)
        computer.waitFor("near ", 25.0)
        waitUntil("computer near in UI state") {
            app.controller.state.value.activeComputer?.isNear == true
        }

        return app.controller.state.value.activeComputer!!.id
    }

    @Test
    fun pairingByTypedAddressConnectsWhenCodeHasNoAddress() {
        val computerId = pairFreshComputer(place = "", typedAddress = "10.0.2.2:23833")
        val state = app.controller.state.value

        assertEquals("Studio", state.activeComputer?.name)
        assertTrue(state.activeComputer?.isNear == true)
        waitUntil("typed address kept with the computer") {
            app.controller.state.value.computers.any {
                it.id == computerId && it.typedPlaces.contains("10.0.2.2:23833")
            }
        }
    }

    @Test
    fun pairingByQrCodeInPictureDecodesAndConnects() {
        computer.start(fresh = true, name = "Studio", port = 23833, codeLives = 300, place = "10.0.2.2")
        computer.order("invite")

        val code = computer.waitFor("code ")
        val qrBitmap = renderQrBitmap(code, 512)
        val decoded = QrCodeDecoder().decodeBitmap(qrBitmap)

        assertEquals(code, decoded)

        app.controller.pairWithCode(decoded!!)
        computer.waitFor("paired ", 25.0)
        computer.waitFor("near ", 25.0)
        waitUntil("paired computer near") {
            app.controller.state.value.activeComputer?.isNear == true
        }
    }

    @Test
    fun expiredCodeReportsCodeTooOld() {
        computer.start(fresh = true, name = "Studio", port = 23833, codeLives = 1, place = "10.0.2.2")
        computer.order("invite")

        val code = computer.waitFor("code ")

        computer.waitFor("code-ended too-old", 10.0)
        app.controller.pairWithCode(code)

        waitUntil("pairing fails with code too old") {
            val ps = app.controller.state.value.pairingState

            ps is PairingState.Failed &&
                (ps.error == PairingErrorKind.CODE_TOO_OLD || ps.error == PairingErrorKind.WRONG_CODE)
        }
    }

    @Test
    fun linksGoBothWaysAndForeignNonWebLinksStayUnopenable() {
        val computerId = pairFreshComputer()

        assertTrue(app.controller.sendLink("https://harbor-museum.example/tickets", computerId))
        assertEquals("https://harbor-museum.example/tickets", computer.waitFor("link "))

        computer.order("link https://example.org/ferry")
        waitUntil("safe incoming link recorded") {
            app.controller.state.value.activities.any {
                it.kind == ActivityKind.LINK &&
                    it.direction == TransferDirection.FROM_COMPUTER &&
                    it.openUrl == "https://example.org/ferry"
            }
        }

        computer.order("link javascript:alert(1)")
        waitUntil("foreign javascript link recorded without openUrl") {
            app.controller.state.value.activities.any {
                it.kind == ActivityKind.LINK &&
                    it.title == "javascript:alert(1)" &&
                    it.openUrl == null
            }
        }

        assertFalse(app.controller.sendLink("javascript:alert(1)", computerId))
    }

    @Test
    fun clipboardSentIsEchoedBackFromComputer() {
        val computerId = pairFreshComputer()

        computer.order("echo yes")
        app.controller.sendClipboardText("Platform 4, 17:42", computerId)

        assertEquals("Platform 4, 17:42", computer.waitFor("clipboard "))
        waitUntil("echoed clipboard arrives") {
            app.controller.state.value.copiedByComputer[computerId] == "echo: Platform 4, 17:42"
        }
    }

    @Test
    fun largeFileOf210MbFromPhoneResumesAfterMidTransferBreak() {
        val computerId = pairFreshComputer()
        val file = File(context.cacheDir, "phone-to-computer-210mb.bin")
        val sha256 = writeDeterministicFile(file, 210)

        try {
            app.controller.sendLocalFiles(listOf(file), computerId)
            computer.waitFor("offered ", 30.0)
            computer.waitFor("carried ", 40.0)

            computer.killAndRestart()
            computer.waitFor("near ", 30.0)

            val arrivedLine = computer.waitFor("arrived ", 180.0)

            assertTrue(arrivedLine.contains("phone-to-computer-210mb.bin"))

            val verified = computer.verifyArrived("phone-to-computer-210mb.bin", sha256)

            assertTrue("Arrived 210 MB file mismatch: $verified", verified.getBoolean("ok"))
            waitUntil("transfer marked done") {
                app.controller.state.value.transfers.any {
                    it.direction == TransferDirection.TO_COMPUTER &&
                        it.status == TransferStatus.DONE &&
                        it.names.any { n -> n.contains("phone-to-computer-210mb.bin") }
                }
            }
        } finally {
            file.delete()
        }
    }

    @Test
    fun largeFileOf210MbFromComputerIntoDownloadsResumesAfterMidTransferBreak() {
        pairFreshComputer()

        val generated = computer.makeLargeFile("computer-to-phone-210mb.bin", 210)
        val hostPath = generated.getString("path")
        val expectedSha = generated.getString("sha256")

        computer.order("send $hostPath")

        val transferId = computer.waitFor("sending ", 25.0).trim()

        computer.waitFor("carried ", 40.0)

        computer.killAndRestart()
        computer.waitFor("near ", 30.0)
        computer.order("send-again $transferId $hostPath")
        computer.waitFor("sent ", 180.0)

        waitUntil("incoming 210 MB transfer completed") {
            app.controller.state.value.transfers.any {
                it.transferId == transferId &&
                    it.status == TransferStatus.DONE &&
                    it.completedUri != null
            }
        }

        val completed =
            app.controller.state.value.transfers.first {
                it.transferId == transferId && it.status == TransferStatus.DONE
            }
        val uri = Uri.parse(completed.completedUri!!)
        val actualSha = sha256Uri(uri)

        assertEquals(expectedSha, actualSha)
        context.contentResolver.delete(uri, null, null)
    }

    @Test
    fun whatPlaysWorksBothWaysOverMediaSession() {
        val computerId = pairFreshComputer()

        computer.order("playing Evening on the Harbor|The Lantern Keepers")
        waitUntil("computer playing shown on phone") {
            app.controller.state.value.playerByComputer[computerId]?.title == "Evening on the Harbor"
        }

        val playerKey = app.controller.state.value.playerByComputer[computerId]!!.key

        app.controller.sendPlayerOrder(computerId, playerKey, PlayerCommand.SeekTo(9000uL))
        assertEquals("a-computer seek 9000", computer.waitFor("ordered "))

        val pauseLatch = CountDownLatch(1)
        val seekPosition = AtomicReference<Long>()
        val mainHandler = Handler(Looper.getMainLooper())
        val sessionRef = AtomicReference<MediaSession>()

        mainHandler.post {
            val session = MediaSession(context, "VdeTestLocalPlayer")

            session.setCallback(
                object : MediaSession.Callback() {
                    override fun onPause() {
                        pauseLatch.countDown()
                    }

                    override fun onSeekTo(pos: Long) {
                        seekPosition.set(pos)
                    }
                },
                mainHandler,
            )
            session.setMetadata(
                MediaMetadata.Builder()
                    .putString(MediaMetadata.METADATA_KEY_TITLE, "Harbor Dawn")
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, "Sea Quartet")
                    .putLong(MediaMetadata.METADATA_KEY_DURATION, 180_000L)
                    .build(),
            )
            session.setPlaybackState(
                PlaybackState.Builder()
                    .setActions(
                        PlaybackState.ACTION_PLAY_PAUSE or
                            PlaybackState.ACTION_PAUSE or
                            PlaybackState.ACTION_SEEK_TO,
                    )
                    .setState(PlaybackState.STATE_PLAYING, 12_000L, 1.0f)
                    .build(),
            )
            session.isActive = true
            sessionRef.set(session)
            app.mediaBridge.observeExternalController("phone-player", MediaController(context, session.sessionToken))
        }

        try {
            val playingLine = computer.waitFor("playing ", 20.0)

            assertTrue(playingLine.contains("Harbor Dawn"))
            computer.order("order phone-player pause")
            assertTrue("Local MediaSession did not receive pause", pauseLatch.await(10, TimeUnit.SECONDS))
            computer.order("order phone-player seek 45000")
            waitUntil("local MediaSession received seek") { seekPosition.get() == 45_000L }
        } finally {
            app.mediaBridge.stopObservingExternalController("phone-player")
            mainHandler.post {
                sessionRef.get()?.isActive = false
                sessionRef.get()?.release()
            }
        }
    }

    @Test
    fun ringingWorksBothWaysAndCanBeStopped() {
        val computerId = pairFreshComputer()

        app.controller.ringComputer(computerId)
        computer.waitFor("ring", 15.0)
        app.controller.ringComputer(computerId)
        computer.waitFor("stop-ringing", 15.0)

        computer.order("ring")
        waitUntil("phone starts ringing") {
            app.controller.state.value.ringingFromComputerId == computerId && app.ringer.isRinging
        }

        app.controller.stopIncomingRing()
        assertFalse(app.ringer.isRinging)
        assertNull(app.controller.state.value.ringingFromComputerId)
        computer.waitFor("stop-ringing", 15.0)
    }

    @Test
    fun noticeIsMirroredAnsweredAndPutAway() {
        val computerId = pairFreshComputer()

        app.controller.setPowerAllowed(computerId, ComputerPower.SHOW_NOTICES, true)
        computer.order("notice mail-1 Ada|See you at eight?")
        waitUntil("remote notice received") {
            app.noticeBridge.currentRemoteNotice(computerId, "mail-1") != null
        }

        val answerIntent =
            Intent(context, NotificationActionReceiver::class.java).apply {
                action = PhoneNotifications.ACTION_NOTICE_ANSWER
                putExtra(PhoneNotifications.EXTRA_COMPUTER_ID, computerId)
                putExtra(PhoneNotifications.EXTRA_NOTICE_KEY, "mail-1")
                putExtra(PhoneNotifications.EXTRA_NOTICE_BUTTON, 2)
            }
        val replyBundle = android.os.Bundle().apply { putCharSequence(PhoneNotifications.KEY_REPLY_TEXT, "Yes, at eight") }
        val remoteInput = arrayOf(RemoteInput.Builder(PhoneNotifications.KEY_REPLY_TEXT).build())

        RemoteInput.addResultsToIntent(remoteInput, answerIntent, replyBundle)
        NotificationActionReceiver().onReceive(context, answerIntent)
        assertEquals("mail-1 2 Yes, at eight", computer.waitFor("answered ", 15.0))

        val dismissIntent =
            Intent(context, NotificationActionReceiver::class.java).apply {
                action = PhoneNotifications.ACTION_NOTICE_DISMISS
                putExtra(PhoneNotifications.EXTRA_COMPUTER_ID, computerId)
                putExtra(PhoneNotifications.EXTRA_NOTICE_KEY, "mail-1")
            }

        NotificationActionReceiver().onReceive(context, dismissIntent)
        assertEquals("mail-1", computer.waitFor("put-away ", 15.0))
    }

    @Test
    fun computerGoneAndBackReconnectsAndDeliversWaitingItems() {
        val computerId = pairFreshComputer()

        computer.order("go-away")
        computer.waitFor("gone", 15.0)
        waitUntil("phone sees computer away") {
            app.controller.state.value.activeComputer?.isNear == false
        }

        assertTrue(app.controller.sendLink("https://example.org/queued-away", computerId))
        waitUntil("link queued while away") {
            app.controller.state.value.queuedItems.isNotEmpty()
        }

        computer.order("come-back")
        computer.waitFor("near ", 25.0)
        assertEquals("https://example.org/queued-away", computer.waitFor("link ", 25.0))
        waitUntil("queue drained after reconnect") {
            app.controller.state.value.queuedItems.isEmpty()
        }
    }

    private fun renderQrBitmap(text: String, size: Int): Bitmap {
        val matrix = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size)
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)

        for (y in 0 until size) {
            for (x in 0 until size) {
                bitmap.setPixel(x, y, if (matrix[x, y]) Color.BLACK else Color.WHITE)
            }
        }

        return bitmap
    }

    private fun writeDeterministicFile(file: File, sizeMb: Int): String {
        val digest = MessageDigest.getInstance("SHA-256")
        val chunkSize = 1024 * 1024
        val block = ByteArray(chunkSize)

        FileOutputStream(file).use { out ->
            for (mb in 0 until sizeMb) {
                val seed = (mb * 73 + 17).toByte()

                for (i in block.indices step 4096) {
                    block[i] = seed
                    block[i + 1] = (mb and 0xFF).toByte()
                    block[i + 2] = ((i ushr 12) and 0xFF).toByte()
                }
                out.write(block)
                digest.update(block)
            }
        }

        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    private fun sha256Uri(uri: Uri): String {
        val digest = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(1024 * 1024)

        context.contentResolver.openInputStream(uri)!!.use { input ->
            while (true) {
                val read = input.read(buffer)

                if (read <= 0) {
                    break
                }

                digest.update(buffer, 0, read)
            }
        }

        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    private fun waitUntil(description: String, timeoutMs: Long = 25_000L, predicate: () -> Boolean) {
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
