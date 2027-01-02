package org.vde.phone

import android.Manifest
import android.app.StatusBarManager
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Intent
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.WindowManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.ExternalPairGate
import org.vde.phone.model.LinkSafety
import org.vde.phone.model.PermissionKind
import org.vde.phone.model.PresentationRemote
import org.vde.phone.service.ClipboardTileService
import org.vde.phone.service.PhoneController
import org.vde.phone.service.PhoneService
import org.vde.phone.ui.screens.ExternalPairScreen
import org.vde.phone.ui.screens.FilesScreen
import org.vde.phone.ui.screens.HomeScreen
import org.vde.phone.ui.screens.PermissionRationaleScreen
import org.vde.phone.ui.screens.PermissionsScreen
import org.vde.phone.ui.screens.PresentationScreen
import org.vde.phone.ui.screens.ScanScreen
import org.vde.phone.ui.screens.TouchpadScreen
import org.vde.phone.ui.theme.VdeTheme

enum class ScreenRoute {
    SCAN,
    HOME,
    FILES,
    PERMISSIONS,
    PERMISSION_RATIONALE,
    TOUCHPAD,
    PRESENTATION,
}

class MainActivity : ComponentActivity() {
    private lateinit var controller: PhoneController
    private var currentRoute: ScreenRoute = ScreenRoute.HOME
    private var steeringReleaseHandler: (() -> Unit)? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        window.decorView.filterTouchesWhenObscured = true

        controller = (application as VdeApplication).controller
        controller.ensureStarted()
        handleIncomingIntent(intent)

        setContent {
            VdeTheme {
                VdeAppContent(
                    controller = controller,
                    onSecureFlagChanged = { secure ->
                        if (secure) {
                            window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
                        } else {
                            window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
                        }
                    },
                    onKeepScreenOnChanged = { keepOn ->
                        if (keepOn) {
                            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                        } else {
                            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                        }
                    },
                    onRouteChanged = { route -> currentRoute = route },
                    onRegisterReleaseHandler = { handler -> steeringReleaseHandler = handler },
                    onOpenAppSettings = { openAppSettings() },
                    onOpenNotificationListenerSettings = { openNotificationListenerSettings() },
                    onOpenAllFilesAccessSettings = { openAllFilesAccessSettings() },
                    onRequestAddTile = { requestAddClipboardTile() },
                    onOpenSafeLink = { url -> openSafeWebLink(url) },
                    onOpenContentUri = { uri, mime -> openContentUri(uri, mime) },
                    onReadClipboard = { readClipboardText() },
                )
            }
        }
    }

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        if (controller.state.value.pendingExternalPair != null &&
            ExternalPairGate.isTouchObscured(
                ev.flags,
                MotionEvent.FLAG_WINDOW_IS_OBSCURED,
                MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED,
            )
        ) {
            return true
        }

        return super.dispatchTouchEvent(ev)
    }

    override fun onStart() {
        super.onStart()
        val app = application as VdeApplication

        controller.refreshPermissions()
        app.mediaBridge.startLocalObservation()
        controller.setAttention(true)

        if (controller.state.value.computers.isNotEmpty()) {
            PhoneService.startIfAllowed(this)
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (handlePresentationVolumeKey(keyCode, event, isDown = true)) {
            return true
        }

        return super.onKeyDown(keyCode, event)
    }

    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
        if (handlePresentationVolumeKey(keyCode, event, isDown = false)) {
            return true
        }

        return super.onKeyUp(keyCode, event)
    }

    private fun handlePresentationVolumeKey(
        keyCode: Int,
        event: KeyEvent,
        isDown: Boolean,
    ): Boolean {
        if (currentRoute != ScreenRoute.PRESENTATION ||
            (keyCode != KeyEvent.KEYCODE_VOLUME_DOWN && keyCode != KeyEvent.KEYCODE_VOLUME_UP)
        ) {
            return false
        }

        val state = controller.state.value
        val computer = state.activeComputer ?: return false
        val canSteer = computer.isNear && computer.allows.contains(ComputerPower.STEER)

        if (!state.presentationVolumeKeys || !canSteer) {
            return false
        }

        if (isDown) {
            val action =
                PresentationRemote.volumeKeyAction(
                    isVolumeDown = keyCode == KeyEvent.KEYCODE_VOLUME_DOWN,
                    enabled = true,
                    canSteer = true,
                    repeatCount = event.repeatCount,
                )

            if (action != null) {
                window.decorView.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                controller.sendSteeringOutputs(
                    computer.id,
                    PresentationRemote.outputsFor(action),
                )
            }
        }

        return true
    }

    override fun onStop() {
        steeringReleaseHandler?.invoke()
        controller.setAttention(false)
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(incoming: Intent?) {
        if (incoming == null) {
            return
        }

        val action = incoming.action
        val data = incoming.dataString

        incoming.data = null
        incoming.replaceExtras(Bundle())
        setIntent(Intent(this, MainActivity::class.java))

        if (action == Intent.ACTION_VIEW &&
            !data.isNullOrBlank() &&
            data.startsWith("vde-phone:", ignoreCase = true)
        ) {
            controller.offerExternalPairCode(data)
        }
    }

    private fun readClipboardText(): String {
        val clipboard = getSystemService(ClipboardManager::class.java)
        val clip = clipboard?.primaryClip ?: return ""

        if (clip.itemCount == 0) {
            return ""
        }

        return clip.getItemAt(0).coerceToText(this)?.toString().orEmpty()
    }

    private fun openSafeWebLink(raw: String) {
        val safe = LinkSafety.parseOpenableWebLink(raw)

        if (safe == null) {
            controller.postSnackbar(getString(R.string.home_link_blocked))
            return
        }

        try {
            startActivity(Intent(Intent.ACTION_VIEW, safe.toUri()))
        } catch (_: Exception) {
        }
    }

    private fun openContentUri(uriString: String, mimeType: String?) {
        try {
            val viewIntent =
                Intent(Intent.ACTION_VIEW).apply {
                    setDataAndType(uriString.toUri(), mimeType ?: "*/*")
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }

            startActivity(viewIntent)
        } catch (_: Exception) {
        }
    }

    private fun openAppSettings() {
        val settingsIntent =
            Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.fromParts("package", packageName, null),
            )

        try {
            startActivity(settingsIntent)
        } catch (_: Exception) {
        }
    }

    private fun openNotificationListenerSettings() {
        try {
            startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
        } catch (_: Exception) {
        }
    }

    private fun openAllFilesAccessSettings() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val appIntent =
                Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    "package:$packageName".toUri(),
                )

            try {
                startActivity(appIntent)
                return
            } catch (_: Exception) {
            }

            try {
                startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
                return
            } catch (_: Exception) {
            }
        }

        openAppSettings()
    }

    private fun requestAddClipboardTile() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val statusBar = getSystemService(StatusBarManager::class.java)

            if (statusBar != null) {
                statusBar.requestAddTileService(
                    ComponentName(this, ClipboardTileService::class.java),
                    getString(R.string.tile_clipboard_label),
                    Icon.createWithResource(this, R.drawable.ic_tile_clipboard),
                    mainExecutor,
                ) { result ->
                    if (result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED ||
                        result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED
                    ) {
                        controller.markTileAdded()
                        Toast.makeText(this, R.string.tile_added, Toast.LENGTH_SHORT).show()
                    }
                }
                return
            }
        }

        Toast.makeText(this, R.string.tile_add_manual, Toast.LENGTH_LONG).show()
    }
}

