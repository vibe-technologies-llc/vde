package org.vde.phone

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import org.vde.phone.service.PhoneNotifications
import vde.bridge.Word

class InternalActionActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val controller = (application as VdeApplication).controller

        controller.ensureStarted()

        when (intent?.action) {
            ACTION_OPEN_FILES -> {
                controller.requestOpenFiles()
            }

            PhoneNotifications.ACTION_NOTICE_PRESS -> {
                val computerId = intent.getStringExtra(PhoneNotifications.EXTRA_COMPUTER_ID)
                val key = intent.getStringExtra(PhoneNotifications.EXTRA_NOTICE_KEY)

                if (computerId != null && key != null) {
                    controller.tellWordAsync(computerId, Word.NoticePressed(key, null))
                }
            }
        }

        startActivity(
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
        )
        finish()
    }

    companion object {
        const val ACTION_OPEN_FILES = "org.vde.phone.internal.OPEN_FILES"
    }
}
