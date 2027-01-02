package org.vde.phone.service

import android.content.Context
import android.media.AudioManager
import android.os.Build
import java.util.concurrent.Executors
import org.vde.phone.model.CallDecisions
import org.vde.phone.model.CallStateTracker
import org.vde.phone.model.ComputerPower
import vde.bridge.Word

class CallBridge(
    private val context: Context,
    private val controller: PhoneController,
) {
    private val audioManager = context.getSystemService(AudioManager::class.java)
    private val executor = Executors.newSingleThreadExecutor()
    private val tracker = CallStateTracker()
    private val lock = Any()
    private var modeListener: Any? = null

    fun start() {
        if (!CallDecisions.supportsCallDetection(Build.VERSION.SDK_INT)) {
            return
        }

        val audio = audioManager ?: return

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val listener =
                AudioManager.OnModeChangedListener { mode ->
                    handleMode(mode)
                }

            synchronized(lock) {
                if (modeListener != null) {
                    return
                }

                modeListener = listener
            }

            runCatching {
                audio.addOnModeChangedListener(executor, listener)
                handleMode(audio.mode)
            }
        }
    }

    fun stop() {
        val audio = audioManager ?: return
        val existing =
            synchronized(lock) {
                val prev = modeListener

                modeListener = null
                prev
            }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            existing is AudioManager.OnModeChangedListener
        ) {
            runCatching { audio.removeOnModeChangedListener(existing) }
        }
    }

    fun onSettingChanged(enabled: Boolean) {
        if (!CallDecisions.supportsCallDetection(Build.VERSION.SDK_INT)) {
            return
        }

        val next =
            synchronized(lock) {
                tracker.onEnabledChanged(enabled)
            } ?: return

        broadcastCallState(next, forceWhenFalse = !enabled)
    }

    fun sendCurrentTo(computerId: String) {
        if (!CallDecisions.supportsCallDetection(Build.VERSION.SDK_INT)) {
            return
        }

        val state = controller.state.value
        val computer = state.computers.firstOrNull { it.id == computerId } ?: return

        if (!CallDecisions.shouldSendToComputer(
                sdkInt = Build.VERSION.SDK_INT,
                enabledInApp = state.pauseMediaDuringCalls,
                isNear = computer.isNear,
                computerAllowsPauseForCalls = computer.allows.contains(ComputerPower.PAUSE_FOR_CALLS),
            )
        ) {
            return
        }

        val active =
            synchronized(lock) {
                tracker.currentActive(state.pauseMediaDuringCalls)
            }

        if (active) {
            controller.tellWordAsync(computerId, Word.Call(isOn = true))
        }
    }

    private fun handleMode(mode: Int) {
        val enabled = controller.state.value.pauseMediaDuringCalls
        val next =
            synchronized(lock) {
                tracker.onModeChanged(mode, enabled)
            } ?: return

        broadcastCallState(next, forceWhenFalse = false)
    }

    private fun broadcastCallState(isOn: Boolean, forceWhenFalse: Boolean) {
        val state = controller.state.value

        for (computer in state.computers) {
            val allowed = computer.allows.contains(ComputerPower.PAUSE_FOR_CALLS)

            if (!computer.isNear || !allowed) {
                continue
            }

            if (forceWhenFalse && !isOn) {
                controller.tellWordAsync(computer.id, Word.Call(isOn = false))
            } else if (CallDecisions.shouldSendToComputer(
                    sdkInt = Build.VERSION.SDK_INT,
                    enabledInApp = state.pauseMediaDuringCalls,
                    isNear = computer.isNear,
                    computerAllowsPauseForCalls = allowed,
                )
            ) {
                controller.tellWordAsync(computer.id, Word.Call(isOn = isOn))
            }
        }
    }
}
