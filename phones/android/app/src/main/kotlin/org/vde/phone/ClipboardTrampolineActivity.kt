package org.vde.phone

import android.app.Activity
import android.content.ClipboardManager
import android.os.Bundle
import android.widget.Toast
import org.vde.phone.service.PhoneNotifications

class ClipboardTrampolineActivity : Activity() {
    private var handled = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)

        if (!hasFocus || handled) {
            return
        }

        handled = true

        val controller = (application as VdeApplication).controller
        val computerId =
            intent.getStringExtra(PhoneNotifications.EXTRA_COMPUTER_ID)
                ?: controller.state.value.activeComputer?.id
        val computer = controller.state.value.computers.firstOrNull { it.id == computerId }
        val clipboard = getSystemService(ClipboardManager::class.java)
        val clip = clipboard?.primaryClip
        val text =
            if (clip != null && clip.itemCount > 0) {
                clip.getItemAt(0).coerceToText(this)?.toString().orEmpty()
            } else {
                ""
            }

        if (computer == null) {
            Toast.makeText(this, R.string.share_no_computer, Toast.LENGTH_SHORT).show()
        } else if (text.isEmpty()) {
            Toast.makeText(this, R.string.home_clipboard_empty, Toast.LENGTH_SHORT).show()
        } else {
            controller.sendClipboardText(text, computer.id)
            val msg =
                if (computer.isNear) {
                    getString(R.string.home_clipboard_sent, computer.name)
                } else {
                    getString(R.string.share_queued_for, computer.name)
                }

            Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
        }

        finish()
    }
}
