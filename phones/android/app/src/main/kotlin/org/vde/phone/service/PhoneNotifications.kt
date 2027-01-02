package org.vde.phone.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.vde.phone.ClipboardTrampolineActivity
import org.vde.phone.InternalActionActivity
import org.vde.phone.MainActivity
import org.vde.phone.R
import org.vde.phone.model.ComputerUi
import org.vde.phone.model.Formatters
import org.vde.phone.model.TransferDirection
import org.vde.phone.model.TransferRecord

class PhoneNotifications(private val context: Context) {
    private val manager = context.getSystemService(NotificationManager::class.java)

    fun ensureChannels() {
        val connection =
            NotificationChannel(
                CHANNEL_CONNECTION,
                context.getString(R.string.channel_connection_name),
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = context.getString(R.string.channel_connection_desc)
                setShowBadge(false)
            }

        val transfers =
            NotificationChannel(
                CHANNEL_TRANSFERS,
                context.getString(R.string.channel_transfers_name),
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = context.getString(R.string.channel_transfers_desc)
            }

        val ring =
            NotificationChannel(
                CHANNEL_RING,
                context.getString(R.string.channel_ring_name),
                NotificationManager.IMPORTANCE_HIGH,
            ).apply {
                description = context.getString(R.string.channel_ring_desc)
            }

        val mirrored =
            NotificationChannel(
                CHANNEL_MIRRORED,
                context.getString(R.string.channel_mirrored_name),
                NotificationManager.IMPORTANCE_DEFAULT,
            ).apply {
                description = context.getString(R.string.channel_mirrored_desc)
            }

        manager.createNotificationChannels(listOf(connection, transfers, ring, mirrored))
    }

    fun buildConnectionNotification(computer: ComputerUi?): Notification {
        val openIntent =
            PendingIntent.getActivity(
                context,
                REQ_OPEN_APP,
                Intent(context, MainActivity::class.java).apply {
                    flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )

        val title =
            when {
                computer == null -> context.getString(R.string.notif_ready_title)
                computer.isNear -> context.getString(R.string.notif_connected_title, computer.name)
                else -> context.getString(R.string.notif_away_title, computer.name)
            }

        val builder =
            NotificationCompat.Builder(context, CHANNEL_CONNECTION)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(title)
                .setContentIntent(openIntent)
                .setOngoing(true)
                .setSilent(true)
                .setCategory(NotificationCompat.CATEGORY_SERVICE)
                .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)

        if (computer != null) {
            val clipboardIntent =
                PendingIntent.getActivity(
                    context,
                    REQ_SEND_CLIPBOARD,
                    Intent(context, ClipboardTrampolineActivity::class.java).apply {
                        putExtra(EXTRA_COMPUTER_ID, computer.id)
                        flags = Intent.FLAG_ACTIVITY_NEW_TASK
                    },
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )

            builder.addAction(
                0,
                context.getString(R.string.action_send_clipboard),
                clipboardIntent,
            )

            if (computer.isNear) {
                val ringIntent =
                    PendingIntent.getBroadcast(
                        context,
                        REQ_RING_COMPUTER,
                        Intent(context, NotificationActionReceiver::class.java).apply {
                            action = ACTION_RING_COMPUTER
                            putExtra(EXTRA_COMPUTER_ID, computer.id)
                        },
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )

                builder.addAction(
                    0,
                    context.getString(R.string.action_ring),
                    ringIntent,
                )
            }
        }

        return builder.build()
    }

    fun updateConnectionNotification(computer: ComputerUi?) {
        if (!canPostNotifications()) {
            return
        }

        manager.notify(ID_CONNECTION, buildConnectionNotification(computer))
    }

