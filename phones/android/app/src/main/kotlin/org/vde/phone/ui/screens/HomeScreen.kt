package org.vde.phone.ui.screens

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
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
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material.icons.outlined.AddBox
import androidx.compose.material.icons.outlined.ArrowDropDown
import androidx.compose.material.icons.outlined.Battery5Bar
import androidx.compose.material.icons.outlined.BatteryChargingFull
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.ContentCopy
import androidx.compose.material.icons.outlined.ContentPasteGo
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.PictureAsPdf
import androidx.compose.material.icons.outlined.PowerSettingsNew
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Slideshow
import androidx.compose.material.icons.outlined.SwapHoriz
import androidx.compose.material.icons.outlined.TouchApp
import androidx.compose.material.icons.outlined.UploadFile
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.text.DateFormat
import java.util.Date
import org.vde.phone.R
import org.vde.phone.model.ActivityEntry
import org.vde.phone.model.ActivityKind
import org.vde.phone.model.AppUiState
import org.vde.phone.model.ComputerUi
import org.vde.phone.model.Formatters
import org.vde.phone.model.HomeMode
import org.vde.phone.model.LinkSafety
import org.vde.phone.model.PageStateDecisions
import org.vde.phone.model.QueuedItem
import org.vde.phone.model.QueuedKind
import org.vde.phone.model.RemotePlayerState
import org.vde.phone.model.TransferDirection
import org.vde.phone.model.TransferStatus
import org.vde.phone.ui.components.GroupedListRow
import org.vde.phone.ui.components.ResponsivePageColumn
import org.vde.phone.ui.components.SectionHeading
import org.vde.phone.ui.components.SquircleIcon
import org.vde.phone.ui.components.WavyProgressBar
import vde.bridge.PlayerCommand

