package org.vde.phone.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.BatteryManager
import org.vde.phone.model.BatteryDecisions
import org.vde.phone.model.BatterySnapshot
import org.vde.phone.model.ComputerPower
import vde.bridge.Word

class BatteryBridge(
    private val context: Context,
    private val controller: PhoneController,
) {
    @Volatile
    private var lastSnapshot: BatterySnapshot? = null
    private var registered = false

    private val receiver =
        object : BroadcastReceiver() {
            override fun onReceive(ctx: Context, intent: Intent) {
                val snapshot = parseIntent(intent) ?: return

                if (BatteryDecisions.shouldReport(lastSnapshot, snapshot)) {
                    lastSnapshot = snapshot
                    broadcastToNearComputers(snapshot)
                }
            }
        }

    fun start() {
        if (registered) {
            return
        }

        registered = true
        val sticky = context.registerReceiver(receiver, IntentFilter(Intent.ACTION_BATTERY_CHANGED))

        sticky?.let { parseIntent(it) }?.let { snapshot ->
            lastSnapshot = snapshot
            broadcastToNearComputers(snapshot)
        }
    }

    fun stop() {
        if (!registered) {
            return
        }

        registered = false
        try {
            context.unregisterReceiver(receiver)
        } catch (_: IllegalArgumentException) {
        }
    }

    fun sendCurrentTo(computerId: String) {
        val computer = controller.state.value.computers.firstOrNull { it.id == computerId } ?: return

        if (!computer.may.contains(ComputerPower.SHOW_BATTERY)) {
            return
        }

        val snapshot =
            lastSnapshot
                ?: context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))?.let {
                    parseIntent(it)
                }
                ?: return

        lastSnapshot = snapshot
        controller.tellWordAsync(
            computerId,
            Word.Battery(snapshot.percent.toUByte(), snapshot.isCharging),
        )
    }

    private fun broadcastToNearComputers(snapshot: BatterySnapshot) {
        for (computer in controller.state.value.computers) {
            if (computer.isNear && computer.may.contains(ComputerPower.SHOW_BATTERY)) {
                controller.tellWordAsync(
                    computer.id,
                    Word.Battery(snapshot.percent.toUByte(), snapshot.isCharging),
                )
            }
        }
    }

    private fun parseIntent(intent: Intent): BatterySnapshot? {
        val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, -1)
        val status = intent.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
        val charging =
            status == BatteryManager.BATTERY_STATUS_CHARGING ||
                status == BatteryManager.BATTERY_STATUS_FULL

        return BatteryDecisions.normalize(level, scale, charging)
    }
}
