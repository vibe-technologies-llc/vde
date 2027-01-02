package org.vde.phone.ui.screens

import android.os.SystemClock
import android.view.HapticFeedbackConstants
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.ArrowForward
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.DarkMode
import androidx.compose.material.icons.outlined.PlayCircleOutline
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.TouchApp
import androidx.compose.material.icons.outlined.VolumeUp
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.vde.phone.R
import org.vde.phone.model.AppUiState
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.PresentationAction
import org.vde.phone.model.PresentationRemote
import org.vde.phone.model.SteeringOutput
import org.vde.phone.model.TalkClock
import org.vde.phone.ui.components.GroupedListRow

@Composable
fun PresentationScreen(
    state: AppUiState,
    onBack: () -> Unit,
    onOpenTouchpad: () -> Unit,
    onSteering: (String, List<SteeringOutput>) -> Unit,
    onVolumeKeysChanged: (Boolean) -> Unit,
    onKeepScreenOnChanged: (Boolean) -> Unit,
    initialElapsedMs: Long = 0L,
    initialRunning: Boolean = false,
) {
    val computer = state.activeComputer ?: return
    val canSteer = computer.isNear && computer.allows.contains(ComputerPower.STEER)
    val view = LocalView.current

    val clock = remember { TalkClock() }
    var isRunning by remember { mutableStateOf(initialRunning) }
    var shownElapsedMs by remember { mutableLongStateOf(initialElapsedMs) }
    var blackScreenOn by remember { mutableStateOf(false) }

    DisposableEffect(Unit) {
        onKeepScreenOnChanged(true)
        onDispose {
            onKeepScreenOnChanged(false)
        }
    }

    LaunchedEffect(isRunning) {
        if (isRunning) {
            if (!clock.isRunning()) {
                clock.start(SystemClock.elapsedRealtime())
            }

            while (isRunning) {
                shownElapsedMs = initialElapsedMs + clock.elapsedMs(SystemClock.elapsedRealtime())
                delay(250L)
            }
        }
    }

    fun fire(action: PresentationAction) {
        if (!canSteer) {
            return
        }

        view.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
        if (action == PresentationAction.BLACK_SCREEN) {
            blackScreenOn = !blackScreenOn
        } else if (action == PresentationAction.END) {
            blackScreenOn = false
        }

        onSteering(computer.id, PresentationRemote.outputsFor(action))
    }

    val formattedTime = PresentationRemote.formatElapsed(shownElapsedMs)
    val clockDesc = stringResource(R.string.talk_clock_desc, formattedTime)
    val isLargeText = LocalDensity.current.fontScale >= 1.4f

    Surface(
        modifier = Modifier.fillMaxSize().semantics { testTag = "presentation_screen" },
        color = MaterialTheme.colorScheme.surface,
    ) {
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
                        .widthIn(max = 600.dp)
                        .defaultMinSize(minHeight = 64.dp)
                        .padding(horizontal = 8.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                        contentDescription = stringResource(R.string.action_back),
                    )
                }

                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.talk_title),
                        style = MaterialTheme.typography.titleLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = computer.name,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                IconButton(
                    onClick = onOpenTouchpad,
                    modifier =
                        Modifier
                            .size(48.dp)
                            .clip(CircleShape)
                            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
                            .semantics { testTag = "presentation_touchpad_button" },
                ) {
                    Icon(
                        imageVector = Icons.Outlined.TouchApp,
                        contentDescription = stringResource(R.string.action_touchpad),
                        tint = MaterialTheme.colorScheme.onSurface,
                    )
                }
            }

            Column(
                modifier =
                    Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .widthIn(max = 600.dp)
                        .then(if (isLargeText) Modifier.verticalScroll(rememberScrollState()) else Modifier)
                        .padding(horizontal = 16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Surface(
                    shape = RoundedCornerShape(28.dp),
                    color = MaterialTheme.colorScheme.surfaceContainer,
                    modifier = Modifier.fillMaxWidth().semantics { testTag = "talk_clock_card" },
                ) {
                    val onToggleClock = {
                        val now = SystemClock.elapsedRealtime()

                        if (isRunning) {
                            clock.pause(now)
                            isRunning = false
                            shownElapsedMs = initialElapsedMs + clock.elapsedMs(now)
                        } else {
                            clock.start(now)
                            isRunning = true
                        }
                    }
                    val onResetClock = {
                        clock.reset()
                        isRunning = false
                        shownElapsedMs = 0L
                    }

                    if (isLargeText) {
                        Column(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 14.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                text = formattedTime,
                                style =
                                    MaterialTheme.typography.displaySmall.copy(
                                        fontFeatureSettings = "tnum",
                                    ),
                                color = MaterialTheme.colorScheme.onSurface,
                                maxLines = 1,
                                modifier = Modifier.semantics { contentDescription = clockDesc },
                            )
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                FilledTonalButton(
                                    onClick = onToggleClock,
                                    shape = RoundedCornerShape(20.dp),
                                    modifier = Modifier.weight(1f).defaultMinSize(minHeight = 48.dp),
                                ) {
                                    Icon(
                                        imageVector = if (isRunning) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                                        contentDescription = null,
                                        modifier = Modifier.size(20.dp),
                                    )
                                    Spacer(modifier = Modifier.width(6.dp))
                                    Text(
                                        stringResource(
                                            if (isRunning) R.string.action_pause else R.string.action_start,
                                        ),
                                    )
                                }

                                IconButton(
                                    onClick = onResetClock,
                                    modifier =
                                        Modifier
                                            .size(48.dp)
                                            .clip(CircleShape)
                                            .background(MaterialTheme.colorScheme.surfaceContainerHigh),
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.Refresh,
                                        contentDescription = stringResource(R.string.action_reset),
                                    )
                                }
                            }
                        }
                    } else {
                        Row(
                            modifier = Modifier.padding(horizontal = 20.dp, vertical = 14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                text = formattedTime,
                                style =
                                    MaterialTheme.typography.displaySmall.copy(
                                        fontFeatureSettings = "tnum",
                                    ),
                                color = MaterialTheme.colorScheme.onSurface,
                                maxLines = 1,
                                modifier =
                                    Modifier
                                        .weight(1f)
                                        .semantics { contentDescription = clockDesc },
                            )

                            FilledTonalButton(
                                onClick = onToggleClock,
                                shape = RoundedCornerShape(20.dp),
                                modifier = Modifier.defaultMinSize(minHeight = 48.dp),
                            ) {
                                Icon(
                                    imageVector = if (isRunning) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                                    contentDescription = null,
                                    modifier = Modifier.size(20.dp),
                                )
                                Spacer(modifier = Modifier.width(6.dp))
                                Text(
                                    stringResource(
                                        if (isRunning) R.string.action_pause else R.string.action_start,
                                    ),
                                )
                            }

                            IconButton(
                                onClick = onResetClock,
                                modifier =
                                    Modifier
                                        .size(48.dp)
                                        .clip(CircleShape)
                                        .background(MaterialTheme.colorScheme.surfaceContainerHigh),
                            ) {
                                Icon(
                                    imageVector = Icons.Outlined.Refresh,
                                    contentDescription = stringResource(R.string.action_reset),
                                )
                            }
                        }
                    }
                }

                if (!canSteer) {
                    SteerUnavailableCard(
                        computerName = computer.name,
                        isNear = computer.isNear,
                        modifier = if (isLargeText) Modifier.defaultMinSize(minHeight = 240.dp) else Modifier.weight(1f),
                    )
                } else {
                    Button(
                        onClick = { fire(PresentationAction.NEXT) },
                        shape = RoundedCornerShape(32.dp),
                        contentPadding = PaddingValues(24.dp),
                        modifier =
                            (if (isLargeText) Modifier.defaultMinSize(minHeight = 144.dp) else Modifier.weight(1.45f))
                                .fillMaxWidth()
                                .semantics { testTag = "talk_next_button" },
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Outlined.ArrowForward,
                                contentDescription = null,
                                modifier = Modifier.size(44.dp),
                            )
                            Text(
                                text = stringResource(R.string.talk_next),
                                style = MaterialTheme.typography.headlineSmall,
                                textAlign = TextAlign.Center,
                            )
                        }
                    }

                    FilledTonalButton(
                        onClick = { fire(PresentationAction.PREVIOUS) },
                        shape = RoundedCornerShape(28.dp),
                        contentPadding = PaddingValues(20.dp),
                        modifier =
                            (if (isLargeText) Modifier.defaultMinSize(minHeight = 88.dp) else Modifier.weight(0.95f))
                                .fillMaxWidth()
                                .semantics { testTag = "talk_previous_button" },
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                                contentDescription = null,
                                modifier = Modifier.size(28.dp),
                            )
                            Text(
                                text = stringResource(R.string.talk_previous),
                                style = MaterialTheme.typography.titleLarge,
                                textAlign = TextAlign.Center,
                            )
                        }
                    }

                    val blackBg =
                        if (blackScreenOn) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.surfaceContainerHigh
                        }
                    val blackFg =
                        if (blackScreenOn) {
                            MaterialTheme.colorScheme.onPrimary
                        } else {
                            MaterialTheme.colorScheme.onSurface
                        }

                    if (isLargeText) {
                        Column(
                            modifier = Modifier.fillMaxWidth(),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            PresentationSmallButton(
                                icon = Icons.Outlined.DarkMode,
                                label = stringResource(R.string.talk_black_screen),
                                containerColor = blackBg,
                                contentColor = blackFg,
                                onClick = { fire(PresentationAction.BLACK_SCREEN) },
                                modifier = Modifier.fillMaxWidth().semantics { testTag = "talk_black_button" },
                            )
                            PresentationSmallButton(
                                icon = Icons.Outlined.PlayCircleOutline,
                                label = stringResource(R.string.talk_start_here),
                                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                                contentColor = MaterialTheme.colorScheme.onSurface,
                                onClick = { fire(PresentationAction.START_FROM_HERE) },
                                modifier = Modifier.fillMaxWidth().semantics { testTag = "talk_start_button" },
                            )
                            PresentationSmallButton(
                                icon = Icons.Outlined.Close,
                                label = stringResource(R.string.talk_end),
                                containerColor = MaterialTheme.colorScheme.errorContainer,
                                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                                onClick = { fire(PresentationAction.END) },
                                modifier = Modifier.fillMaxWidth().semantics { testTag = "talk_end_button" },
                            )
                        }
                    } else {
                        Row(
                            modifier = Modifier.fillMaxWidth().height(IntrinsicSize.Max),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            PresentationSmallButton(
                                icon = Icons.Outlined.DarkMode,
                                label = stringResource(R.string.talk_black_screen),
                                containerColor = blackBg,
                                contentColor = blackFg,
                                onClick = { fire(PresentationAction.BLACK_SCREEN) },
                                modifier = Modifier.weight(1f).fillMaxHeight().semantics { testTag = "talk_black_button" },
                            )
                            PresentationSmallButton(
                                icon = Icons.Outlined.PlayCircleOutline,
                                label = stringResource(R.string.talk_start_here),
                                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                                contentColor = MaterialTheme.colorScheme.onSurface,
                                onClick = { fire(PresentationAction.START_FROM_HERE) },
                                modifier = Modifier.weight(1f).fillMaxHeight().semantics { testTag = "talk_start_button" },
                            )
                            PresentationSmallButton(
                                icon = Icons.Outlined.Close,
                                label = stringResource(R.string.talk_end),
                                containerColor = MaterialTheme.colorScheme.errorContainer,
                                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                                onClick = { fire(PresentationAction.END) },
                                modifier = Modifier.weight(0.85f).fillMaxHeight().semantics { testTag = "talk_end_button" },
                            )
                        }
                    }
                }

                GroupedListRow(
                    index = 0,
                    count = 1,
                    onClick = { onVolumeKeysChanged(!state.presentationVolumeKeys) },
                    modifier = Modifier.semantics { testTag = "talk_volume_keys_row" },
                ) {
                    Icon(
                        imageVector = Icons.Outlined.VolumeUp,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(24.dp),
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = stringResource(R.string.talk_volume_keys),
                            style = MaterialTheme.typography.bodyLarge,
                        )
                        Text(
                            text = stringResource(R.string.talk_volume_keys_desc),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(
                        checked = state.presentationVolumeKeys,
                        onCheckedChange = onVolumeKeysChanged,
                    )
                }

                Spacer(modifier = Modifier.height(12.dp))
            }
        }
    }
}

@Composable
private fun PresentationSmallButton(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    label: String,
    containerColor: androidx.compose.ui.graphics.Color,
    contentColor: androidx.compose.ui.graphics.Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(22.dp),
        color = containerColor,
        contentColor = contentColor,
        modifier = modifier.defaultMinSize(minHeight = 76.dp),
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 12.dp),
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    modifier = Modifier.size(24.dp),
                )
                Text(
                    text = label,
                    style = MaterialTheme.typography.labelMedium,
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
