package org.vde.phone

import android.app.Application
import org.vde.phone.service.BatteryBridge
import org.vde.phone.service.CallBridge
import org.vde.phone.service.MediaBridge
import org.vde.phone.service.NoticeBridge
import org.vde.phone.service.PhoneController
import org.vde.phone.service.PhoneRinger

class VdeApplication : Application() {
    val controller: PhoneController by lazy { PhoneController(this) }
    val batteryBridge: BatteryBridge by lazy { BatteryBridge(this, controller) }
    val callBridge: CallBridge by lazy { CallBridge(this, controller) }
    val ringer: PhoneRinger by lazy { PhoneRinger(this) }
    val mediaBridge: MediaBridge by lazy { MediaBridge(this, controller) }
    val noticeBridge: NoticeBridge by lazy { NoticeBridge(this, controller) }

    override fun onCreate() {
        super.onCreate()
        controller.onRingWord = { _, rings ->
            if (rings) {
                ringer.startRinging()
            } else {
                ringer.stopRinging()
            }
        }
        controller.onRemotePlayerChanged = { computerId, player ->
            mediaBridge.publishRemotePlayer(computerId, player)
        }
        controller.onPlayerOrderedFromComputer = { computerId, key, command ->
            mediaBridge.handleOrderFromComputer(computerId, key, command)
        }
        controller.onNoticeWordFromComputer = { computerId, word ->
            noticeBridge.handleWordFromComputer(computerId, word)
        }
        controller.onPictureArrivedHook = { computerId, pictureId ->
            noticeBridge.onPictureArrived(computerId, pictureId)
        }
        controller.onFreshComputerConnection = { computerId ->
            batteryBridge.sendCurrentTo(computerId)
            mediaBridge.pushActiveLocalPlayersTo(computerId)
            noticeBridge.pushActiveLocalNoticesTo(computerId)
            callBridge.sendCurrentTo(computerId)
        }
        controller.onPauseMediaDuringCallsChanged = { enabled ->
            callBridge.onSettingChanged(enabled)
        }
        controller.ensureStarted()
        batteryBridge.start()
        callBridge.start()
        mediaBridge.startLocalObservation()
        noticeBridge.attachToListener()
    }
}