@Composable
fun VdeAppContent(
    controller: PhoneController,
    onSecureFlagChanged: (Boolean) -> Unit,
    onKeepScreenOnChanged: (Boolean) -> Unit,
    onRouteChanged: (ScreenRoute) -> Unit,
    onRegisterReleaseHandler: ((() -> Unit)?) -> Unit,
    onOpenAppSettings: () -> Unit,
    onOpenNotificationListenerSettings: () -> Unit,
    onOpenAllFilesAccessSettings: () -> Unit,
    onRequestAddTile: () -> Unit,
    onOpenSafeLink: (String) -> Unit,
    onOpenContentUri: (String, String?) -> Unit,
    onReadClipboard: () -> String,
) {
    val state by controller.state.collectAsState()
    var route by remember {
        mutableStateOf(
            if (state.computers.isEmpty()) ScreenRoute.SCAN else ScreenRoute.HOME,
        )
    }
    var rationaleKind by remember { mutableStateOf(PermissionKind.LOCAL_NETWORK) }
    var permissionDenied by remember { mutableStateOf(false) }
    var hadComputers by remember { mutableStateOf(state.computers.isNotEmpty()) }
    var pendingReturnRoute by remember { mutableStateOf(ScreenRoute.HOME) }
    val snackbarHostState = remember { SnackbarHostState() }

    val filePicker =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
            if (uris.isNotEmpty()) {
                controller.sendUris(uris)
                route = ScreenRoute.FILES
            }
        }

    val runtimePermissionLauncher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            controller.refreshPermissions()
            if (granted) {
                permissionDenied = false
                route = pendingReturnRoute
            } else {
                permissionDenied = true
            }
        }

    val pendingExternal = state.pendingExternalPair

    DisposableEffect(pendingExternal != null) {
        onSecureFlagChanged(pendingExternal != null)
        onDispose {
            onSecureFlagChanged(false)
        }
    }

    LaunchedEffect(route) {
        onRouteChanged(route)
    }

    LaunchedEffect(state.computers.size) {
        val nowHasComputers = state.computers.isNotEmpty()

        if (!hadComputers && nowHasComputers && route == ScreenRoute.SCAN) {
            if (!state.localNetworkGranted && Build.VERSION.SDK_INT >= 37) {
                rationaleKind = PermissionKind.LOCAL_NETWORK
                pendingReturnRoute = ScreenRoute.HOME
                route = ScreenRoute.PERMISSION_RATIONALE
            } else {
                route = ScreenRoute.HOME
            }
        } else if (hadComputers && !nowHasComputers) {
            route = ScreenRoute.SCAN
        }

        hadComputers = nowHasComputers
    }

    LaunchedEffect(state.openFilesRequested) {
        if (state.openFilesRequested && state.computers.isNotEmpty()) {
            route = ScreenRoute.FILES
            controller.consumeOpenFilesRequest()
        }
    }

    LaunchedEffect(state.snackbarMessage) {
        val msg = state.snackbarMessage

        if (msg != null) {
            snackbarHostState.showSnackbar(msg)
            controller.consumeSnackbar()
        }
    }

    BackHandler(
        enabled =
            pendingExternal != null ||
                (route != ScreenRoute.HOME && !(route == ScreenRoute.SCAN && state.computers.isEmpty())),
    ) {
        if (pendingExternal != null) {
            controller.cancelExternalPair()
        } else {
            route = if (state.computers.isEmpty()) ScreenRoute.SCAN else ScreenRoute.HOME
        }
    }

    Box(modifier = Modifier.fillMaxSize()) {
        if (pendingExternal != null) {
            ExternalPairScreen(
                pending = pendingExternal,
                onPair = {
                    if (controller.confirmExternalPair()) {
                        route = ScreenRoute.SCAN
                    }
                },
                onCancel = { controller.cancelExternalPair() },
            )
        } else {
            when (route) {
                ScreenRoute.SCAN -> {
                    ScanScreen(
                        pairingState = state.pairingState,
                        canClose = state.computers.isNotEmpty(),
                        onClose = { route = ScreenRoute.HOME },
                        onCodeRead = { code, address -> controller.pairWithCode(code, address) },
                        onCancelPairing = { controller.cancelPairing() },
                        onOpenSettings = onOpenAppSettings,
                        keyLostNotice = state.keyLostNotice,
                        onDismissKeyLostNotice = { controller.dismissKeyLostNotice() },
                    )
                }

                ScreenRoute.PERMISSION_RATIONALE -> {
                    PermissionRationaleScreen(
                        kind = rationaleKind,
                        computerName = state.activeComputer?.name,
                        wasDenied = permissionDenied,
                        onContinue = {
                            when (rationaleKind) {
                                PermissionKind.NOTIFICATION_ACCESS -> {
                                    onOpenNotificationListenerSettings()
                                    route = pendingReturnRoute
                                }
                                PermissionKind.ALL_FILES_ACCESS -> {
                                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                                        onOpenAllFilesAccessSettings()
                                        route = pendingReturnRoute
                                    } else if (permissionDenied) {
                                        onOpenAppSettings()
                                    } else {
                                        runtimePermissionLauncher.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
                                    }
                                }
                                PermissionKind.LOCAL_NETWORK -> {
                                    if (permissionDenied) {
                                        onOpenAppSettings()
                                    } else if (Build.VERSION.SDK_INT >= 37) {
                                        runtimePermissionLauncher.launch("android.permission.ACCESS_LOCAL_NETWORK")
                                    } else {
                                        route = pendingReturnRoute
                                    }
                                }
                                PermissionKind.NOTIFICATIONS -> {
                                    if (permissionDenied) {
                                        onOpenAppSettings()
                                    } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                                        runtimePermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                                    } else {
                                        route = pendingReturnRoute
                                    }
                                }
                                PermissionKind.CAMERA -> {
                                    if (permissionDenied) {
                                        onOpenAppSettings()
                                    } else {
                                        runtimePermissionLauncher.launch(Manifest.permission.CAMERA)
                                    }
                                }
                            }
                        },
                        onNotNow = {
                            if (rationaleKind == PermissionKind.ALL_FILES_ACCESS) {
                                controller.clearPendingBrowseEnable()
                            }

                            permissionDenied = false
                            route = pendingReturnRoute
                        },
                    )
                }

                ScreenRoute.HOME -> {
                    HomeScreen(
                        state = state,
                        onSelectComputer = { controller.selectComputer(it) },
                        onAddComputer = {
                            controller.clearPairingError()
                            route = ScreenRoute.SCAN
                        },
                        onOpenPermissions = { route = ScreenRoute.PERMISSIONS },
                        onOpenFiles = { route = ScreenRoute.FILES },
                        onSendFiles = { filePicker.launch(arrayOf("*/*")) },
                        onSendClipboard = { controller.sendClipboardText(onReadClipboard()) },
                        onRingComputer = { controller.ringComputer() },
                        onOpenTouchpad = { route = ScreenRoute.TOUCHPAD },
                        onOpenTalkRemote = { route = ScreenRoute.PRESENTATION },
                        onStopIncomingRing = { controller.stopIncomingRing() },
                        onCopyFromComputer = { controller.copyToPhoneClipboard(it) },
                        onPlayerCommand = { cid, key, cmd -> controller.sendPlayerOrder(cid, key, cmd) },
                        onOpenLink = onOpenSafeLink,
                        onOpenContentUri = onOpenContentUri,
                        onCancelQueuedItem = { controller.cancelQueuedItem(it) },
                        onAddAddress = { cid, addr -> controller.addTypedPlace(cid, addr) },
                        onRequestNotificationAccess = {
                            rationaleKind = PermissionKind.NOTIFICATION_ACCESS
                            pendingReturnRoute = ScreenRoute.HOME
                            permissionDenied = false
                            route = ScreenRoute.PERMISSION_RATIONALE
                        },
                        onAddClipboardTile = onRequestAddTile,
                        onRequestLocalNetwork = {
                            rationaleKind = PermissionKind.LOCAL_NETWORK
                            pendingReturnRoute = ScreenRoute.HOME
                            permissionDenied = false
                            route = ScreenRoute.PERMISSION_RATIONALE
                        },
                    )
                }

                ScreenRoute.FILES -> {
                    FilesScreen(
                        state = state,
                        onBack = { route = ScreenRoute.HOME },
                        onPause = { controller.pauseTransfer(it) },
                        onCancel = { controller.cancelTransfer(it) },
                        onResumeQueued = { controller.resumeQueuedItem(it) },
                        onRetryFailed = { controller.retryFailedTransfer(it) },
                        onReorderQueued = { cid, from, to -> controller.reorderQueuedFiles(cid, from, to) },
                        onOpenCompleted = onOpenContentUri,
                    )
                }

                ScreenRoute.PERMISSIONS -> {
                    PermissionsScreen(
                        state = state,
                        onBack = { route = ScreenRoute.HOME },
                        onTogglePower = { cid, power, allowed ->
                            controller.setPowerAllowed(cid, power, allowed)
                        },
                        onTogglePauseDuringCalls = { enabled ->
                            controller.setPauseMediaDuringCalls(enabled)
                        },
                        onToggleBrowseFiles = { cid, allowed ->
                            if (!controller.toggleBrowseFiles(cid, allowed)) {
                                rationaleKind = PermissionKind.ALL_FILES_ACCESS
                                pendingReturnRoute = ScreenRoute.PERMISSIONS
                                permissionDenied = false
                                route = ScreenRoute.PERMISSION_RATIONALE
                            }
                        },
                        onRequestNotificationAccess = {
                            rationaleKind = PermissionKind.NOTIFICATION_ACCESS
                            pendingReturnRoute = ScreenRoute.PERMISSIONS
                            permissionDenied = false
                            route = ScreenRoute.PERMISSION_RATIONALE
                        },
                        onRenamePhone = { controller.renamePhone(it) },
                        onForgetComputer = { cid ->
                            controller.forgetComputer(cid)
                            route = ScreenRoute.HOME
                        },
                    )
                }

                ScreenRoute.TOUCHPAD -> {
                    TouchpadScreen(
                        state = state,
                        onBack = { route = ScreenRoute.HOME },
                        onOpenTalkRemote = { route = ScreenRoute.PRESENTATION },
                        onSteering = { cid, outputs -> controller.sendSteeringOutputs(cid, outputs) },
                        onSpeedChanged = { controller.setTouchpadSpeed(it) },
                        onNaturalScrollChanged = { controller.setTouchpadNaturalScroll(it) },
                        onRegisterReleaseHandler = onRegisterReleaseHandler,
                    )
                }

                ScreenRoute.PRESENTATION -> {
                    PresentationScreen(
                        state = state,
                        onBack = { route = ScreenRoute.HOME },
                        onOpenTouchpad = { route = ScreenRoute.TOUCHPAD },
                        onSteering = { cid, outputs -> controller.sendSteeringOutputs(cid, outputs) },
                        onVolumeKeysChanged = { controller.setPresentationVolumeKeys(it) },
                        onKeepScreenOnChanged = onKeepScreenOnChanged,
                    )
                }
            }
        }

        SnackbarHost(
            hostState = snackbarHostState,
            modifier =
                Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(16.dp),
        )
    }
}
