package org.vde.phone.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.DragHandle
import androidx.compose.material.icons.outlined.FolderZip
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material.icons.outlined.PictureAsPdf
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Storage
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.vde.phone.R
import org.vde.phone.model.AppUiState
import org.vde.phone.model.Formatters
import org.vde.phone.model.PageStateDecisions
import org.vde.phone.model.QueuedItem
import org.vde.phone.model.QueuedKind
import org.vde.phone.model.TransferDirection
import org.vde.phone.model.TransferFailureKind
import org.vde.phone.model.TransferRecord
import org.vde.phone.model.TransferStatus
import org.vde.phone.ui.components.GroupedListRow
import org.vde.phone.ui.components.ResponsivePageColumn
import org.vde.phone.ui.components.SectionHeading
import org.vde.phone.ui.components.SquircleIcon
import org.vde.phone.ui.components.WavyProgressBar

@Composable
fun FilesScreen(
    state: AppUiState,
    onBack: () -> Unit,
    onPause: (String) -> Unit,
    onCancel: (String) -> Unit,
    onResumeQueued: (String) -> Unit,
    onRetryFailed: (String) -> Unit,
    onReorderQueued: (String, Int, Int) -> Unit,
    onOpenCompleted: (String, String?) -> Unit,
) {
    val computer = state.activeComputer
    val computerName = computer?.name ?: "Computer"
    val computerId = computer?.id.orEmpty()
    val allTransfers = PageStateDecisions.transfersForActive(state)
    val active = allTransfers.firstOrNull { it.status == TransferStatus.ACTIVE }
    val failed = allTransfers.filter { it.status == TransferStatus.FAILED }
    val done = allTransfers.filter { it.status == TransferStatus.DONE }
    val queuedFiles =
        PageStateDecisions.waitingForActive(state)
            .filter { item ->
                val kind = item.kind

                kind is QueuedKind.Files &&
                    (active == null || active.queuedItemId != item.id) &&
                    failed.none { it.queuedItemId == item.id }
            }

    Surface(
        modifier = Modifier.fillMaxSize().semantics { testTag = "files_screen" },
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
                        .height(64.dp)
                        .padding(horizontal = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                        contentDescription = stringResource(R.string.action_back),
                    )
                }
                Text(
                    text = stringResource(R.string.files_title),
                    style = MaterialTheme.typography.titleLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            ResponsivePageColumn(
                modifier = Modifier.weight(1f),
                verticalSpacing = 20.dp,
            ) {
                if (active != null) {
                    ActiveTransferCard(
                        transfer = active,
                        computerName = computerName,
                        onPause = { onPause(active.transferId ?: active.id) },
                        onCancel = { onCancel(active.transferId ?: active.id) },
                    )
                }

                if (queuedFiles.isNotEmpty()) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        SectionHeading(text = stringResource(R.string.files_section_next))
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            queuedFiles.forEachIndexed { index, item ->
                                QueuedFileRow(
                                    index = index,
                                    count = queuedFiles.size,
                                    item = item,
                                    onResume = { onResumeQueued(item.id) },
                                    onMoveUp = {
                                        if (index > 0) {
                                            onReorderQueued(computerId, index, index - 1)
                                        }
                                    },
                                )
                            }
                        }
                    }
                }

                if (failed.isNotEmpty()) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        SectionHeading(text = stringResource(R.string.files_section_not_sent))
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            failed.forEachIndexed { index, record ->
                                FailedTransferRow(
                                    index = index,
                                    count = failed.size,
                                    record = record,
                                    computerName = computerName,
                                    onRetry = { onRetryFailed(record.id) },
                                )
                            }
                        }
                    }
                }

                if (done.isNotEmpty()) {
                    Column(modifier = Modifier.fillMaxWidth()) {
                        SectionHeading(text = stringResource(R.string.files_section_done))
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            done.forEachIndexed { index, record ->
                                DoneTransferRow(
                                    index = index,
                                    count = done.size,
                                    record = record,
                                    computerName = computerName,
                                    onOpen = {
                                        record.completedUri?.let { uri ->
                                            onOpenCompleted(uri, record.mimeType)
                                        }
                                    },
                                )
                            }
                        }
                    }
                }

                if (active == null && queuedFiles.isEmpty() && failed.isEmpty() && done.isEmpty()) {
                    Text(
                        text = stringResource(R.string.files_empty),
                        style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 32.dp, start = 4.dp),
                    )
                }

                Spacer(modifier = Modifier.height(16.dp))
            }
        }
    }
}

