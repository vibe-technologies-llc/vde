package org.vde.phone.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Battery5Bar
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.LinkOff
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.outlined.PhoneInTalk
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.vde.phone.R
import org.vde.phone.model.AppUiState
import org.vde.phone.model.ComputerPower
import org.vde.phone.ui.components.GroupedListRow
import org.vde.phone.ui.components.ResponsivePageColumn

@Composable
fun PermissionsScreen(
    state: AppUiState,
    onBack: () -> Unit,
    onTogglePower: (String, ComputerPower, Boolean) -> Unit,
    onTogglePauseDuringCalls: (Boolean) -> Unit,
    onToggleBrowseFiles: (String, Boolean) -> Unit = { _, _ -> },
    onRequestNotificationAccess: () -> Unit,
    onRenamePhone: (String) -> Unit,
    onForgetComputer: (String) -> Unit,
) {
    val computer = state.activeComputer ?: return
    var showRenameDialog by remember { mutableStateOf(false) }
    var showForgetDialog by remember { mutableStateOf(false) }

    Surface(
        modifier = Modifier.fillMaxSize().semantics { testTag = "permissions_screen" },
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
            Column(
                modifier = Modifier.fillMaxWidth().widthIn(max = 600.dp),
            ) {
                Row(
                    modifier = Modifier.height(56.dp).padding(horizontal = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                            contentDescription = stringResource(R.string.action_back),
                        )
                    }
                }
                Text(
                    text = stringResource(R.string.permissions_title, computer.name),
                    style = MaterialTheme.typography.headlineLarge,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 16.dp),
                )
            }

            ResponsivePageColumn(
                modifier = Modifier.weight(1f),
                verticalSpacing = 0.dp,
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    PermissionToggleRow(
                        index = 0,
                        count = 7,
                        icon = Icons.Outlined.Download,
                        title = stringResource(R.string.permissions_send_files),
                        description = stringResource(R.string.permissions_send_files_desc),
                        checked = computer.may.contains(ComputerPower.SEND_FILES),
                        onCheckedChange = {
                            onTogglePower(computer.id, ComputerPower.SEND_FILES, it)
                        },
                    )
                    PermissionToggleRow(
                        index = 1,
                        count = 7,
                        icon = Icons.Outlined.FolderOpen,
                        title = stringResource(R.string.permissions_browse_files),
                        description =
                            stringResource(
                                if (state.allFilesAccessGranted) {
                                    R.string.permissions_browse_files_desc_granted
                                } else {
                                    R.string.permissions_browse_files_desc_ungranted
                                },
                            ),
                        checked =
                            state.allFilesAccessGranted &&
                                computer.may.contains(ComputerPower.BROWSE_FILES),
                        onCheckedChange = {
                            onToggleBrowseFiles(computer.id, it)
                        },
                    )
                    PermissionToggleRow(
                        index = 2,
                        count = 7,
                        icon = Icons.Outlined.MusicNote,
                        title = stringResource(R.string.permissions_control_playing),
                        description = null,
                        checked = computer.may.contains(ComputerPower.CONTROL_PLAYING),
                        onCheckedChange = {
                            onTogglePower(computer.id, ComputerPower.CONTROL_PLAYING, it)
                        },
                    )
                    PermissionToggleRow(
                        index = 3,
                        count = 7,
                        icon = Icons.Outlined.NotificationsActive,
                        title = stringResource(R.string.permissions_ring),
                        description = stringResource(R.string.permissions_ring_desc),
                        checked = computer.may.contains(ComputerPower.RING),
                        onCheckedChange = {
                            onTogglePower(computer.id, ComputerPower.RING, it)
                        },
                    )
                    PermissionToggleRow(
                        index = 4,
                        count = 7,
                        icon = Icons.Outlined.Battery5Bar,
                        title = stringResource(R.string.permissions_battery),
                        description = null,
                        checked = computer.may.contains(ComputerPower.SHOW_BATTERY),
                        onCheckedChange = {
                            onTogglePower(computer.id, ComputerPower.SHOW_BATTERY, it)
                        },
                    )
                    if (state.callDetectionSupported) {
                        PermissionToggleRow(
                            index = 5,
                            count = 7,
                            icon = Icons.Outlined.PhoneInTalk,
                            title = stringResource(R.string.permissions_pause_for_calls),
                            description = stringResource(R.string.permissions_pause_for_calls_desc),
                            checked = state.pauseMediaDuringCalls,
                            onCheckedChange = onTogglePauseDuringCalls,
                        )
                    } else {
                        GroupedListRow(index = 5, count = 7) {
                            Icon(
                                imageVector = Icons.Outlined.PhoneInTalk,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(24.dp),
                            )
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = stringResource(R.string.permissions_pause_for_calls),
                                    style = MaterialTheme.typography.bodyLarge,
                                )
                                Text(
                                    text = stringResource(R.string.permissions_pause_for_calls_unsupported),
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    }
                    GroupedListRow(index = 6, count = 7) {
                        Icon(
                            imageVector = Icons.Outlined.Notifications,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(24.dp),
                        )
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = stringResource(R.string.permissions_notices),
                                style = MaterialTheme.typography.bodyLarge,
                            )
                            Text(
                                text =
                                    stringResource(
                                        if (state.notificationAccessGranted) {
                                            R.string.permissions_notices_desc_granted
                                        } else {
                                            R.string.permissions_notices_desc_ungranted
                                        },
                                    ),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        if (state.notificationAccessGranted) {
                            ExpressiveSwitch(
                                checked = computer.may.contains(ComputerPower.SHOW_NOTICES),
                                onCheckedChange = {
                                    onTogglePower(computer.id, ComputerPower.SHOW_NOTICES, it)
                                },
                            )
                        } else {
                            FilledTonalButton(
                                onClick = onRequestNotificationAccess,
                                shape = RoundedCornerShape(20.dp),
                                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 10.dp),
                            ) {
                                Text(stringResource(R.string.action_allow))
                            }
                        }
                    }
                }

                Text(
                    text = stringResource(R.string.permissions_privacy_note, computer.name),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 4.dp, end = 4.dp, top = 12.dp, bottom = 20.dp),
                )

                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    GroupedListRow(
                        index = 0,
                        count = 2,
                        onClick = { showRenameDialog = true },
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Edit,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(24.dp),
                        )
                        Text(
                            text = stringResource(R.string.permissions_phone_name),
                            style = MaterialTheme.typography.bodyLarge,
                            modifier = Modifier.weight(1f),
                        )
                        Text(
                            text = state.phoneName,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }

                    GroupedListRow(
                        index = 1,
                        count = 2,
                        onClick = { showForgetDialog = true },
                        modifier = Modifier.semantics { testTag = "forget_computer_row" },
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.LinkOff,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.error,
                            modifier = Modifier.size(24.dp),
                        )
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = stringResource(R.string.permissions_forget, computer.name),
                                style = MaterialTheme.typography.bodyLarge,
                                color = MaterialTheme.colorScheme.error,
                            )
                            Text(
                                text = stringResource(R.string.permissions_forget_desc),
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                    }
                }

                Spacer(modifier = Modifier.height(16.dp))
            }
        }
    }

    if (showRenameDialog) {
        RenamePhoneDialog(
            currentName = state.phoneName,
            onDismiss = { showRenameDialog = false },
            onSave = { name ->
                showRenameDialog = false
                onRenamePhone(name)
            },
        )
    }

    if (showForgetDialog) {
        AlertDialog(
            onDismissRequest = { showForgetDialog = false },
            title = { Text(stringResource(R.string.permissions_forget_confirm_title, computer.name)) },
            text = { Text(stringResource(R.string.permissions_forget_confirm_body, computer.name)) },
            dismissButton = {
                TextButton(onClick = { showForgetDialog = false }) {
                    Text(stringResource(R.string.action_cancel))
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        showForgetDialog = false
                        onForgetComputer(computer.id)
                    },
                    colors =
                        ButtonDefaults.buttonColors(
                            containerColor = MaterialTheme.colorScheme.error,
                            contentColor = MaterialTheme.colorScheme.onError,
                        ),
                ) {
                    Text(stringResource(R.string.permissions_forget_confirm_action))
                }
            },
        )
    }
}

