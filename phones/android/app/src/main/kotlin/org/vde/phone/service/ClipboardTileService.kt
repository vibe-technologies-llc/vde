package org.vde.phone.service

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import org.vde.phone.ClipboardTrampolineActivity
import org.vde.phone.R
import org.vde.phone.VdeApplication

class ClipboardTileService : TileService() {
    override fun onTileAdded() {
        super.onTileAdded()
        (application as VdeApplication).controller.markTileAdded()
        updateTileState()
    }

    override fun onStartListening() {
        super.onStartListening()
        updateTileState()
    }

    override fun onClick() {
        super.onClick()
        val controller = (application as VdeApplication).controller
        val active = controller.state.value.activeComputer ?: return
        val intent =
            Intent(this, ClipboardTrampolineActivity::class.java).apply {
                putExtra(PhoneNotifications.EXTRA_COMPUTER_ID, active.id)
                flags = Intent.FLAG_ACTIVITY_NEW_TASK
            }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            val pending =
                PendingIntent.getActivity(
                    this,
                    REQUEST_CODE,
                    intent,
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
                )

            startActivityAndCollapse(pending)
        } else {
            launchLegacy(intent)
        }
    }

    @SuppressLint("StartActivityAndCollapseDeprecated")
    @Suppress("DEPRECATION")
    private fun launchLegacy(intent: Intent) {
        startActivityAndCollapse(intent)
    }

    private fun updateTileState() {
        val tile = qsTile ?: return
        val computer = (application as VdeApplication).controller.state.value.activeComputer

        tile.label = getString(R.string.tile_clipboard_label)

        if (computer != null) {
            tile.state = if (computer.isNear) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            tile.subtitle = getString(R.string.tile_clipboard_subtitle, computer.name)
        } else {
            tile.state = Tile.STATE_UNAVAILABLE
            tile.subtitle = getString(R.string.tile_clipboard_unpaired)
        }

        tile.updateTile()
    }

    companion object {
        private const val REQUEST_CODE = 42

        fun requestUpdate(context: Context) {
            runCatching {
                requestListeningState(context, ComponentName(context, ClipboardTileService::class.java))
            }
        }
    }
}