@Composable
private fun ActiveTransferCard(
    transfer: TransferRecord,
    computerName: String,
    onPause: () -> Unit,
    onCancel: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = Modifier.fillMaxWidth().semantics { testTag = "active_transfer_card" },
    ) {
        Column(modifier = Modifier.padding(16.dp)) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(14.dp),
                verticalAlignment = Alignment.Top,
            ) {
                SquircleIcon(
                    size = 56.dp,
                    cornerRadius = 20.dp,
                    containerColor = MaterialTheme.colorScheme.primaryContainer,
                ) {
                    Icon(
                        imageVector = fileKindIcon(transfer.displayTitle),
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onPrimaryContainer,
                        modifier = Modifier.size(28.dp),
                    )
                }

                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = transfer.displayTitle,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(modifier = Modifier.height(2.dp))
                    Text(
                        text =
                            stringResource(
                                if (transfer.direction == TransferDirection.TO_COMPUTER) {
                                    R.string.files_to_computer
                                } else {
                                    R.string.files_from_computer
                                },
                                computerName,
                            ),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth().padding(top = 18.dp, bottom = 6.dp),
                verticalAlignment = Alignment.Bottom,
            ) {
                Text(
                    text = stringResource(R.string.files_progress_percent, transfer.percent),
                    fontSize = 45.sp,
                    lineHeight = 48.sp,
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.weight(1f),
                )

                Column(horizontalAlignment = Alignment.End) {
                    Text(
                        text =
                            stringResource(
                                R.string.files_progress_bytes,
                                Formatters.formatBytes(transfer.bytesTransferred),
                                Formatters.formatBytes(transfer.totalBytes),
                            ),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.End,
                    )
                    val eta = transfer.remainingSeconds

                    if (transfer.speedBytesPerSec > 0L && eta != null) {
                        Text(
                            text =
                                stringResource(
                                    R.string.files_progress_speed_eta,
                                    Formatters.formatSpeed(transfer.speedBytesPerSec),
                                    Formatters.formatDuration(eta),
                                ),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            textAlign = TextAlign.End,
                        )
                    }
                }
            }

            WavyProgressBar(progress = transfer.percent / 100f)

            Row(
                modifier = Modifier.fillMaxWidth().padding(top = 18.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (transfer.direction == TransferDirection.TO_COMPUTER) {
                    FilledTonalButton(
                        onClick = onPause,
                        shape = RoundedCornerShape(20.dp),
                        modifier = Modifier.weight(1f).defaultMinSize(minHeight = 40.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Filled.Pause,
                            contentDescription = null,
                            modifier = Modifier.size(20.dp),
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(stringResource(R.string.action_pause))
                    }
                }

                OutlinedButton(
                    onClick = onCancel,
                    shape = RoundedCornerShape(20.dp),
                    modifier = Modifier.weight(1f).defaultMinSize(minHeight = 40.dp),
                ) {
                    Text(stringResource(R.string.action_cancel))
                }
            }
        }
    }
}

