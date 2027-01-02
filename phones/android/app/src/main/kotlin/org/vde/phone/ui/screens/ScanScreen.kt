package org.vde.phone.ui.screens

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.FlashlightOff
import androidx.compose.material.icons.outlined.FlashlightOn
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.TimerOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.util.concurrent.Executors
import org.vde.phone.R
import org.vde.phone.model.PairingErrorKind
import org.vde.phone.model.PairingState
import org.vde.phone.service.QrCodeDecoder
import org.vde.phone.ui.theme.LocalVdeDarkTheme
import org.vde.phone.ui.theme.setSystemBarLightIcons

@Composable
fun ScanScreen(
    pairingState: PairingState,
    canClose: Boolean,
    onClose: () -> Unit,
    onCodeRead: (String, String?) -> Unit,
    onCancelPairing: () -> Unit,
    onOpenSettings: () -> Unit,
    keyLostNotice: Boolean = false,
    onDismissKeyLostNotice: () -> Unit = {},
    cameraEnabled: Boolean = true,
) {
    val context = LocalContext.current
    val view = LocalView.current
    val darkTheme = LocalVdeDarkTheme.current

    if (!view.isInEditMode) {
        DisposableEffect(darkTheme, view) {
            setSystemBarLightIcons(context, view, lightBackground = false)
            onDispose {
                setSystemBarLightIcons(context, view, lightBackground = !darkTheme)
            }
        }
    }
    var hasCameraPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    var cameraDenied by remember { mutableStateOf(false) }
    var torchEnabled by remember { mutableStateOf(false) }
    var activeCamera by remember { mutableStateOf<Camera?>(null) }
    var showManualDialog by remember { mutableStateOf(false) }

    val cameraLauncher =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            hasCameraPermission = granted
            cameraDenied = !granted
        }

    val isError = pairingState is PairingState.Failed
    val reticleColor = if (isError) Color(0xFFFFB4AB) else Color.White

    Box(
        modifier =
            Modifier
                .fillMaxSize()
                .background(Color(0xFF1A1612))
                .semantics { testTag = "scan_screen" },
    ) {
        if (cameraEnabled && hasCameraPermission) {
            CameraScannerPreview(
                torchEnabled = torchEnabled,
                onCameraReady = { activeCamera = it },
                onQrDetected = { code ->
                    if (pairingState !is PairingState.Connecting) {
                        onCodeRead(code, null)
                    }
                },
            )
        }

        Box(
            modifier =
                Modifier
                    .fillMaxSize()
                    .background(
                        Brush.verticalGradient(
                            0.0f to Color(0x99000000),
                            0.26f to Color(0x00000000),
                            0.60f to Color(0x00000000),
                            1.0f to Color(0xBB000000),
                        ),
                    ),
        )

        Column(
            modifier =
                Modifier
                    .fillMaxSize()
                    .statusBarsPadding()
                    .navigationBarsPadding(),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Row(
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .height(64.dp)
                        .padding(horizontal = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (canClose) {
                    IconButton(
                        onClick = {
                            onCancelPairing()
                            onClose()
                        },
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Close,
                            contentDescription = stringResource(R.string.action_close),
                            tint = Color.White,
                        )
                    }
                } else {
                    Spacer(modifier = Modifier.size(48.dp))
                }

                Spacer(modifier = Modifier.weight(1f))

                IconButton(
                    onClick = {
                        torchEnabled = !torchEnabled
                        runCatching { activeCamera?.cameraControl?.enableTorch(torchEnabled) }
                    },
                    modifier =
                        Modifier
                            .size(48.dp)
                            .clip(CircleShape)
                            .background(Color(0x66000000)),
                ) {
                    Icon(
                        imageVector =
                            if (torchEnabled) Icons.Outlined.FlashlightOff else Icons.Outlined.FlashlightOn,
                        contentDescription =
                            stringResource(
                                if (torchEnabled) R.string.scan_flashlight_off else R.string.scan_flashlight_on,
                            ),
                        tint = Color.White,
                    )
                }
            }

            Text(
                text = stringResource(R.string.scan_title),
                color = Color.White,
                fontSize = 28.sp,
                lineHeight = 36.sp,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(horizontal = 32.dp, vertical = 6.dp),
            )

            Box(
                modifier =
                    Modifier
                        .weight(1f)
                        .fillMaxWidth(),
                contentAlignment = Alignment.Center,
            ) {
                ViewfinderCorners(
                    color = reticleColor,
                    modifier = Modifier.size(232.dp),
                )

                if (cameraEnabled && !hasCameraPermission) {
                    Surface(
                        shape = RoundedCornerShape(24.dp),
                        color = MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.94f),
                        modifier =
                            Modifier
                                .widthIn(max = 320.dp)
                                .padding(horizontal = 24.dp),
                    ) {
                        Column(
                            modifier = Modifier.padding(20.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.scan_camera_needed_title),
                                style = MaterialTheme.typography.titleMedium,
                                textAlign = TextAlign.Center,
                            )
                            Text(
                                text =
                                    stringResource(
                                        if (cameraDenied) R.string.scan_camera_denied else R.string.scan_camera_needed_body,
                                    ),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                            )
                            Button(
                                onClick = {
                                    if (cameraDenied) {
                                        onOpenSettings()
                                    } else {
                                        cameraLauncher.launch(Manifest.permission.CAMERA)
                                    }
                                },
                            ) {
                                Text(
                                    stringResource(
                                        if (cameraDenied) R.string.action_open_settings else R.string.action_continue,
                                    ),
                                )
                            }
                        }
                    }
                }
            }

            Column(
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .widthIn(max = 520.dp)
                        .padding(horizontal = 16.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                if (keyLostNotice) {
                    Surface(
                        shape = RoundedCornerShape(24.dp),
                        color = MaterialTheme.colorScheme.errorContainer,
                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                        modifier =
                            Modifier
                                .fillMaxWidth()
                                .padding(bottom = 12.dp)
                                .semantics { testTag = "key_lost_notice_card" },
                    ) {
                        Row(
                            modifier = Modifier.padding(16.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.keystore_lost_notice),
                                style = MaterialTheme.typography.bodyMedium,
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(onClick = onDismissKeyLostNotice) {
                                Text(
                                    text = stringResource(R.string.action_close),
                                    color = MaterialTheme.colorScheme.onErrorContainer,
                                )
                            }
                        }
                    }
                }

                ScanStatusCard(pairingState = pairingState)

                Spacer(modifier = Modifier.height(12.dp))

                Button(
                    onClick = { showManualDialog = true },
                    shape = RoundedCornerShape(20.dp),
                    colors =
                        ButtonDefaults.buttonColors(
                            containerColor = Color(0x26FFFFFF),
                            contentColor = Color.White,
                        ),
                    modifier =
                        Modifier
                            .height(44.dp)
                            .semantics { testTag = "type_address_instead_button" },
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Keyboard,
                        contentDescription = null,
                        modifier = Modifier.size(20.dp),
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                    Text(stringResource(R.string.scan_type_address))
                }

                Spacer(modifier = Modifier.height(16.dp))
            }
        }
    }

    if (showManualDialog) {
        ManualPairDialog(
            onDismiss = { showManualDialog = false },
            onConnect = { code, address ->
                showManualDialog = false
                onCodeRead(code, address.ifBlank { null })
            },
        )
    }
}

