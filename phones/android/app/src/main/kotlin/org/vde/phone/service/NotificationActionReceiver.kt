package org.vde.phone.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.RemoteInput
import org.vde.phone.VdeApplication
import vde.bridge.Word

class NotificationActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val controller = (context.applicationContext as VdeApplication).controller

        when (intent.action) {
            PhoneNotifications.ACTION_RING_COMPUTER -> {
                val computerId = intent.getStringExtra(PhoneNotifications.EXTRA_COMPUTER_ID)

                controller.ringComputer(computerId)
            }

            PhoneNotifications.ACTION_STOP_RINGING -> {
                controller.stopIncomingRing()
            }

            PhoneNotifications.ACTION_PAUSE_TRANSFER -> {
                val transferId = intent.getStringExtra(PhoneNotifications.EXTRA_TRANSFER_ID) ?: return

                controller.pauseTransfer(transferId)
            }

            PhoneNotifications.ACTION_CANCEL_TRANSFER -> {
                val transferId = intent.getStringExtra(PhoneNotifications.EXTRA_TRANSFER_ID) ?: return

                controller.cancelTransfer(transferId)
            }

            PhoneNotifications.ACTION_NOTICE_PRESS -> {
                val computerId = intent.getStringExtra(PhoneNotifications.EXTRA_COMPUTER_ID) ?: return
                val key = intent.getStringExtra(PhoneNotifications.EXTRA_NOTICE_KEY) ?: return
                val button = intent.getIntExtra(PhoneNotifications.EXTRA_NOTICE_BUTTON, -1)

                controller.tellWordAsync(
                    computerId,
                    Word.NoticePressed(key, if (button >= 0) button.toUInt() else null),
                )
            }

            PhoneNotifications.ACTION_NOTICE_ANSWER -> {
                val computerId = intent.getStringExtra(PhoneNotifications.EXTRA_COMPUTER_ID) ?: return
                val key = intent.getStringExtra(PhoneNotifications.EXTRA_NOTICE_KEY) ?: return
                val button = intent.getIntExtra(PhoneNotifications.EXTRA_NOTICE_BUTTON, 0)
                val input = RemoteInput.getResultsFromIntent(intent)
                val answer = input?.getCharSequence(PhoneNotifications.KEY_REPLY_TEXT)?.toString() ?: return

                controller.tellWordAsync(
                    computerId,
                    Word.NoticeAnswered(key, button.toUInt(), answer),
                )
            }

            PhoneNotifications.ACTION_NOTICE_DISMISS -> {
                val computerId = intent.getStringExtra(PhoneNotifications.EXTRA_COMPUTER_ID) ?: return
                val key = intent.getStringExtra(PhoneNotifications.EXTRA_NOTICE_KEY) ?: return

                controller.tellWordAsync(computerId, Word.NoticePutAway(key))
            }
        }
    }
}