@Composable
fun HomeScreen(
    state: AppUiState,
    onSelectComputer: (String) -> Unit,
    onAddComputer: () -> Unit,
    onOpenPermissions: () -> Unit,
    onOpenFiles: () -> Unit,
    onSendFiles: () -> Unit,
    onSendClipboard: () -> Unit,
    onRingComputer: () -> Unit,
    onOpenTouchpad: () -> Unit = {},
    onOpenTalkRemote: () -> Unit = {},
    onStopIncomingRing: () -> Unit,
    onCopyFromComputer: (String) -> Unit,
    onPlayerCommand: (String, String, PlayerCommand) -> Unit,
    onOpenLink: (String) -> Unit,
    onOpenContentUri: (String, String?) -> Unit,
    onCancelQueuedItem: (String) -> Unit,
    onAddAddress: (String, String) -> Boolean,
    onRequestNotificationAccess: () -> Unit,
    onAddClipboardTile: () -> Unit,
    onRequestLocalNetwork: () -> Unit,
) {
    val computer = state.activeComputer ?: return
    val mode = PageStateDecisions.homeMode(state)
    var showAddressDialog by remember { mutableStateOf(false) }

    Surface(
        modifier = Modifier.fillMaxSize().semantics { testTag = "home_screen" },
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
            HomeTopBar(
                computer = computer,
                allComputers = state.computers,
                onSelectComputer = onSelectComputer,
                onAddComputer = onAddComputer,
                onOpenPermissions = onOpenPermissions,
            )

            ResponsivePageColumn(
                modifier = Modifier.weight(1f),
                verticalSpacing = 12.dp,
            ) {
                if (state.ringingFromComputerId != null) {
                    val ringingName =
                        state.computers.firstOrNull { it.id == state.ringingFromComputerId }?.name
                            ?: computer.name

                    RingingBanner(
                        computerName = ringingName,
                        onStop = onStopIncomingRing,
                    )
                }

                if (!state.localNetworkGranted) {
                    LocalNetworkBanner(
                        computerName = computer.name,
                        onAllow = onRequestLocalNetwork,
                    )
                }

                StatusHeroCard(
                    computer = computer,
                    recentlyPaired = PageStateDecisions.isRecentlyPaired(computer, System.currentTimeMillis()),
                )

                PrimaryActionsRow(
                    computer = computer,
                    isRingingComputer = state.ringingComputerId == computer.id,
                    onSendFiles = onSendFiles,
                    onSendClipboard = onSendClipboard,
                    onRingComputer = onRingComputer,
                )

                if (computer.isNear) {
                    ControlActionsRow(
                        onOpenTouchpad = onOpenTouchpad,
                        onOpenTalkRemote = onOpenTalkRemote,
                    )
                }

                when (mode) {
                    HomeMode.EMPTY -> {
                        EmptyHomeContent(
                            computerName = computer.name,
                            showNotificationsRow = PageStateDecisions.shouldShowNotificationSetupCard(state),
                            showTileRow = PageStateDecisions.shouldShowTileSetupCard(state),
                            onRequestNotificationAccess = onRequestNotificationAccess,
                            onAddClipboardTile = onAddClipboardTile,
                        )
                    }

                    HomeMode.CONNECTED -> {
                        val activeTransfer =
                            PageStateDecisions.transfersForActive(state)
                                .firstOrNull { it.status == TransferStatus.ACTIVE }

                        if (activeTransfer != null) {
                            ActiveTransferBanner(
                                title = activeTransfer.displayTitle,
                                percent = activeTransfer.percent,
                                onClick = onOpenFiles,
                            )
                        }

                        val player = state.playerByComputer[computer.id]

                        if (player != null) {
                            PlayingCard(
                                player = player,
                                onCommand = { cmd -> onPlayerCommand(computer.id, player.key, cmd) },
                            )
                        }

                        val copied = state.copiedByComputer[computer.id]

                        if (!copied.isNullOrEmpty()) {
                            CopiedSection(
                                computerName = computer.name,
                                text = copied,
                                onCopy = { onCopyFromComputer(copied) },
                            )
                        }

                        val latest = PageStateDecisions.latestForActive(state)
                        val hasTransfers = PageStateDecisions.transfersForActive(state).isNotEmpty()

                        if (latest.isNotEmpty() || hasTransfers) {
                            LatestSection(
                                computerName = computer.name,
                                entries = latest,
                                onSeeAllFiles = onOpenFiles,
                                onOpenLink = onOpenLink,
                                onOpenContentUri = onOpenContentUri,
                            )
                        }
                    }

                    HomeMode.AWAY -> {
                        AwayHomeContent(
                            computerName = computer.name,
                            waiting = PageStateDecisions.waitingForActive(state),
                            onCancelQueued = onCancelQueuedItem,
                            onTypeAddress = { showAddressDialog = true },
                        )
                    }
                }

                Spacer(modifier = Modifier.height(16.dp))
            }
        }
    }

    if (showAddressDialog) {
        TypeAddressDialog(
            computerName = computer.name,
            onDismiss = { showAddressDialog = false },
            onSave = { address ->
                if (onAddAddress(computer.id, address)) {
                    showAddressDialog = false
                    true
                } else {
                    false
                }
            },
        )
    }
}

@Composable
private fun HomeTopBar(
    computer: ComputerUi,
    allComputers: List<ComputerUi>,
    onSelectComputer: (String) -> Unit,
    onAddComputer: () -> Unit,
    onOpenPermissions: () -> Unit,
) {
    var menuExpanded by remember { mutableStateOf(false) }

    Row(
        modifier =
            Modifier
                .fillMaxWidth()
                .widthIn(max = 600.dp)
                .height(76.dp)
                .padding(start = 20.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(modifier = Modifier.weight(1f)) {
            Row(
                modifier =
                    Modifier
                        .clip(RoundedCornerShape(16.dp))
                        .clickable { menuExpanded = true }
                        .padding(end = 8.dp, top = 4.dp, bottom = 4.dp)
                        .semantics { testTag = "computer_switcher" },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = computer.name,
                    style = MaterialTheme.typography.headlineLarge,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Icon(
                    imageVector = Icons.Outlined.ArrowDropDown,
                    contentDescription = stringResource(R.string.home_switch_computer),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(28.dp),
                )
            }

            DropdownMenu(
                expanded = menuExpanded,
                onDismissRequest = { menuExpanded = false },
            ) {
                for (item in allComputers) {
                    DropdownMenuItem(
                        text = { Text(item.name) },
                        onClick = {
                            menuExpanded = false
                            onSelectComputer(item.id)
                        },
                    )
                }
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.action_add_computer)) },
                    onClick = {
                        menuExpanded = false
                        onAddComputer()
                    },
                )
            }
        }

        IconButton(
            onClick = onOpenPermissions,
            modifier =
                Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .background(MaterialTheme.colorScheme.surfaceContainerHigh)
                    .semantics { testTag = "settings_button" },
        ) {
            Icon(
                imageVector = Icons.Outlined.Settings,
                contentDescription = stringResource(R.string.action_settings),
                tint = MaterialTheme.colorScheme.onSurface,
            )
        }
    }
}

