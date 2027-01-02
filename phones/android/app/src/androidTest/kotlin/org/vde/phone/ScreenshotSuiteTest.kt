package org.vde.phone

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.net.Uri
import android.os.Build
import android.view.WindowInsets
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.vde.phone.model.ActivityEntry
import org.vde.phone.model.ActivityKind
import org.vde.phone.model.AppUiState
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.ComputerUi
import org.vde.phone.model.PairingErrorKind
import org.vde.phone.model.PairingCodePreview
import org.vde.phone.model.PairingState
import org.vde.phone.model.PendingExternalPair
import org.vde.phone.model.PermissionKind
import org.vde.phone.model.QueuedFile
import org.vde.phone.model.QueuedItem
import org.vde.phone.model.QueuedKind
import org.vde.phone.model.RemotePlayerState
import org.vde.phone.model.TransferDirection
import org.vde.phone.model.TransferFailureKind
import org.vde.phone.model.TransferRecord
import org.vde.phone.model.TransferStatus
import org.vde.phone.ui.screens.ExternalPairScreen
import org.vde.phone.ui.screens.FilesScreen
import org.vde.phone.ui.screens.HomeScreen
import org.vde.phone.ui.screens.PermissionRationaleScreen
import org.vde.phone.ui.screens.PermissionsScreen
import org.vde.phone.ui.screens.PresentationScreen
import org.vde.phone.ui.screens.ScanScreen
import org.vde.phone.ui.screens.TouchpadScreen
import org.vde.phone.ui.theme.VdeTheme

@RunWith(AndroidJUnit4::class)
class ScreenshotSuiteTest {
    @get:Rule
    val composeRule = createAndroidComposeRule<ComponentActivity>()

    private val nowMs = 1_767_362_520_000L

    private data class ShotSpec(
        val dark: Boolean,
        val fontScale: Float,
        val content: @Composable () -> Unit,
    )

    private fun studioComputer(isNear: Boolean, recentlyPaired: Boolean = false): ComputerUi =
        ComputerUi(
            id = "studio-1",
            name = "Studio",
            isNear = isNear,
            batteryPercent = 68,
            batteryCharging = false,
            networkName = if (recentlyPaired) null else "Home Wi-Fi",
            lastSeenMs = nowMs - 22L * 60_000L,
            pairedAtMs = if (recentlyPaired) System.currentTimeMillis() - 10_000L else nowMs - 86_400_000L,
            may =
                setOf(
                    ComputerPower.SEND_FILES,
                    ComputerPower.CONTROL_PLAYING,
                    ComputerPower.SHOW_PLAYING,
                    ComputerPower.RING,
                    ComputerPower.SHOW_BATTERY,
                ),
        )

    private fun sampleArtBytes(): ByteArray {
        val bmp = Bitmap.createBitmap(128, 128, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)

        paint.color = Color.rgb(34, 62, 92)
        canvas.drawRect(0f, 0f, 128f, 128f, paint)
        paint.color = Color.rgb(232, 168, 86)
        canvas.drawCircle(92f, 38f, 16f, paint)
        paint.color = Color.rgb(218, 92, 62)
        canvas.drawRect(24f, 64f, 88f, 128f, paint)

        val out = ByteArrayOutputStream()

        bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
        return out.toByteArray()
    }

