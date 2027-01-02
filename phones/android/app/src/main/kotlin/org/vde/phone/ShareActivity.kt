package org.vde.phone

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.widget.Toast
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import org.vde.phone.data.StageSharedResult
import org.vde.phone.model.LinkSafety
import org.vde.phone.model.QueuedFile
import org.vde.phone.model.ShareBatchError
import org.vde.phone.model.ShareIntakePolicy
import org.vde.phone.model.ShareUriDecision

class ShareActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val controller = (application as VdeApplication).controller

        controller.ensureStarted()

        val computer = controller.state.value.activeComputer

        if (computer == null) {
            Toast.makeText(this, R.string.share_no_computer, Toast.LENGTH_SHORT).show()
            startActivity(Intent(this, MainActivity::class.java))
            finish()
            return
        }

        val incoming = intent

        if (incoming == null) {
            Toast.makeText(this, R.string.share_nothing_taken, Toast.LENGTH_SHORT).show()
            finish()
            return
        }

        val uris = collectSharedUris(incoming)
        val sharedText = incoming.getStringExtra(Intent.EXTRA_TEXT)

        if (uris.isNotEmpty()) {
            val countError = ShareIntakePolicy.checkFileCount(uris.size)

            if (countError == ShareBatchError.TOO_MANY_FILES) {
                Toast.makeText(this, R.string.share_too_many, Toast.LENGTH_SHORT).show()
                finish()
                return
            }

            val allowedUris =
                uris.filter { uri ->
                    ShareIntakePolicy.validateUri(uri.scheme, uri.authority, packageName) ==
                        ShareUriDecision.Allowed && isReadableWithSenderRights(uri)
                }

            if (allowedUris.isEmpty()) {
                Toast.makeText(this, R.string.share_nothing_taken, Toast.LENGTH_SHORT).show()
                finish()
                return
            }

            val computerId = computer.id
            val computerName = computer.name
            val computerNear = computer.isNear
            val appContext = applicationContext

            CoroutineScope(Dispatchers.IO).launch {
                val staged = mutableListOf<QueuedFile>()
                var remainingBudget = ShareIntakePolicy.MAX_SHARED_TOTAL_BYTES
                var hitTooLarge = false

                for (uri in allowedUris) {
                    when (val res = controller.outboxStorage.stageSharedUri(uri, remainingBudget)) {
                        is StageSharedResult.Staged -> {
                            staged.add(res.file)
                            remainingBudget -= res.file.sizeBytes
                        }
                        StageSharedResult.TooLarge -> {
                            hitTooLarge = true
                            break
                        }
                        StageSharedResult.Rejected -> Unit
                    }
                }

                val message =
                    when {
                        staged.isNotEmpty() -> {
                            controller.enqueueStagedFiles(computerId, staged)
                            if (computerNear) {
                                appContext.getString(R.string.share_sent_to, computerName)
                            } else {
                                appContext.getString(R.string.share_queued_for, computerName)
                            }
                        }
                        hitTooLarge -> appContext.getString(R.string.share_too_large)
                        else -> appContext.getString(R.string.share_nothing_taken)
                    }

                runOnUiThread {
                    Toast.makeText(appContext, message, Toast.LENGTH_SHORT).show()
                }
            }

            finish()
            return
        }

        if (sharedText != null) {
            val validText = ShareIntakePolicy.checkTextLength(sharedText)

            if (validText == null) {
                val msg =
                    if (sharedText.length > ShareIntakePolicy.MAX_SHARED_TEXT_CHARS) {
                        R.string.share_text_too_long
                    } else {
                        R.string.share_nothing_taken
                    }

                Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
                finish()
                return
            }

            if (LinkSafety.looksLikeWebLink(validText)) {
                controller.sendLink(validText, computer.id)
            } else {
                controller.sendClipboardText(validText, computer.id)
            }

            val message =
                if (computer.isNear) {
                    getString(R.string.share_sent_to, computer.name)
                } else {
                    getString(R.string.share_queued_for, computer.name)
                }

            Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
            finish()
            return
        }

        Toast.makeText(this, R.string.share_nothing_taken, Toast.LENGTH_SHORT).show()
        finish()
    }

    private fun isReadableWithSenderRights(uri: Uri): Boolean {
        val granted =
            checkUriPermission(
                uri,
                Process.myPid(),
                Process.myUid(),
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            ) == PackageManager.PERMISSION_GRANTED

        if (granted) {
            return true
        }

        val flagSet = (intent.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION) != 0

        return flagSet
    }

    private fun collectSharedUris(incoming: Intent): List<Uri> =
        when (incoming.action) {
            Intent.ACTION_SEND -> listOfNotNull(readStreamUri(incoming))
            Intent.ACTION_SEND_MULTIPLE -> readStreamUris(incoming)
            else -> emptyList()
        }

    private fun readStreamUri(intent: Intent): Uri? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra(Intent.EXTRA_STREAM)
        }

    private fun readStreamUris(intent: Intent): List<Uri> =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()
        }
}