@Composable
private fun ScanStatusCard(pairingState: PairingState) {
    when (pairingState) {
        is PairingState.Idle -> {
            Surface(
                shape = RoundedCornerShape(24.dp),
                color = MaterialTheme.colorScheme.surfaceContainer,
                contentColor = MaterialTheme.colorScheme.onSurface,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Computer,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.size(24.dp),
                    )
                    Text(
                        text = stringResource(R.string.scan_hint),
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
            }
        }

        is PairingState.Connecting -> {
            Surface(
                shape = RoundedCornerShape(24.dp),
                color = MaterialTheme.colorScheme.primaryContainer,
                contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    modifier = Modifier.padding(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(24.dp),
                        strokeWidth = 3.dp,
                        color = MaterialTheme.colorScheme.onPrimaryContainer,
                    )
                    Text(
                        text =
                            if (!pairingState.computerName.isNullOrBlank()) {
                                stringResource(R.string.scan_pairing_in_progress, pairingState.computerName)
                            } else {
                                stringResource(R.string.scan_pairing_in_progress_unnamed)
                            },
                        style = MaterialTheme.typography.titleMedium,
                    )
                }
            }
        }

        is PairingState.Failed -> {
            val (titleRes, bodyRes) =
                when (pairingState.error) {
                    PairingErrorKind.CODE_TOO_OLD ->
                        R.string.scan_code_too_old_title to R.string.scan_code_too_old_body
                    PairingErrorKind.CODE_USED ->
                        R.string.scan_code_used_title to R.string.scan_code_used_body
                    PairingErrorKind.WRONG_CODE ->
                        R.string.scan_code_wrong_title to R.string.scan_code_wrong_body
                    PairingErrorKind.UNREACHABLE ->
                        R.string.scan_unreachable_title to R.string.scan_unreachable_body
                    PairingErrorKind.OTHER_COMPUTER ->
                        R.string.scan_other_computer_title to R.string.scan_other_computer_body
                    PairingErrorKind.COMPUTER_TOO_OLD ->
                        R.string.scan_computer_too_old_title to R.string.scan_computer_too_old_body
                    PairingErrorKind.PHONE_TOO_OLD ->
                        R.string.scan_phone_too_old_title to R.string.scan_phone_too_old_body
                    PairingErrorKind.TOO_MANY_KNOWN ->
                        R.string.scan_too_many_title to R.string.scan_too_many_body
                }

            Surface(
                shape = RoundedCornerShape(24.dp),
                color = MaterialTheme.colorScheme.errorContainer,
                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                modifier = Modifier.fillMaxWidth().semantics { testTag = "scan_error_card" },
            ) {
                Row(
                    modifier = Modifier.padding(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Icon(
                        imageVector = Icons.Outlined.TimerOff,
                        contentDescription = null,
                        modifier = Modifier.size(24.dp),
                    )
                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(
                            text = stringResource(titleRes),
                            style = MaterialTheme.typography.titleMedium,
                        )
                        Text(
                            text = stringResource(bodyRes),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun ViewfinderCorners(
    color: Color,
    modifier: Modifier = Modifier,
) {
    Canvas(modifier = modifier) {
        val stroke = 4.dp.toPx()
        val corner = 26.dp.toPx()
        val arm = 48.dp.toPx()
        val w = size.width
        val h = size.height
        val inset = stroke / 2f
        val style = Stroke(width = stroke, cap = StrokeCap.Round)

        val topLeft =
            Path().apply {
                moveTo(inset, arm)
                lineTo(inset, corner)
                quadraticTo(inset, inset, corner, inset)
                lineTo(arm, inset)
            }
        val topRight =
            Path().apply {
                moveTo(w - arm, inset)
                lineTo(w - corner, inset)
                quadraticTo(w - inset, inset, w - inset, corner)
                lineTo(w - inset, arm)
            }
        val bottomLeft =
            Path().apply {
                moveTo(inset, h - arm)
                lineTo(inset, h - corner)
                quadraticTo(inset, h - inset, corner, h - inset)
                lineTo(arm, h - inset)
            }
        val bottomRight =
            Path().apply {
                moveTo(w - arm, h - inset)
                lineTo(w - corner, h - inset)
                quadraticTo(w - inset, h - inset, w - inset, h - corner)
                lineTo(w - inset, h - arm)
            }

        drawPath(topLeft, color, style = style)
        drawPath(topRight, color, style = style)
        drawPath(bottomLeft, color, style = style)
        drawPath(bottomRight, color, style = style)
    }
}

@Composable
private fun CameraScannerPreview(
    torchEnabled: Boolean,
    onCameraReady: (Camera?) -> Unit,
    onQrDetected: (String) -> Unit,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val decoder = remember { QrCodeDecoder() }
    val executor = remember { Executors.newSingleThreadExecutor() }

    DisposableEffect(Unit) {
        onDispose {
            executor.shutdown()
        }
    }

    AndroidView(
        modifier = Modifier.fillMaxSize(),
        factory = { ctx ->
            val previewView = PreviewView(ctx)
            val future = ProcessCameraProvider.getInstance(ctx)

            future.addListener(
                {
                    runCatching {
                        val provider = future.get()
                        val preview =
                            Preview.Builder().build().apply {
                                surfaceProvider = previewView.surfaceProvider
                            }
                        val analysis =
                            ImageAnalysis.Builder()
                                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                                .build()

                        analysis.setAnalyzer(executor) { proxy ->
                            try {
                                val decoded = decoder.decodeImageProxy(proxy)

                                if (decoded != null && decoded.startsWith("vde-phone:", ignoreCase = true)) {
                                    previewView.post { onQrDetected(decoded) }
                                }
                            } finally {
                                proxy.close()
                            }
                        }

                        provider.unbindAll()
                        val camera =
                            provider.bindToLifecycle(
                                lifecycleOwner,
                                CameraSelector.DEFAULT_BACK_CAMERA,
                                preview,
                                analysis,
                            )

                        camera.cameraControl.enableTorch(torchEnabled)
                        onCameraReady(camera)
                    }
                },
                ContextCompat.getMainExecutor(ctx),
            )
            previewView
        },
    )
}

@Composable
private fun ManualPairDialog(
    onDismiss: () -> Unit,
    onConnect: (String, String) -> Unit,
) {
    var codeText by remember { mutableStateOf("") }
    var addressText by remember { mutableStateOf("") }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.manual_pair_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(
                    value = codeText,
                    onValueChange = { codeText = it },
                    label = { Text(stringResource(R.string.manual_pair_code_label)) },
                    placeholder = { Text(stringResource(R.string.manual_pair_code_placeholder)) },
                    singleLine = true,
                    modifier =
                        Modifier
                            .fillMaxWidth()
                            .semantics { testTag = "manual_pair_code_input" },
                )
                OutlinedTextField(
                    value = addressText,
                    onValueChange = { addressText = it },
                    label = { Text(stringResource(R.string.manual_pair_address_label)) },
                    placeholder = { Text(stringResource(R.string.manual_pair_address_placeholder)) },
                    singleLine = true,
                    modifier =
                        Modifier
                            .fillMaxWidth()
                            .semantics { testTag = "manual_pair_address_input" },
                )
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
        confirmButton = {
            Button(
                onClick = { onConnect(codeText, addressText) },
                enabled = codeText.isNotBlank(),
                modifier = Modifier.semantics { testTag = "manual_pair_connect_button" },
            ) {
                Text(stringResource(R.string.manual_pair_connect))
            }
        },
    )
}