@Composable
private fun RingingBanner(
    computerName: String,
    onStop: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.errorContainer,
        contentColor = MaterialTheme.colorScheme.onErrorContainer,
        modifier = Modifier.fillMaxWidth().semantics { testTag = "ringing_banner" },
    ) {
        Row(
            modifier = Modifier.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(
                imageVector = Icons.Outlined.NotificationsActive,
                contentDescription = null,
                modifier = Modifier.size(24.dp),
            )
            Text(
                text = stringResource(R.string.home_ringing_title, computerName),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f),
            )
            Button(
                onClick = onStop,
                colors =
                    ButtonDefaults.buttonColors(
                        containerColor = MaterialTheme.colorScheme.error,
                        contentColor = MaterialTheme.colorScheme.onError,
                    ),
                modifier = Modifier.semantics { testTag = "stop_ringing_button" },
            ) {
                Text(stringResource(R.string.action_stop_ringing))
            }
        }
    }
}

@Composable
private fun LocalNetworkBanner(
    computerName: String,
    onAllow: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                text = stringResource(R.string.home_local_network_missing, computerName),
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.weight(1f),
            )
            Button(onClick = onAllow) {
                Text(stringResource(R.string.action_allow))
            }
        }
    }
}

@Composable
private fun StatusHeroCard(
    computer: ComputerUi,
    recentlyPaired: Boolean,
) {
    val containerColor =
        if (computer.isNear) {
            MaterialTheme.colorScheme.primaryContainer
        } else {
            MaterialTheme.colorScheme.surfaceContainer
        }
    val contentColor =
        if (computer.isNear) {
            MaterialTheme.colorScheme.onPrimaryContainer
        } else {
            MaterialTheme.colorScheme.onSurface
        }
    val avatarColor =
        if (computer.isNear) {
            MaterialTheme.colorScheme.primary
        } else {
            MaterialTheme.colorScheme.surfaceContainerHighest
        }
    val avatarTint =
        if (computer.isNear) {
            MaterialTheme.colorScheme.onPrimary
        } else {
            MaterialTheme.colorScheme.onSurface
        }
    val subtitle =
        if (computer.isNear) {
            when {
                recentlyPaired && computer.networkName == null ->
                    stringResource(R.string.status_paired_moment_ago)
                !computer.networkName.isNullOrBlank() -> computer.networkName
                recentlyPaired -> stringResource(R.string.status_paired_moment_ago)
                else -> stringResource(R.string.status_connected_local)
            }
        } else {
            val seenTime = computer.lastSeenMs?.let { formatClock(it) }

            when {
                seenTime != null && !computer.networkName.isNullOrBlank() ->
                    stringResource(R.string.status_last_seen_on, seenTime, computer.networkName)
                seenTime != null -> stringResource(R.string.status_last_seen, seenTime)
                else -> stringResource(R.string.status_never_seen)
            }
        }

    Surface(
        shape = RoundedCornerShape(28.dp),
        color = containerColor,
        contentColor = contentColor,
        modifier = Modifier.fillMaxWidth().semantics { testTag = "status_hero_card" },
    ) {
        Row(
            modifier = Modifier.padding(16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            SquircleIcon(
                size = 48.dp,
                cornerRadius = 18.dp,
                containerColor = avatarColor,
            ) {
                Icon(
                    imageVector = if (computer.isNear) Icons.Outlined.Computer else Icons.Outlined.CloudOff,
                    contentDescription = null,
                    tint = avatarTint,
                    modifier = Modifier.size(26.dp),
                )
            }

            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text =
                        stringResource(
                            if (computer.isNear) R.string.status_connected else R.string.status_away,
                        ),
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = subtitle,
                    style = MaterialTheme.typography.bodyMedium,
                    color =
                        if (computer.isNear) {
                            contentColor
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            val battery = computer.batteryPercent

            if (computer.isNear && battery != null) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Icon(
                        imageVector =
                            if (computer.batteryCharging) {
                                Icons.Outlined.BatteryChargingFull
                            } else {
                                Icons.Outlined.Battery5Bar
                            },
                        contentDescription = null,
                        modifier = Modifier.size(22.dp),
                    )
                    Text(
                        text = stringResource(R.string.status_battery, battery),
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

@Composable
private fun PrimaryActionsRow(
    computer: ComputerUi,
    isRingingComputer: Boolean,
    onSendFiles: () -> Unit,
    onSendClipboard: () -> Unit,
    onRingComputer: () -> Unit,
) {
    val largeText = LocalDensity.current.fontScale >= 1.4f

    if (largeText) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(
                onClick = onSendFiles,
                shape = RoundedCornerShape(28.dp),
                contentPadding = PaddingValues(horizontal = 20.dp, vertical = 14.dp),
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = 56.dp)
                        .semantics { testTag = "send_files_button" },
            ) {
                Icon(
                    imageVector = Icons.Outlined.UploadFile,
                    contentDescription = null,
                    modifier = Modifier.size(22.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.action_send_files),
                    style = MaterialTheme.typography.titleMedium,
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                FilledTonalButton(
                    onClick = onSendClipboard,
                    shape = RoundedCornerShape(28.dp),
                    contentPadding = PaddingValues(horizontal = 20.dp, vertical = 14.dp),
                    modifier =
                        Modifier
                            .weight(1f)
                            .defaultMinSize(minHeight = 56.dp)
                            .semantics { testTag = "send_clipboard_button" },
                ) {
                    Icon(
                        imageVector = Icons.Outlined.ContentPasteGo,
                        contentDescription = null,
                        modifier = Modifier.size(22.dp),
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                    Text(
                        text = stringResource(R.string.action_clipboard),
                        style = MaterialTheme.typography.titleMedium,
                    )
                }

                if (computer.isNear) {
                    RingActionButton(
                        isRingingComputer = isRingingComputer,
                        onRingComputer = onRingComputer,
                    )
                }
            }
        }
        return
    }

    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Button(
            onClick = onSendFiles,
            shape = RoundedCornerShape(28.dp),
            contentPadding = PaddingValues(horizontal = 16.dp),
            modifier =
                Modifier
                    .weight(if (computer.isNear) 1.5f else 1f)
                    .defaultMinSize(minHeight = 56.dp)
                    .semantics { testTag = "send_files_button" },
        ) {
            Icon(
                imageVector = Icons.Outlined.UploadFile,
                contentDescription = null,
                modifier = Modifier.size(22.dp),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = stringResource(R.string.action_send_files),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        FilledTonalButton(
            onClick = onSendClipboard,
            shape = RoundedCornerShape(28.dp),
            contentPadding = PaddingValues(horizontal = 14.dp),
            modifier =
                Modifier
                    .weight(if (computer.isNear) 1.35f else 1f)
                    .defaultMinSize(minHeight = 56.dp)
                    .semantics { testTag = "send_clipboard_button" },
        ) {
            Icon(
                imageVector = Icons.Outlined.ContentPasteGo,
                contentDescription = null,
                modifier = Modifier.size(22.dp),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = stringResource(R.string.action_clipboard),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        if (computer.isNear) {
            RingActionButton(
                isRingingComputer = isRingingComputer,
                onRingComputer = onRingComputer,
            )
        }
    }
}

@Composable
private fun ControlActionsRow(
    onOpenTouchpad: () -> Unit,
    onOpenTalkRemote: () -> Unit,
) {
    val largeText = LocalDensity.current.fontScale >= 1.4f

    if (largeText) {
        Column(
            modifier = Modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            FilledTonalButton(
                onClick = onOpenTouchpad,
                shape = RoundedCornerShape(24.dp),
                contentPadding = PaddingValues(horizontal = 20.dp, vertical = 14.dp),
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = 52.dp)
                        .semantics { testTag = "open_touchpad_button" },
            ) {
                Icon(
                    imageVector = Icons.Outlined.TouchApp,
                    contentDescription = null,
                    modifier = Modifier.size(22.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.action_touchpad),
                    style = MaterialTheme.typography.titleMedium,
                )
            }

            FilledTonalButton(
                onClick = onOpenTalkRemote,
                shape = RoundedCornerShape(24.dp),
                contentPadding = PaddingValues(horizontal = 20.dp, vertical = 14.dp),
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .defaultMinSize(minHeight = 52.dp)
                        .semantics { testTag = "open_talk_remote_button" },
            ) {
                Icon(
                    imageVector = Icons.Outlined.Slideshow,
                    contentDescription = null,
                    modifier = Modifier.size(22.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.action_talk_remote),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
        }
        return
    }

    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FilledTonalButton(
            onClick = onOpenTouchpad,
            shape = RoundedCornerShape(24.dp),
            contentPadding = PaddingValues(horizontal = 16.dp),
            modifier =
                Modifier
                    .weight(1f)
                    .defaultMinSize(minHeight = 52.dp)
                    .semantics { testTag = "open_touchpad_button" },
        ) {
            Icon(
                imageVector = Icons.Outlined.TouchApp,
                contentDescription = null,
                modifier = Modifier.size(22.dp),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = stringResource(R.string.action_touchpad),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        FilledTonalButton(
            onClick = onOpenTalkRemote,
            shape = RoundedCornerShape(24.dp),
            contentPadding = PaddingValues(horizontal = 16.dp),
            modifier =
                Modifier
                    .weight(1f)
                    .defaultMinSize(minHeight = 52.dp)
                    .semantics { testTag = "open_talk_remote_button" },
        ) {
            Icon(
                imageVector = Icons.Outlined.Slideshow,
                contentDescription = null,
                modifier = Modifier.size(22.dp),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = stringResource(R.string.action_talk_remote),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun RingActionButton(
    isRingingComputer: Boolean,
    onRingComputer: () -> Unit,
) {
    val bg =
        if (isRingingComputer) {
            MaterialTheme.colorScheme.primary
        } else {
            MaterialTheme.colorScheme.secondaryContainer
        }
    val fg =
        if (isRingingComputer) {
            MaterialTheme.colorScheme.onPrimary
        } else {
            MaterialTheme.colorScheme.onSecondaryContainer
        }

    Surface(
        onClick = onRingComputer,
        shape = RoundedCornerShape(20.dp),
        color = bg,
        contentColor = fg,
        modifier =
            Modifier
                .width(64.dp)
                .height(56.dp)
                .semantics { testTag = "ring_computer_button" },
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = Icons.Outlined.NotificationsActive,
                contentDescription = stringResource(R.string.action_ring),
                modifier = Modifier.size(24.dp),
            )
        }
    }
}

@Composable
private fun ActiveTransferBanner(
    title: String,
    percent: Int,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = Modifier.fillMaxWidth().semantics { testTag = "active_transfer_banner" },
    ) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.files_progress_percent, percent),
                    style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            WavyProgressBar(progress = percent / 100f)
        }
    }
}

@Composable
private fun PlayingCard(
    player: RemotePlayerState,
    onCommand: (PlayerCommand) -> Unit,
) {
    val artBitmap =
        remember(player.artBytes) {
            player.artBytes?.let { bytes ->
                runCatching { BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap() }
                    .getOrNull()
            }
        }

    Surface(
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = Modifier.fillMaxWidth().semantics { testTag = "playing_card" },
    ) {
        Column(modifier = Modifier.padding(16.dp)) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                if (artBitmap != null) {
                    Image(
                        bitmap = artBitmap,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)),
                    )
                } else {
                    SquircleIcon(
                        size = 56.dp,
                        cornerRadius = 16.dp,
                        containerColor = MaterialTheme.colorScheme.tertiaryContainer,
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.MusicNote,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onTertiaryContainer,
                            modifier = Modifier.size(28.dp),
                        )
                    }
                }

                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = player.title.ifBlank { player.name },
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (player.artist.isNotBlank()) {
                        Text(
                            text = player.artist,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                Surface(
                    onClick = { onCommand(PlayerCommand.PlayOrPause) },
                    shape = RoundedCornerShape(20.dp),
                    color = MaterialTheme.colorScheme.primary,
                    contentColor = MaterialTheme.colorScheme.onPrimary,
                    modifier =
                        Modifier
                            .size(56.dp)
                            .semantics { testTag = "player_play_pause_button" },
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(
                            imageVector = if (player.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                            contentDescription =
                                stringResource(
                                    if (player.isPlaying) R.string.action_pause else R.string.action_play,
                                ),
                            modifier = Modifier.size(28.dp),
                        )
                    }
                }
            }

            Spacer(modifier = Modifier.height(10.dp))

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                IconButton(
                    onClick = { onCommand(PlayerCommand.Previous) },
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        imageVector = Icons.Filled.SkipPrevious,
                        contentDescription = stringResource(R.string.action_previous),
                    )
                }

                WavyProgressBar(
                    progress = player.progressFraction,
                    modifier = Modifier.weight(1f),
                    onSeek =
                        player.lengthMs?.takeIf { it > 0L && player.canSeek }?.let { len ->
                            { fraction ->
                                onCommand(PlayerCommand.SeekTo((len * fraction).toULong()))
                            }
                        },
                )

                IconButton(
                    onClick = { onCommand(PlayerCommand.Next) },
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        imageVector = Icons.Filled.SkipNext,
                        contentDescription = stringResource(R.string.action_next),
                    )
                }
            }
        }
    }
}

@Composable
private fun CopiedSection(
    computerName: String,
    text: String,
    onCopy: () -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth().padding(top = 4.dp)) {
        SectionHeading(text = stringResource(R.string.home_copied_heading, computerName))

        Surface(
            shape = RoundedCornerShape(24.dp),
            color = MaterialTheme.colorScheme.surfaceContainer,
            modifier = Modifier.fillMaxWidth().semantics { testTag = "copied_card" },
        ) {
            Row(
                modifier = Modifier.padding(start = 16.dp, end = 12.dp, top = 14.dp, bottom = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    text = text,
                    style = MaterialTheme.typography.bodyLarge,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )

                FilledTonalButton(
                    onClick = onCopy,
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = PaddingValues(horizontal = 16.dp, vertical = 10.dp),
                    modifier = Modifier.defaultMinSize(minHeight = 40.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.ContentCopy,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(modifier = Modifier.width(6.dp))
                    Text(stringResource(R.string.action_copy))
                }
            }
        }

        Text(
            text = stringResource(R.string.home_clipboard_note),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(start = 4.dp, end = 4.dp, top = 8.dp),
        )
    }
}

@Composable
private fun LatestSection(
    computerName: String,
    entries: List<ActivityEntry>,
    onSeeAllFiles: () -> Unit,
    onOpenLink: (String) -> Unit,
    onOpenContentUri: (String, String?) -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth().padding(top = 4.dp)) {
        SectionHeading(
            text = stringResource(R.string.home_latest_heading),
            trailing = {
                TextButton(
                    onClick = onSeeAllFiles,
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                    modifier = Modifier.semantics { testTag = "open_files_button" },
                ) {
                    Text(stringResource(R.string.home_see_all_files))
                }
            },
        )

        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            entries.forEachIndexed { index, entry ->
                val title = formatActivityTitle(entry)
                val subtitle = formatActivitySubtitle(computerName, entry)
                val icon = activityIcon(entry)
                val onClick: (() -> Unit)? =
                    when {
                        entry.kind == ActivityKind.LINK && entry.openUrl != null -> {
                            { onOpenLink(entry.openUrl) }
                        }
                        entry.kind == ActivityKind.FILES && entry.contentUri != null -> {
                            { onOpenContentUri(entry.contentUri, entry.mimeType) }
                        }
                        entry.kind == ActivityKind.FILES -> onSeeAllFiles
                        else -> null
                    }

                GroupedListRow(
                    index = index,
                    count = entries.size,
                    onClick = onClick,
                ) {
                    SquircleIcon {
                        Icon(
                            imageVector = icon,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSecondaryContainer,
                            modifier = Modifier.size(22.dp),
                        )
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = title,
                            style = MaterialTheme.typography.bodyLarge,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = subtitle,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun EmptyHomeContent(
    computerName: String,
    showNotificationsRow: Boolean,
    showTileRow: Boolean,
    onRequestNotificationAccess: () -> Unit,
    onAddClipboardTile: () -> Unit,
) {
    Column(
        modifier =
            Modifier
                .fillMaxWidth()
                .padding(top = 48.dp, start = 24.dp, end = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        SquircleIcon(
            size = 96.dp,
            cornerRadius = 36.dp,
            containerColor = MaterialTheme.colorScheme.secondaryContainer,
        ) {
            Icon(
                imageVector = Icons.Outlined.SwapHoriz,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSecondaryContainer,
                modifier = Modifier.size(48.dp),
            )
        }

        Spacer(modifier = Modifier.height(4.dp))

        Text(
            text = stringResource(R.string.home_nothing_sent_title),
            style = MaterialTheme.typography.titleLarge,
            textAlign = TextAlign.Center,
        )

        Text(
            text = stringResource(R.string.home_nothing_sent_body, computerName),
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
    }

    val setupItems =
        buildList {
            if (showNotificationsRow) {
                add(Triple(Icons.Outlined.Notifications, stringResource(R.string.home_setup_notifications_title, computerName), stringResource(R.string.home_setup_notifications_body)) to onRequestNotificationAccess)
            }
            if (showTileRow) {
                add(Triple(Icons.Outlined.AddBox, stringResource(R.string.home_setup_tile_title), stringResource(R.string.home_setup_tile_body)) to onAddClipboardTile)
            }
        }

    if (setupItems.isNotEmpty()) {
        Spacer(modifier = Modifier.height(36.dp))
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            setupItems.forEachIndexed { index, (triple, action) ->
                val (icon, title, subtitle) = triple

                GroupedListRow(
                    index = index,
                    count = setupItems.size,
                    onClick = action,
                ) {
                    SquircleIcon {
                        Icon(
                            imageVector = icon,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSecondaryContainer,
                            modifier = Modifier.size(22.dp),
                        )
                    }
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = title,
                            style = MaterialTheme.typography.bodyLarge,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = subtitle,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Icon(
                        imageVector = Icons.Outlined.ChevronRight,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

@Composable
private fun AwayHomeContent(
    computerName: String,
    waiting: List<QueuedItem>,
    onCancelQueued: (String) -> Unit,
    onTypeAddress: () -> Unit,
) {
    Text(
        text = stringResource(R.string.home_away_queue_note, computerName),
        style = MaterialTheme.typography.bodyLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 4.dp, vertical = 4.dp),
    )

    if (waiting.isNotEmpty()) {
        Column(modifier = Modifier.fillMaxWidth()) {
            SectionHeading(text = stringResource(R.string.home_waiting_heading, computerName))
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                waiting.forEachIndexed { index, item ->
                    val (icon, title, subtitle) = describeQueuedItem(item)

                    GroupedListRow(index = index, count = waiting.size) {
                        SquircleIcon {
                            Icon(
                                imageVector = icon,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSecondaryContainer,
                                modifier = Modifier.size(22.dp),
                            )
                        }
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = title,
                                style = MaterialTheme.typography.bodyLarge,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = subtitle,
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        IconButton(onClick = { onCancelQueued(item.id) }) {
                            Icon(
                                imageVector = Icons.Outlined.Close,
                                contentDescription = stringResource(R.string.action_remove),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        }
    }

    Column(modifier = Modifier.fillMaxWidth().padding(top = 8.dp)) {
        SectionHeading(text = stringResource(R.string.home_if_not_back_heading))
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            GroupedListRow(index = 0, count = 2) {
                Icon(
                    imageVector = Icons.Outlined.PowerSettingsNew,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = stringResource(R.string.home_if_not_back_check, computerName),
                    style = MaterialTheme.typography.bodyLarge,
                    modifier = Modifier.weight(1f),
                )
            }
            GroupedListRow(
                index = 1,
                count = 2,
                onClick = onTypeAddress,
                modifier = Modifier.semantics { testTag = "away_type_address_row" },
            ) {
                Icon(
                    imageVector = Icons.Outlined.Keyboard,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = stringResource(R.string.home_type_address),
                    style = MaterialTheme.typography.bodyLarge,
                    modifier = Modifier.weight(1f),
                )
                Icon(
                    imageVector = Icons.Outlined.ChevronRight,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun TypeAddressDialog(
    computerName: String,
    onDismiss: () -> Unit,
    onSave: (String) -> Boolean,
) {
    var address by remember { mutableStateOf("") }
    var invalid by remember { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.manual_address_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = stringResource(R.string.manual_address_body, computerName),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                OutlinedTextField(
                    value = address,
                    onValueChange = {
                        address = it
                        invalid = false
                    },
                    placeholder = { Text(stringResource(R.string.manual_pair_address_placeholder)) },
                    isError = invalid,
                    supportingText =
                        if (invalid) {
                            { Text(stringResource(R.string.manual_address_invalid)) }
                        } else {
                            null
                        },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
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
                onClick = {
                    if (!onSave(address)) {
                        invalid = true
                    }
                },
            ) {
                Text(stringResource(R.string.manual_address_save))
            }
        },
    )
}

@Composable
private fun describeQueuedItem(item: QueuedItem): Triple<ImageVector, String, String> =
    when (val kind = item.kind) {
        is QueuedKind.Link ->
            Triple(
                Icons.Outlined.Link,
                LinkSafety.displayHostAndPath(kind.address),
                stringResource(R.string.home_link_kind),
            )
        is QueuedKind.Clipboard ->
            Triple(
                Icons.Outlined.ContentPasteGo,
                kind.text.lineSequence().firstOrNull()?.take(60) ?: kind.text,
                stringResource(R.string.home_clipboard_kind),
            )
        is QueuedKind.Files -> {
            val allPhotos =
                kind.files.isNotEmpty() && kind.files.all { it.mimeType?.startsWith("image/") == true }
            val title =
                when {
                    allPhotos && kind.files.size > 1 ->
                        pluralStringResource(R.plurals.photo_count, kind.files.size, kind.files.size)
                    kind.files.size == 1 -> kind.files.first().displayName
                    else -> pluralStringResource(R.plurals.file_count, kind.files.size, kind.files.size)
                }
            val icon = if (allPhotos) Icons.Outlined.Image else Icons.Outlined.Description

            Triple(icon, title, Formatters.formatBytes(item.totalBytes))
        }
    }

@Composable
private fun formatActivityTitle(entry: ActivityEntry): String =
    when {
        entry.kind == ActivityKind.FILES && entry.isAllPhotos && entry.itemCount > 1 ->
            pluralStringResource(R.plurals.photo_count, entry.itemCount, entry.itemCount)
        entry.kind == ActivityKind.FILES && entry.itemCount > 1 ->
            pluralStringResource(R.plurals.file_count, entry.itemCount, entry.itemCount)
        else -> entry.title
    }

@Composable
private fun formatActivitySubtitle(computerName: String, entry: ActivityEntry): String {
    val time = formatClock(entry.timestampMs)

    return when (entry.kind) {
        ActivityKind.FILES -> {
            val size = Formatters.formatBytes(entry.sizeBytes)

            if (entry.direction == TransferDirection.FROM_COMPUTER) {
                stringResource(R.string.home_from_computer, computerName, size, time)
            } else {
                stringResource(R.string.home_to_computer, computerName, size, time)
            }
        }
        ActivityKind.LINK, ActivityKind.CLIPBOARD -> {
            if (entry.direction == TransferDirection.FROM_COMPUTER) {
                stringResource(R.string.home_link_from_computer, computerName, time)
            } else {
                stringResource(R.string.home_link_to_computer, computerName, time)
            }
        }
    }
}

private fun activityIcon(entry: ActivityEntry): ImageVector =
    when (entry.kind) {
        ActivityKind.LINK -> Icons.Outlined.Link
        ActivityKind.CLIPBOARD -> Icons.Outlined.ContentPasteGo
        ActivityKind.FILES ->
            when {
                entry.isAllPhotos -> Icons.Outlined.Image
                entry.title.endsWith(".pdf", ignoreCase = true) -> Icons.Outlined.PictureAsPdf
                else -> Icons.Outlined.Description
            }
    }

@Composable
private fun formatClock(timestampMs: Long): String {
    val context = LocalContext.current

    return remember(timestampMs, context) {
        val format: DateFormat = android.text.format.DateFormat.getTimeFormat(context)

        format.format(Date(timestampMs))
    }
}
