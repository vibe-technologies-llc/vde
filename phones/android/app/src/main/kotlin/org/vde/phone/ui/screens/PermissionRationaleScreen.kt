package org.vde.phone.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.FolderOpen
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.WifiFind
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.unit.dp
import org.vde.phone.R
import org.vde.phone.model.PermissionKind
import org.vde.phone.ui.components.SquircleIcon

@Composable
fun PermissionRationaleScreen(
    kind: PermissionKind,
    computerName: String?,
    wasDenied: Boolean,
    onContinue: () -> Unit,
    onNotNow: () -> Unit,
) {
    val icon =
        when (kind) {
            PermissionKind.LOCAL_NETWORK -> Icons.Outlined.WifiFind
            PermissionKind.CAMERA -> Icons.Outlined.PhotoCamera
            PermissionKind.NOTIFICATIONS, PermissionKind.NOTIFICATION_ACCESS -> Icons.Outlined.Notifications
            PermissionKind.ALL_FILES_ACCESS -> Icons.Outlined.FolderOpen
        }
    val name = computerName ?: "your computer"
    val title =
        when (kind) {
            PermissionKind.LOCAL_NETWORK ->
                if (!computerName.isNullOrBlank()) {
                    stringResource(R.string.permission_local_network_title, computerName)
                } else {
                    stringResource(R.string.permission_local_network_title_generic)
                }
            PermissionKind.CAMERA -> stringResource(R.string.scan_camera_needed_title)
            PermissionKind.NOTIFICATIONS -> stringResource(R.string.permission_notifications_title)
            PermissionKind.NOTIFICATION_ACCESS ->
                stringResource(R.string.permission_notification_access_title, name)
            PermissionKind.ALL_FILES_ACCESS ->
                stringResource(R.string.permission_all_files_title, name)
        }
    val body =
        when (kind) {
            PermissionKind.LOCAL_NETWORK -> stringResource(R.string.permission_local_network_body)
            PermissionKind.CAMERA -> stringResource(R.string.scan_camera_needed_body)
            PermissionKind.NOTIFICATIONS -> stringResource(R.string.permission_notifications_body)
            PermissionKind.NOTIFICATION_ACCESS ->
                stringResource(R.string.permission_notification_access_body, name)
            PermissionKind.ALL_FILES_ACCESS ->
                stringResource(R.string.permission_all_files_body)
        }
    val primaryLabel =
        if (wasDenied ||
            kind == PermissionKind.NOTIFICATION_ACCESS ||
            kind == PermissionKind.ALL_FILES_ACCESS
        ) {
            stringResource(R.string.action_open_settings)
        } else {
            stringResource(R.string.action_continue)
        }

    Surface(
        modifier = Modifier.fillMaxSize().semantics { testTag = "permission_rationale_screen" },
        color = MaterialTheme.colorScheme.surface,
    ) {
        Box(
            modifier =
                Modifier
                    .fillMaxSize()
                    .statusBarsPadding()
                    .navigationBarsPadding(),
            contentAlignment = Alignment.TopCenter,
        ) {
            Column(
                modifier =
                    Modifier
                        .fillMaxSize()
                        .widthIn(max = 560.dp)
                        .padding(horizontal = 24.dp),
            ) {
                Column(
                    modifier =
                        Modifier
                            .weight(1f)
                            .verticalScroll(rememberScrollState())
                            .padding(top = 44.dp),
                ) {
                    SquircleIcon(
                        size = 88.dp,
                        cornerRadius = 30.dp,
                        containerColor = MaterialTheme.colorScheme.primaryContainer,
                    ) {
                        Icon(
                            imageVector = icon,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onPrimaryContainer,
                            modifier = Modifier.size(44.dp),
                        )
                    }

                    Spacer(modifier = Modifier.height(24.dp))

                    Text(
                        text = title,
                        style = MaterialTheme.typography.headlineLarge,
                        color = MaterialTheme.colorScheme.onSurface,
                    )

                    Spacer(modifier = Modifier.height(12.dp))

                    Text(
                        text = body,
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )

                    if (wasDenied) {
                        Spacer(modifier = Modifier.height(12.dp))
                        Text(
                            text = stringResource(R.string.permission_refused_hint),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth().padding(bottom = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Button(
                        onClick = onContinue,
                        shape = RoundedCornerShape(28.dp),
                        modifier =
                            Modifier
                                .fillMaxWidth()
                                .defaultMinSize(minHeight = 56.dp)
                                .semantics { testTag = "permission_continue_button" },
                    ) {
                        Text(
                            text = primaryLabel,
                            style = MaterialTheme.typography.titleMedium,
                        )
                    }

                    TextButton(
                        onClick = onNotNow,
                        shape = RoundedCornerShape(28.dp),
                        modifier =
                            Modifier
                                .fillMaxWidth()
                                .defaultMinSize(minHeight = 56.dp)
                                .semantics { testTag = "permission_not_now_button" },
                    ) {
                        Text(
                            text = stringResource(R.string.action_not_now),
                            style = MaterialTheme.typography.titleMedium,
                        )
                    }
                }
            }
        }
    }
}