    private fun waitForImeVisibility(expectVisible: Boolean) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            Thread.sleep(450L)
            return
        }

        val deadline = System.currentTimeMillis() + 2_000L

        while (System.currentTimeMillis() < deadline) {
            var visible = false

            composeRule.runOnUiThread {
                val insets = composeRule.activity.window.decorView.rootWindowInsets

                visible = insets?.isVisible(WindowInsets.Type.ime()) == true
            }
            if (visible == expectVisible) {
                break
            }

            Thread.sleep(50L)
        }
        Thread.sleep(350L)
    }

    private fun capture(name: String, expectImeVisible: Boolean? = null) {
        composeRule.waitForIdle()
        if (expectImeVisible != null) {
            waitForImeVisibility(expectImeVisible)
        } else {
            Thread.sleep(200L)
        }

        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val bitmap = instrumentation.uiAutomation.takeScreenshot()
        val dir = File(instrumentation.targetContext.getExternalFilesDir(null), "screenshots").apply { mkdirs() }
        val file = File(dir, "$name.png")

        FileOutputStream(file).use { out ->
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
        }
    }

    @Test
    fun captureAllDrawingStatesDarkLightAndLargestText() {
        val art = sampleArtBytes()
        val connectedEmptyState =
            AppUiState(
                computers = listOf(studioComputer(isNear = true, recentlyPaired = true)),
                selectedComputerId = "studio-1",
                phoneName = "Nora’s phone",
                notificationAccessGranted = false,
                tileAdded = false,
            )
        val connectedFullState =
            AppUiState(
                computers = listOf(studioComputer(isNear = true)),
                selectedComputerId = "studio-1",
                phoneName = "Nora’s phone",
                copiedByComputer = mapOf("studio-1" to "Platform 4, 17:42"),
                playerByComputer =
                    mapOf(
                        "studio-1" to
                            RemotePlayerState(
                                computerId = "studio-1",
                                key = "music",
                                name = "Music",
                                title = "Evening on the Harbor",
                                artist = "The Lantern Keepers",
                                album = "Harbor",
                                isPlaying = true,
                                positionMs = 76_000L,
                                lengthMs = 200_000L,
                                artPictureId = null,
                                artBytes = art,
                                canPlayPause = true,
                                canNext = true,
                                canPrevious = true,
                                canSeek = true,
                            ),
                    ),
                activities =
                    listOf(
                        ActivityEntry(
                            id = "a1",
                            computerId = "studio-1",
                            direction = TransferDirection.FROM_COMPUTER,
                            kind = ActivityKind.FILES,
                            title = "Ferry timetable 2027.pdf",
                            sizeBytes = 1_200_000L,
                            timestampMs = nowMs - 24L * 60_000L,
                        ),
                        ActivityEntry(
                            id = "a2",
                            computerId = "studio-1",
                            direction = TransferDirection.TO_COMPUTER,
                            kind = ActivityKind.FILES,
                            title = "photo1.jpg",
                            itemCount = 3,
                            isAllPhotos = true,
                            sizeBytes = 11_000_000L,
                            timestampMs = nowMs - 112L * 60_000L,
                        ),
                    ),
            )
        val awayState =
            AppUiState(
                computers = listOf(studioComputer(isNear = false)),
                selectedComputerId = "studio-1",
                queuedItems =
                    listOf(
                        QueuedItem(
                            id = "q1",
                            computerId = "studio-1",
                            createdAtMs = nowMs,
                            kind =
                                QueuedKind.Files(
                                    files =
                                        listOf(
                                            QueuedFile("p1.jpg", "/p1", "image/jpeg", 4_000_000L),
                                            QueuedFile("p2.jpg", "/p2", "image/jpeg", 3_500_000L),
                                            QueuedFile("p3.jpg", "/p3", "image/jpeg", 3_500_000L),
                                        ),
                                ),
                        ),
                        QueuedItem(
                            id = "q2",
                            computerId = "studio-1",
                            createdAtMs = nowMs,
                            kind = QueuedKind.Link("https://harbor-museum.example/tickets"),
                        ),
                    ),
            )
        val activeTransfer =
            TransferRecord(
                id = "t1",
                transferId = "t1",
                computerId = "studio-1",
                direction = TransferDirection.TO_COMPUTER,
                names = listOf("Lighthouse documentary, uncut version for the harbor museum.mp4"),
                count = 1,
                bytesTransferred = 1_426_000_000L,
                totalBytes = 2_300_000_000L,
                startedAtMs = nowMs - 30_000L,
                updatedAtMs = nowMs,
                status = TransferStatus.ACTIVE,
                speedBytesPerSec = 48_000_000L,
                remainingSeconds = 19L,
            )
        val filesState =
            AppUiState(
                computers = listOf(studioComputer(isNear = true)),
                selectedComputerId = "studio-1",
                queuedItems =
                    listOf(
                        QueuedItem(
                            id = "qf1",
                            computerId = "studio-1",
                            createdAtMs = nowMs,
                            kind =
                                QueuedKind.Files(
                                    files =
                                        listOf(
                                            QueuedFile("p1.jpg", "/p1", "image/jpeg", 4_000_000L),
                                            QueuedFile("p2.jpg", "/p2", "image/jpeg", 3_500_000L),
                                            QueuedFile("p3.jpg", "/p3", "image/jpeg", 3_500_000L),
                                        ),
                                ),
                        ),
                        QueuedItem(
                            id = "qf2",
                            computerId = "studio-1",
                            createdAtMs = nowMs,
                            kind =
                                QueuedKind.Files(
                                    files = listOf(QueuedFile("rowing-club-2026.zip", "/z", "application/zip", 80_000_000L)),
                                    transferId = "t-res",
                                    lastPercent = 44,
                                    paused = true,
                                ),
                        ),
                    ),
                transfers =
                    listOf(
                        activeTransfer,
                        TransferRecord(
                            id = "t2",
                            transferId = "t2",
                            computerId = "studio-1",
                            direction = TransferDirection.TO_COMPUTER,
                            names = listOf("kestrel-26.12-desktop.iso"),
                            count = 1,
                            bytesTransferred = 0L,
                            totalBytes = 4_700_000_000L,
                            startedAtMs = nowMs - 10_000L,
                            updatedAtMs = nowMs,
                            status = TransferStatus.FAILED,
                            failureKind = TransferFailureKind.NO_ROOM,
                            neededBytes = 4_700_000_000L,
                            freeBytes = 3_100_000_000L,
                            queuedItemId = "qf3",
                        ),
                        TransferRecord(
                            id = "t3",
                            transferId = "t3",
                            computerId = "studio-1",
                            direction = TransferDirection.FROM_COMPUTER,
                            names = listOf("Ferry timetable 2027.pdf"),
                            count = 1,
                            bytesTransferred = 1_200_000L,
                            totalBytes = 1_200_000L,
                            startedAtMs = nowMs - 120_000L,
                            updatedAtMs = nowMs - 118_000L,
                            status = TransferStatus.DONE,
                        ),
                    ),
            )

        val currentShot = mutableStateOf<ShotSpec?>(null)

        composeRule.runOnUiThread {
            composeRule.activity.enableEdgeToEdge()
            composeRule.activity.window.setSoftInputMode(
                WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE,
            )
        }

        composeRule.setContent {
            val spec = currentShot.value

            if (spec != null) {
                val baseDensity = LocalDensity.current

                CompositionLocalProvider(
                    LocalDensity provides Density(baseDensity.density, fontScale = spec.fontScale),
                ) {
                    VdeTheme(darkTheme = spec.dark, dynamicColor = false) {
                        spec.content()
                    }
                }
            }
        }

        fun snap(
            name: String,
            dark: Boolean,
            fontScale: Float = 1.0f,
            content: @Composable () -> Unit,
        ) {
            composeRule.runOnUiThread {
                currentShot.value = ShotSpec(dark, fontScale, content)
            }
            capture(name)
        }

        val pendingExternalPair =
            PendingExternalPair(
                rawCode = "VDE-PHONE:PREVIEW",
                preview =
                    PairingCodePreview(
                        computerName = "Studio",
                        port = 23833,
                        addresses = listOf("192.168.1.20:23833"),
                    ),
                receivedAtElapsedMs = 0L,
            )

        for (dark in listOf(true, false)) {
            val mode = if (dark) "dark" else "light"

            snap("13_confirm_pair_$mode", dark) {
                ExternalPairScreen(
                    pending = pendingExternalPair,
                    onPair = {},
                    onCancel = {},
                    forceEnableForPreview = true,
                )
            }
            snap("01_scan_$mode", dark) {
                ScanScreen(
                    pairingState = PairingState.Idle,
                    canClose = true,
                    onClose = {},
                    onCodeRead = { _, _ -> },
                    onCancelPairing = {},
                    onOpenSettings = {},
                    cameraEnabled = false,
                )
            }
            snap("02_scan_old_$mode", dark) {
                ScanScreen(
                    pairingState = PairingState.Failed(PairingErrorKind.CODE_TOO_OLD),
                    canClose = true,
                    onClose = {},
                    onCodeRead = { _, _ -> },
                    onCancelPairing = {},
                    onOpenSettings = {},
                    cameraEnabled = false,
                )
            }
            snap("03_permission_$mode", dark) {
                PermissionRationaleScreen(
                    kind = PermissionKind.LOCAL_NETWORK,
                    computerName = "Studio",
                    wasDenied = false,
                    onContinue = {},
                    onNotNow = {},
                )
            }
            snap("04_home_empty_$mode", dark) {
                HomeScreen(
                    state = connectedEmptyState,
                    onSelectComputer = {},
                    onAddComputer = {},
                    onOpenPermissions = {},
                    onOpenFiles = {},
                    onSendFiles = {},
                    onSendClipboard = {},
                    onRingComputer = {},
                    onStopIncomingRing = {},
                    onCopyFromComputer = {},
                    onPlayerCommand = { _, _, _ -> },
                    onOpenLink = {},
                    onOpenContentUri = { _, _ -> },
                    onCancelQueuedItem = {},
                    onAddAddress = { _, _ -> true },
                    onRequestNotificationAccess = {},
                    onAddClipboardTile = {},
                    onRequestLocalNetwork = {},
                )
            }
            snap("05_home_connected_$mode", dark) {
                HomeScreen(
                    state = connectedFullState,
                    onSelectComputer = {},
                    onAddComputer = {},
                    onOpenPermissions = {},
                    onOpenFiles = {},
                    onSendFiles = {},
                    onSendClipboard = {},
                    onRingComputer = {},
                    onStopIncomingRing = {},
                    onCopyFromComputer = {},
                    onPlayerCommand = { _, _, _ -> },
                    onOpenLink = {},
                    onOpenContentUri = { _, _ -> },
                    onCancelQueuedItem = {},
                    onAddAddress = { _, _ -> true },
                    onRequestNotificationAccess = {},
                    onAddClipboardTile = {},
                    onRequestLocalNetwork = {},
                )
            }
            snap("06_home_away_$mode", dark) {
                HomeScreen(
                    state = awayState,
                    onSelectComputer = {},
                    onAddComputer = {},
                    onOpenPermissions = {},
                    onOpenFiles = {},
                    onSendFiles = {},
                    onSendClipboard = {},
                    onRingComputer = {},
                    onStopIncomingRing = {},
                    onCopyFromComputer = {},
                    onPlayerCommand = { _, _, _ -> },
                    onOpenLink = {},
                    onOpenContentUri = { _, _ -> },
                    onCancelQueuedItem = {},
                    onAddAddress = { _, _ -> true },
                    onRequestNotificationAccess = {},
                    onAddClipboardTile = {},
                    onRequestLocalNetwork = {},
                )
            }
            snap("07_files_$mode", dark) {
                FilesScreen(
                    state = filesState,
                    onBack = {},
                    onPause = {},
                    onCancel = {},
                    onResumeQueued = {},
                    onRetryFailed = {},
                    onReorderQueued = { _, _, _ -> },
                    onOpenCompleted = { _, _ -> },
                )
            }
            snap("08_permissions_$mode", dark) {
                PermissionsScreen(
                    state = connectedEmptyState,
                    onBack = {},
                    onTogglePower = { _, _, _ -> },
                    onTogglePauseDuringCalls = {},
                    onToggleBrowseFiles = { _, _ -> },
                    onRequestNotificationAccess = {},
                    onRenamePhone = {},
                    onForgetComputer = {},
                )
            }
        }

        snap("09_home_connected_large_text_dark", dark = true, fontScale = 2.0f) {
            HomeScreen(
                state = connectedFullState,
                onSelectComputer = {},
                onAddComputer = {},
                onOpenPermissions = {},
                onOpenFiles = {},
                onSendFiles = {},
                onSendClipboard = {},
                onRingComputer = {},
                onStopIncomingRing = {},
                onCopyFromComputer = {},
                onPlayerCommand = { _, _, _ -> },
                onOpenLink = {},
                onOpenContentUri = { _, _ -> },
                onCancelQueuedItem = {},
                onAddAddress = { _, _ -> true },
                onRequestNotificationAccess = {},
                onAddClipboardTile = {},
                onRequestLocalNetwork = {},
            )
        }
        snap("10_files_large_text_light", dark = false, fontScale = 2.0f) {
            FilesScreen(
                state = filesState,
                onBack = {},
                onPause = {},
                onCancel = {},
                onResumeQueued = {},
                onRetryFailed = {},
                onReorderQueued = { _, _, _ -> },
                onOpenCompleted = { _, _ -> },
            )
        }
        snap("11_permissions_large_text_dark", dark = true, fontScale = 2.0f) {
            PermissionsScreen(
                state = connectedEmptyState,
                onBack = {},
                onTogglePower = { _, _, _ -> },
                onTogglePauseDuringCalls = {},
                onToggleBrowseFiles = { _, _ -> },
                onRequestNotificationAccess = {},
                onRenamePhone = {},
                onForgetComputer = {},
            )
        }
        snap("14_confirm_pair_large_text_dark", dark = true, fontScale = 2.0f) {
            ExternalPairScreen(
                pending = pendingExternalPair,
                onPair = {},
                onCancel = {},
                forceEnableForPreview = true,
            )
        }

        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as VdeApplication

        app.controller.notifications.ensureChannels()
        app.controller.notifications.updateConnectionNotification(studioComputer(isNear = true))
        app.controller.notifications.showTransferProgress(activeTransfer)
        app.controller.notifications.showFileArrived(
            computerName = "Studio",
            displayName = "Ferry timetable 2027.pdf",
            uri = Uri.parse("content://media/external/downloads/1"),
            mimeType = "application/pdf",
        )
    }

    @Test
    fun captureSteeringPagesDarkLightAndLargeText() {
        val steerAllowed =
            AppUiState(
                computers = listOf(studioComputer(isNear = true).copy(allows = setOf(ComputerPower.STEER))),
                selectedComputerId = "studio-1",
                phoneName = "Nora’s phone",
                touchpadSpeed = 0.25f,
                touchpadNaturalScroll = true,
                presentationVolumeKeys = true,
            )
        val steerBlocked =
            AppUiState(
                computers = listOf(studioComputer(isNear = true).copy(allows = emptySet())),
                selectedComputerId = "studio-1",
                phoneName = "Nora’s phone",
            )
        val currentShot = mutableStateOf<ShotSpec?>(null)

        composeRule.runOnUiThread {
            composeRule.activity.enableEdgeToEdge()
            composeRule.activity.window.setSoftInputMode(
                WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE,
            )
        }

        composeRule.setContent {
            val spec = currentShot.value

            if (spec != null) {
                val baseDensity = LocalDensity.current

                CompositionLocalProvider(
                    LocalDensity provides Density(baseDensity.density, fontScale = spec.fontScale),
                ) {
                    VdeTheme(darkTheme = spec.dark, dynamicColor = false) {
                        spec.content()
                    }
                }
            }
        }

        fun snap(
            name: String,
            dark: Boolean,
            fontScale: Float = 1.0f,
            expectImeVisible: Boolean = false,
            content: @Composable () -> Unit,
        ) {
            composeRule.runOnUiThread {
                currentShot.value = ShotSpec(dark, fontScale, content)
            }
            capture(name, expectImeVisible = expectImeVisible)
        }

        for (dark in listOf(true, false)) {
            val mode = if (dark) "dark" else "light"

            snap("steer_00_home_$mode", dark) {
                HomeScreen(
                    state = steerAllowed,
                    onSelectComputer = {},
                    onAddComputer = {},
                    onOpenPermissions = {},
                    onOpenFiles = {},
                    onSendFiles = {},
                    onSendClipboard = {},
                    onRingComputer = {},
                    onOpenTouchpad = {},
                    onOpenTalkRemote = {},
                    onStopIncomingRing = {},
                    onCopyFromComputer = {},
                    onPlayerCommand = { _, _, _ -> },
                    onOpenLink = {},
                    onOpenContentUri = { _, _ -> },
                    onCancelQueuedItem = {},
                    onAddAddress = { _, _ -> true },
                    onRequestNotificationAccess = {},
                    onAddClipboardTile = {},
                    onRequestLocalNetwork = {},
                )
            }
            snap("steer_01_touchpad_$mode", dark) {
                TouchpadScreen(
                    state = steerAllowed,
                    onBack = {},
                    onOpenTalkRemote = {},
                    onSteering = { _, _ -> },
                    onSpeedChanged = {},
                    onNaturalScrollChanged = {},
                    onRegisterReleaseHandler = {},
                    forceTalkBackForPreview = false,
                )
            }
            snap("steer_02_touchpad_keyboard_$mode", dark, expectImeVisible = true) {
                TouchpadScreen(
                    state = steerAllowed,
                    onBack = {},
                    onOpenTalkRemote = {},
                    onSteering = { _, _ -> },
                    onSpeedChanged = {},
                    onNaturalScrollChanged = {},
                    onRegisterReleaseHandler = {},
                    initialKeyboardOpen = true,
                    forceTalkBackForPreview = false,
                )
            }
            snap("steer_03_talk_remote_$mode", dark) {
                PresentationScreen(
                    state = steerAllowed,
                    onBack = {},
                    onOpenTouchpad = {},
                    onSteering = { _, _ -> },
                    onVolumeKeysChanged = {},
                    onKeepScreenOnChanged = {},
                    initialElapsedMs = 14L * 60_000L + 32_000L,
                    initialRunning = false,
                )
            }
        }

        snap("steer_04_touchpad_speed_dark", dark = true) {
            TouchpadScreen(
                state = steerAllowed,
                onBack = {},
                onOpenTalkRemote = {},
                onSteering = { _, _ -> },
                onSpeedChanged = {},
                onNaturalScrollChanged = {},
                onRegisterReleaseHandler = {},
                initialSpeedOpen = true,
                forceTalkBackForPreview = false,
            )
        }
        snap("steer_05_touchpad_off_dark", dark = true) {
            TouchpadScreen(
                state = steerBlocked,
                onBack = {},
                onOpenTalkRemote = {},
                onSteering = { _, _ -> },
                onSpeedChanged = {},
                onNaturalScrollChanged = {},
                onRegisterReleaseHandler = {},
                forceTalkBackForPreview = false,
            )
        }
        snap("steer_06_touchpad_talkback_dark", dark = true) {
            TouchpadScreen(
                state = steerAllowed,
                onBack = {},
                onOpenTalkRemote = {},
                onSteering = { _, _ -> },
                onSpeedChanged = {},
                onNaturalScrollChanged = {},
                onRegisterReleaseHandler = {},
                forceTalkBackForPreview = true,
            )
        }
        snap("steer_07_talk_remote_large_text_dark", dark = true, fontScale = 2.0f) {
            PresentationScreen(
                state = steerAllowed,
                onBack = {},
                onOpenTouchpad = {},
                onSteering = { _, _ -> },
                onVolumeKeysChanged = {},
                onKeepScreenOnChanged = {},
                initialElapsedMs = 14L * 60_000L + 32_000L,
                initialRunning = false,
            )
        }
    }
}