    fun showTransferProgress(transfer: TransferRecord) {
        if (!canPostNotifications()) {
            return
        }

        val title =
            if (transfer.direction == TransferDirection.TO_COMPUTER) {
                context.getString(R.string.notif_sending_title, transfer.displayTitle)
            } else {
                context.getString(R.string.notif_receiving_title, transfer.displayTitle)
            }

        val etaText =
            transfer.remainingSeconds?.let {
                context.getString(
                    R.string.files_progress_speed_eta,
                    Formatters.formatSpeed(transfer.speedBytesPerSec),
                    Formatters.formatDuration(it),
                )
            }

        val openIntent =
            PendingIntent.getActivity(
                context,
                REQ_OPEN_FILES,
                Intent(context, InternalActionActivity::class.java).apply {
                    action = InternalActionActivity.ACTION_OPEN_FILES
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )

        val builder =
            NotificationCompat.Builder(context, CHANNEL_TRANSFERS)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(title)
                .setSubText(etaText)
                .setContentIntent(openIntent)
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .setProgress(100, transfer.percent, transfer.totalBytes <= 0L)

        if (transfer.direction == TransferDirection.TO_COMPUTER) {
            val pauseIntent =
                PendingIntent.getBroadcast(
                    context,
                    REQ_PAUSE_TRANSFER,
                    Intent(context, NotificationActionReceiver::class.java).apply {
                        action = ACTION_PAUSE_TRANSFER
                        putExtra(EXTRA_TRANSFER_ID, transfer.transferId ?: transfer.id)
                    },
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )

            builder.addAction(0, context.getString(R.string.action_pause), pauseIntent)
        }

        val cancelIntent =
            PendingIntent.getBroadcast(
                context,
                REQ_CANCEL_TRANSFER,
                Intent(context, NotificationActionReceiver::class.java).apply {
                    action = ACTION_CANCEL_TRANSFER
                    putExtra(EXTRA_TRANSFER_ID, transfer.transferId ?: transfer.id)
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )

        builder.addAction(0, context.getString(R.string.action_cancel), cancelIntent)

        manager.notify(ID_TRANSFER_PROGRESS, builder.build())
    }

    fun cancelTransferProgress() {
        manager.cancel(ID_TRANSFER_PROGRESS)
    }

    fun showFileArrived(
        computerName: String,
        displayName: String,
        uri: Uri,
        mimeType: String,
    ) {
        if (!canPostNotifications()) {
            return
        }

        val openView =
            Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(uri, mimeType)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            }
        val shareView =
            Intent(Intent.ACTION_SEND).apply {
                type = mimeType
                putExtra(Intent.EXTRA_STREAM, uri)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }

        val id = ID_ARRIVED_BASE + (uri.hashCode() and 0x0FFF)
        val openPending =
            PendingIntent.getActivity(
                context,
                id,
                openView,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        val sharePending =
            PendingIntent.getActivity(
                context,
                id + 0x1000,
                Intent.createChooser(shareView, context.getString(R.string.action_share)),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )

        val notification =
            NotificationCompat.Builder(context, CHANNEL_TRANSFERS)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(displayName)
                .setContentText(context.getString(R.string.notif_arrived_body, computerName))
                .setContentIntent(openPending)
                .setAutoCancel(true)
                .addAction(0, context.getString(R.string.action_open), openPending)
                .addAction(0, context.getString(R.string.action_share), sharePending)
                .build()

        manager.notify(id, notification)
    }

    fun showRingingNotification(computerName: String) {
        if (!canPostNotifications()) {
            return
        }

        val openIntent =
            PendingIntent.getActivity(
                context,
                REQ_OPEN_APP,
                Intent(context, MainActivity::class.java).apply {
                    flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NEW_TASK
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        val stopIntent =
            PendingIntent.getBroadcast(
                context,
                REQ_STOP_RINGING,
                Intent(context, NotificationActionReceiver::class.java).apply {
                    action = ACTION_STOP_RINGING
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )

        val notification =
            NotificationCompat.Builder(context, CHANNEL_RING)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(context.getString(R.string.notif_ringing_title, computerName))
                .setContentText(context.getString(R.string.notif_ringing_body))
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setCategory(NotificationCompat.CATEGORY_ALARM)
                .setOngoing(true)
                .setContentIntent(openIntent)
                .addAction(0, context.getString(R.string.action_stop_ringing), stopIntent)
                .build()

        manager.notify(ID_RINGING, notification)
    }

    fun cancelRingingNotification() {
        manager.cancel(ID_RINGING)
    }

    fun canPostNotifications(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return NotificationManagerCompat.from(context).areNotificationsEnabled()
        }

        return context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED
    }

    companion object {
        const val CHANNEL_CONNECTION = "vde_connection"
        const val CHANNEL_TRANSFERS = "vde_transfers"
        const val CHANNEL_RING = "vde_ring"
        const val CHANNEL_MIRRORED = "vde_mirrored"

        const val ID_CONNECTION = 1001
        const val ID_TRANSFER_PROGRESS = 1002
        const val ID_RINGING = 1003
        const val ID_ARRIVED_BASE = 2000

        const val ACTION_RING_COMPUTER = "org.vde.phone.action.RING_COMPUTER"
        const val ACTION_STOP_RINGING = "org.vde.phone.action.STOP_RINGING"
        const val ACTION_PAUSE_TRANSFER = "org.vde.phone.action.PAUSE_TRANSFER"
        const val ACTION_CANCEL_TRANSFER = "org.vde.phone.action.CANCEL_TRANSFER"
        const val ACTION_NOTICE_PRESS = "org.vde.phone.action.NOTICE_PRESS"
        const val ACTION_NOTICE_ANSWER = "org.vde.phone.action.NOTICE_ANSWER"
        const val ACTION_NOTICE_DISMISS = "org.vde.phone.action.NOTICE_DISMISS"

        const val EXTRA_COMPUTER_ID = "computer_id"
        const val EXTRA_TRANSFER_ID = "transfer_id"
        const val EXTRA_OPEN_FILES = "open_files"
        const val EXTRA_NOTICE_KEY = "notice_key"
        const val EXTRA_NOTICE_BUTTON = "notice_button"
        const val KEY_REPLY_TEXT = "reply_text"

        private const val REQ_OPEN_APP = 1
        private const val REQ_SEND_CLIPBOARD = 2
        private const val REQ_RING_COMPUTER = 3
        private const val REQ_OPEN_FILES = 4
        private const val REQ_PAUSE_TRANSFER = 5
        private const val REQ_CANCEL_TRANSFER = 6
        private const val REQ_STOP_RINGING = 7
    }
}