@Composable
private fun PermissionToggleRow(
    index: Int,
    count: Int,
    icon: ImageVector,
    title: String,
    description: String?,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    GroupedListRow(
        index = index,
        count = count,
        onClick = { onCheckedChange(!checked) },
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(24.dp),
        )
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyLarge,
            )
            if (!description.isNullOrBlank()) {
                Text(
                    text = description,
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        ExpressiveSwitch(
            checked = checked,
            onCheckedChange = onCheckedChange,
        )
    }
}

@Composable
private fun ExpressiveSwitch(
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Switch(
        checked = checked,
        onCheckedChange = onCheckedChange,
        thumbContent =
            if (checked) {
                {
                    Icon(
                        imageVector = Icons.Outlined.Check,
                        contentDescription = null,
                        modifier = Modifier.size(SwitchDefaults.IconSize),
                    )
                }
            } else {
                null
            },
    )
}

@Composable
private fun RenamePhoneDialog(
    currentName: String,
    onDismiss: () -> Unit,
    onSave: (String) -> Unit,
) {
    var draft by remember(currentName) { mutableStateOf(currentName) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.permissions_rename_title)) },
        text = {
            OutlinedTextField(
                value = draft,
                onValueChange = { draft = it },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
        confirmButton = {
            Button(
                onClick = { onSave(draft) },
                enabled = draft.isNotBlank(),
            ) {
                Text(stringResource(R.string.permissions_rename_save))
            }
        },
    )
}
