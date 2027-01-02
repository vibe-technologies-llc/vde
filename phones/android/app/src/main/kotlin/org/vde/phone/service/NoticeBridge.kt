package org.vde.phone.service

import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Icon
import android.os.Bundle
import android.os.PowerManager
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationCompat
import androidx.core.app.RemoteInput
import java.io.ByteArrayOutputStream
import java.util.concurrent.ConcurrentHashMap
import org.vde.phone.InternalActionActivity
import org.vde.phone.R
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.NoticeDecisions
import vde.bridge.Notice
import vde.bridge.NoticeButton
import vde.bridge.Word

class NoticeBridge(
    private val context: Context,
    private val controller: PhoneController,
) {
    private val notificationManager = context.getSystemService(NotificationManager::class.java)
    private val localNotices = ConcurrentHashMap<String, StatusBarNotification>()
    private val remoteNotices = ConcurrentHashMap<Pair<String, String>, Notice>()
    private val remoteNoticesByPicture = ConcurrentHashMap<String, Pair<String, String>>()

    fun attachToListener() {
        VdeNotificationListenerService.onConnectedCallback = { service ->
            controller.refreshPermissions()
            onListenerConnected(service)
        }
        VdeNotificationListenerService.onDisconnectedCallback = {
            controller.refreshPermissions()
            localNotices.clear()
        }
        VdeNotificationListenerService.onPostedCallback = { sbn ->
            onLocalNotificationPosted(sbn)
        }
        VdeNotificationListenerService.onRemovedCallback = { sbn ->
            onLocalNotificationRemoved(sbn)
        }
        VdeNotificationListenerService.instance?.let { onListenerConnected(it) }
    }

    fun onListenerConnected(service: VdeNotificationListenerService) {
        val active =
            try {
                service.activeNotifications?.toList().orEmpty()
            } catch (_: Exception) {
                emptyList()
            }

        for (sbn in active) {
            onLocalNotificationPosted(sbn)
        }
    }

    fun pushActiveLocalNoticesTo(computerId: String) {
        if (!PhoneController.isNotificationListenerEnabled(context)) {
            return
        }

        val computer = controller.state.value.computers.firstOrNull { it.id == computerId } ?: return

        if (!computer.may.contains(ComputerPower.SHOW_NOTICES)) {
            return
        }

        for (sbn in localNotices.values) {
            val notice =
                buildBridgeNotice(
                    sbn = sbn,
                    isPhoneLookedAt = false,
                    isAlreadyMirrored = true,
                    forceSilent = true,
                ) ?: continue

            controller.tellWordAsync(computerId, Word.NoticeShown(notice))
        }
    }

    fun onLocalNotificationPosted(sbn: StatusBarNotification) {
        val alreadyMirrored = localNotices.containsKey(sbn.key)
        val notice =
            buildBridgeNotice(
                sbn = sbn,
                isPhoneLookedAt = isPhoneLookedAt(),
                isAlreadyMirrored = alreadyMirrored,
                forceSilent = false,
            ) ?: return

        localNotices[sbn.key] = sbn

        for (computer in controller.state.value.computers) {
            if (computer.isNear && computer.may.contains(ComputerPower.SHOW_NOTICES)) {
                controller.tellWordAsync(computer.id, Word.NoticeShown(notice))
            }
        }
    }

    fun onLocalNotificationRemoved(sbn: StatusBarNotification) {
        if (localNotices.remove(sbn.key) == null) {
            return
        }

        for (computer in controller.state.value.computers) {
            if (computer.isNear && computer.may.contains(ComputerPower.SHOW_NOTICES)) {
                controller.tellWordAsync(computer.id, Word.NoticeEnded(sbn.key))
            }
        }
    }

    fun handleWordFromComputer(computerId: String, word: Word) {
        when (word) {
            is Word.NoticeShown -> {
                remoteNotices[computerId to word.notice.key] = word.notice
                word.notice.picture?.let { picId ->
                    remoteNoticesByPicture[picId] = computerId to word.notice.key
                }
                postRemoteNotice(computerId, word.notice)
            }

            is Word.NoticeEnded -> {
                remoteNotices.remove(computerId to word.key)
                notificationManager.cancel(NoticeDecisions.remoteNotificationId(computerId, word.key))
            }

            is Word.NoticePutAway -> {
                if (canActOnNotices(computerId)) {
                    dismissLocalNotification(word.key)
                }
            }

            is Word.NoticePressed -> {
                if (canActOnNotices(computerId)) {
                    pressLocalNotification(word.key, word.button?.toInt())
                }
            }

            is Word.NoticeAnswered -> {
                if (canActOnNotices(computerId)) {
                    answerLocalNotification(word.key, word.button.toInt(), word.answer)
                }
            }

            else -> Unit
        }
    }

    fun onPictureArrived(computerId: String, pictureId: String) {
        val target = remoteNoticesByPicture[pictureId] ?: return

        if (target.first != computerId) {
            return
        }

        val notice = remoteNotices[target] ?: return

        postRemoteNotice(computerId, notice)
    }

    fun currentRemoteNotice(computerId: String, key: String): Notice? = remoteNotices[computerId to key]

    private fun canActOnNotices(computerId: String): Boolean {
        val computer = controller.state.value.computers.firstOrNull { it.id == computerId } ?: return false

        return computer.may.contains(ComputerPower.ACT_ON_NOTICES) ||
            computer.may.contains(ComputerPower.SHOW_NOTICES)
    }

    private fun dismissLocalNotification(key: String) {
        localNotices.remove(key)
        try {
            VdeNotificationListenerService.instance?.cancelNotification(key)
        } catch (_: Exception) {
        }
    }

    private fun pressLocalNotification(key: String, buttonNumber: Int?) {
        val sbn = localNotices[key] ?: return
        val notif = sbn.notification ?: return

        try {
            if (buttonNumber == null) {
                notif.contentIntent?.send()
            } else {
                val actions = notif.actions ?: return
                val index = buttonNumber - 1

                if (index in actions.indices) {
                    actions[index].actionIntent?.send()
                }
            }
        } catch (_: Exception) {
        }
    }

    private fun answerLocalNotification(key: String, buttonNumber: Int, answer: String) {
        val sbn = localNotices[key] ?: return
        val actions = sbn.notification?.actions ?: return
        val index = buttonNumber - 1

        if (index !in actions.indices) {
            return
        }

        val action = actions[index]
        val inputs = action.remoteInputs ?: return
        val remoteInput = inputs.firstOrNull() ?: return
        val fillIn = Intent()
        val bundle = Bundle().apply { putCharSequence(remoteInput.resultKey, answer) }

        android.app.RemoteInput.addResultsToIntent(inputs, fillIn, bundle)
        try {
            action.actionIntent?.send(context, 0, fillIn)
        } catch (_: Exception) {
        }
    }

    private fun postRemoteNotice(computerId: String, notice: Notice) {
        if (!controller.notifications.canPostNotifications()) {
            return
        }

        val notifId = NoticeDecisions.remoteNotificationId(computerId, notice.key)
        val contentIntent =
            PendingIntent.getActivity(
                context,
                notifId * 10,
                Intent(context, InternalActionActivity::class.java).apply {
                    action = PhoneNotifications.ACTION_NOTICE_PRESS
                    putExtra(PhoneNotifications.EXTRA_COMPUTER_ID, computerId)
                    putExtra(PhoneNotifications.EXTRA_NOTICE_KEY, notice.key)
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        val deleteIntent =
            PendingIntent.getBroadcast(
                context,
                notifId * 10 + 1,
                Intent(context, NotificationActionReceiver::class.java).apply {
                    action = PhoneNotifications.ACTION_NOTICE_DISMISS
                    putExtra(PhoneNotifications.EXTRA_COMPUTER_ID, computerId)
                    putExtra(PhoneNotifications.EXTRA_NOTICE_KEY, notice.key)
                },
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )

        val builder =
            NotificationCompat.Builder(context, PhoneNotifications.CHANNEL_MIRRORED)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(notice.title.ifBlank { notice.appName })
                .setContentText(notice.text)
                .setSubText(notice.appName.takeIf { it.isNotBlank() })
                .setContentIntent(contentIntent)
                .setDeleteIntent(deleteIntent)
                .setAutoCancel(notice.canBePutAway)
                .setSilent(notice.isSilent)

        if (notice.isSecret) {
            builder.setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
        }

        val pictureBytes = notice.picture?.let { controller.pictureBytes(it) }

        if (pictureBytes != null) {
            BitmapFactory.decodeByteArray(pictureBytes, 0, pictureBytes.size)?.let { bmp ->
                builder.setLargeIcon(bmp)
            }
        }

        notice.buttons.forEachIndexed { idx, button ->
            val reqCode = notifId * 10 + 2 + idx
            val hint = button.answerHint

            if (hint != null) {
                val remoteInput =
                    RemoteInput.Builder(PhoneNotifications.KEY_REPLY_TEXT)
                        .setLabel(hint.ifBlank { button.label })
                        .build()
                val replyPending =
                    PendingIntent.getBroadcast(
                        context,
                        reqCode,
                        Intent(context, NotificationActionReceiver::class.java).apply {
                            action = PhoneNotifications.ACTION_NOTICE_ANSWER
                            putExtra(PhoneNotifications.EXTRA_COMPUTER_ID, computerId)
                            putExtra(PhoneNotifications.EXTRA_NOTICE_KEY, notice.key)
                            putExtra(PhoneNotifications.EXTRA_NOTICE_BUTTON, button.number.toInt())
                        },
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
                    )
                val action =
                    NotificationCompat.Action.Builder(0, button.label, replyPending)
                        .addRemoteInput(remoteInput)
                        .build()

                builder.addAction(action)
            } else {
                val pressPending =
                    PendingIntent.getBroadcast(
                        context,
                        reqCode,
                        Intent(context, NotificationActionReceiver::class.java).apply {
                            action = PhoneNotifications.ACTION_NOTICE_PRESS
                            putExtra(PhoneNotifications.EXTRA_COMPUTER_ID, computerId)
                            putExtra(PhoneNotifications.EXTRA_NOTICE_KEY, notice.key)
                            putExtra(PhoneNotifications.EXTRA_NOTICE_BUTTON, button.number.toInt())
                        },
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                    )

                builder.addAction(0, button.label, pressPending)
            }
        }

        notificationManager.notify(notifId, builder.build())
    }

    private fun buildBridgeNotice(
        sbn: StatusBarNotification,
        isPhoneLookedAt: Boolean,
        isAlreadyMirrored: Boolean,
        forceSilent: Boolean,
    ): Notice? {
        val notif = sbn.notification ?: return null
        val extras = notif.extras
        val title = extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        val text =
            extras?.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()
                ?: extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString().orEmpty()
        val flags = notif.flags
        val shouldMirror =
            NoticeDecisions.shouldMirrorLocalNotification(
                packageName = sbn.packageName,
                ownPackageName = context.packageName,
                isOngoing = sbn.isOngoing || (flags and Notification.FLAG_ONGOING_EVENT) != 0,
                isGroupSummary = (flags and Notification.FLAG_GROUP_SUMMARY) != 0,
                isForegroundService = (flags and Notification.FLAG_FOREGROUND_SERVICE) != 0,
                isLocalOnly = (flags and Notification.FLAG_LOCAL_ONLY) != 0,
                isPhoneLookedAt = isPhoneLookedAt,
                isAlreadyMirrored = isAlreadyMirrored,
                title = title,
                text = text,
            )

        if (!shouldMirror) {
            return null
        }

        val appName =
            runCatching {
                val info = context.packageManager.getApplicationInfo(sbn.packageName, 0)

                context.packageManager.getApplicationLabel(info).toString()
            }.getOrDefault(sbn.packageName)

        val largeIconId = encodeIcon(notif.getLargeIcon())
        val buttons =
            notif.actions?.mapIndexed { index, action ->
                val hint = action.remoteInputs?.firstOrNull()?.label?.toString()

                NoticeButton(
                    number = (index + 1).toUInt(),
                    label = action.title?.toString().orEmpty(),
                    answerHint = hint,
                )
            }.orEmpty()

        return Notice(
            key = sbn.key,
            appId = sbn.packageName,
            appName = appName,
            appPicture = null,
            title = title,
            text = text,
            picture = largeIconId,
            postedAtMs = sbn.postTime.coerceAtLeast(0L).toULong(),
            canBePutAway = sbn.isClearable,
            isSecret =
                notif.visibility == Notification.VISIBILITY_PRIVATE ||
                    notif.visibility == Notification.VISIBILITY_SECRET,
            isSilent = forceSilent || (flags and Notification.FLAG_ONLY_ALERT_ONCE) != 0,
            buttons = buttons,
        )
    }

    private fun encodeIcon(icon: Icon?): String? {
        if (icon == null) {
            return null
        }

        return runCatching {
            val drawable = icon.loadDrawable(context) ?: return null
            val bitmap =
                if (drawable is BitmapDrawable && drawable.bitmap != null) {
                    drawable.bitmap
                } else {
                    val w = drawable.intrinsicWidth.coerceIn(48, 192)
                    val h = drawable.intrinsicHeight.coerceIn(48, 192)
                    val created = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
                    val canvas = Canvas(created)

                    drawable.setBounds(0, 0, w, h)
                    drawable.draw(canvas)
                    created
                }
            val stream = ByteArrayOutputStream()

            if (!bitmap.compress(Bitmap.CompressFormat.PNG, 90, stream)) {
                return null
            }

            controller.keepPicture(stream.toByteArray())
        }.getOrNull()
    }

    private fun isPhoneLookedAt(): Boolean {
        val power = context.getSystemService(PowerManager::class.java)
        val keyguard = context.getSystemService(KeyguardManager::class.java)
        val interactive = power?.isInteractive == true
        val locked = keyguard?.isKeyguardLocked == true

        return interactive && !locked
    }
}