@Composable
private fun QueuedFileRow(
    index: Int,
    count: Int,
    item: QueuedItem,
    onResume: () -> Unit,
    onMoveUp: () -> Unit,
) {
    val kind = item.kind as QueuedKind.Files
    val allPhotos = kind.files.isNotEmpty() && kind.files.all { it.mimeType?.startsWith("image/") == true }
    val title =
        when {
            allPhotos && kind.files.size > 1 ->
                pluralStringResource(R.plurals.photo_count, kind.files.size, kind.files.size)
            kind.files.size == 1 -> kind.files.first().displayName
            else -> pluralStringResource(R.plurals.file_count, kind.files.size, kind.files.size)
        }
    val subtitle =
        if (kind.lastPercent in 1..99) {
            stringResource(R.string.files_broke_off, kind.lastPercent)
        } else {
            Formatters.formatBytes(item.totalBytes)
        }

    GroupedListRow(
        index = index,
        count = count,
        onClick = if (kind.paused) onResume else null,
    ) {
        SquircleIcon {
            Icon(
                imageVector = if (allPhotos) Icons.Outlined.Image else fileKindIcon(title),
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
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        IconButton(onClick = onMoveUp) {
            Icon(
                imageVector = Icons.Outlined.DragHandle,
                contentDescription = stringResource(R.string.files_reorder),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun FailedTransferRow(
    index: Int,
    count: Int,
    record: TransferRecord,
    computerName: String,
    onRetry: () -> Unit,
) {
    val reason =
        when (record.failureKind) {
            TransferFailureKind.NO_ROOM -> {
                val needed = record.neededBytes
                val free = record.freeBytes

                if (needed != null && free != null) {
                    stringResource(
                        R.string.files_error_no_room,
                        computerName,
                        Formatters.formatBytes(needed),
                        Formatters.formatBytes(free),
                    )
                } else {
                    stringResource(R.string.files_error_no_room_short, computerName)
                }
            }
            TransferFailureKind.NOT_ALLOWED ->
                stringResource(R.string.files_error_not_allowed, computerName)
            TransferFailureKind.REFUSED ->
                stringResource(R.string.files_error_refused, computerName)
            TransferFailureKind.TOO_MANY_AT_ONCE ->
                stringResource(R.string.files_error_too_many)
            TransferFailureKind.CANCELLED ->
                stringResource(R.string.files_error_cancelled)
            TransferFailureKind.UNREADABLE ->
                stringResource(R.string.files_error_unreadable)
            TransferFailureKind.UNWRITABLE ->
                stringResource(R.string.files_error_unwritable)
            TransferFailureKind.SPOILT ->
                stringResource(R.string.files_error_spoilt)
            TransferFailureKind.EXPIRED ->
                stringResource(R.string.files_error_expired)
            else -> stringResource(R.string.files_error_generic)
        }

    GroupedListRow(index = index, count = count) {
        SquircleIcon(containerColor = MaterialTheme.colorScheme.errorContainer) {
            Icon(
                imageVector = Icons.Outlined.Storage,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onErrorContainer,
                modifier = Modifier.size(22.dp),
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = record.displayTitle,
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = reason,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.error,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (record.queuedItemId != null) {
            IconButton(onClick = onRetry) {
                Icon(
                    imageVector = Icons.Outlined.Refresh,
                    contentDescription = stringResource(R.string.action_retry),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun DoneTransferRow(
    index: Int,
    count: Int,
    record: TransferRecord,
    computerName: String,
    onOpen: () -> Unit,
) {
    val subtitle =
        if (record.direction == TransferDirection.FROM_COMPUTER) {
            stringResource(R.string.files_done_from, computerName)
        } else {
            stringResource(R.string.files_done_to, computerName)
        }

    GroupedListRow(
        index = index,
        count = count,
        onClick = if (record.completedUri != null) onOpen else null,
    ) {
        SquircleIcon {
            Icon(
                imageVector = fileKindIcon(record.displayTitle),
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSecondaryContainer,
                modifier = Modifier.size(22.dp),
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = record.displayTitle,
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
            imageVector = Icons.Outlined.Check,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(22.dp),
        )
    }
}

private fun fileKindIcon(name: String): ImageVector =
    when {
        name.endsWith(".pdf", ignoreCase = true) -> Icons.Outlined.PictureAsPdf
        name.endsWith(".mp4", ignoreCase = true) ||
            name.endsWith(".mkv", ignoreCase = true) ||
            name.endsWith(".mov", ignoreCase = true) -> Icons.Outlined.Movie
        name.endsWith(".zip", ignoreCase = true) ||
            name.endsWith(".tar", ignoreCase = true) ||
            name.endsWith(".gz", ignoreCase = true) -> Icons.Outlined.FolderZip
        name.endsWith(".jpg", ignoreCase = true) ||
            name.endsWith(".jpeg", ignoreCase = true) ||
            name.endsWith(".png", ignoreCase = true) ||
            name.endsWith(".webp", ignoreCase = true) -> Icons.Outlined.Image
        else -> Icons.Outlined.Description
    }
