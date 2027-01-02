package org.vde.phone.ui.screens

import android.os.SystemClock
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
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.Router
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.vde.phone.R
import org.vde.phone.model.ExternalPairGate
import org.vde.phone.model.PendingExternalPair
import org.vde.phone.ui.components.GroupedListRow
import org.vde.phone.ui.components.SquircleIcon

@Composable
fun ExternalPairScreen(
    pending: PendingExternalPair,
    onPair: () -> Unit,
    onCancel: () -> Unit,
    forceEnableForPreview: Boolean = false,
) {
    var pairEnabled by remember(pending.receivedAtElapsedMs, forceEnableForPreview) {
        mutableStateOf(
            forceEnableForPreview ||
                ExternalPairGate.isPairEnabled(pending, SystemClock.elapsedRealtime()),
        )
    }

    LaunchedEffect(pending.receivedAtElapsedMs, forceEnableForPreview) {
        if (!pairEnabled) {
            val remaining =
                ExternalPairGate.TAP_GUARD_MS -
                    (SystemClock.elapsedRealtime() - pending.receivedAtElapsedMs)

            if (remaining > 0L) {
                delay(remaining)
            }

            pairEnabled = true
        }
    }

    val computerName = pending.preview.computerName
    val title =
        if (!computerName.isNullOrBlank()) {
            stringResource(R.string.external_pair_title_named, computerName)
        } else {
            stringResource(R.string.external_pair_title_unnamed)
        }
    val addressText =
        if (pending.preview.addresses.isNotEmpty()) {
            pending.preview.addresses.joinToString("\n")
        } else {
            stringResource(R.string.external_pair_address_unknown)
        }
    val body =
        if (!computerName.isNullOrBlank()) {
            stringResource(R.string.external_pair_body_named, computerName)
        } else {
            stringResource(R.string.external_pair_body_unnamed)
        }

    Surface(
        modifier = Modifier.fillMaxSize().semantics { testTag = "external_pair_screen" },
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
                            .padding(top = 44.dp, bottom = 16.dp),
                ) {
                    SquircleIcon(
                        size = 88.dp,
                        cornerRadius = 30.dp,
                        containerColor = MaterialTheme.colorScheme.primaryContainer,
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Computer,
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

                    Spacer(modifier = Modifier.height(20.dp))

                    val rowCount = if (!computerName.isNullOrBlank()) 2 else 1

                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        if (!computerName.isNullOrBlank()) {
                            GroupedListRow(index = 0, count = rowCount) {
                                Icon(
                                    imageVector = Icons.Outlined.Computer,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.size(24.dp),
                                )
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = stringResource(R.string.external_pair_name_label),
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                    Text(
                                        text = computerName,
                                        style = MaterialTheme.typography.bodyLarge,
                                    )
                                }
                            }
                        }

                        GroupedListRow(index = rowCount - 1, count = rowCount) {
                            Icon(
                                imageVector = Icons.Outlined.Router,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(24.dp),
                            )
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = stringResource(R.string.external_pair_address_label),
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                Text(
                                    text = addressText,
                                    style = MaterialTheme.typography.bodyLarge,
                                )
                            }
                        }
                    }
                }

                Column(
                    modifier = Modifier.fillMaxWidth().padding(bottom = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Button(
                        onClick = onPair,
                        enabled = pairEnabled,
                        shape = RoundedCornerShape(28.dp),
                        modifier =
                            Modifier
                                .fillMaxWidth()
                                .defaultMinSize(minHeight = 56.dp)
                                .semantics { testTag = "external_pair_confirm_button" },
                    ) {
                        Text(
                            text = stringResource(R.string.action_pair),
                            style = MaterialTheme.typography.titleMedium,
                        )
                    }

                    OutlinedButton(
                        onClick = onCancel,
                        shape = RoundedCornerShape(28.dp),
                        modifier =
                            Modifier
                                .fillMaxWidth()
                                .defaultMinSize(minHeight = 56.dp)
                                .semantics { testTag = "external_pair_cancel_button" },
                    ) {
                        Text(
                            text = stringResource(R.string.action_cancel),
                            style = MaterialTheme.typography.titleMedium,
                        )
                    }
                }
            }
        }
    }
}
