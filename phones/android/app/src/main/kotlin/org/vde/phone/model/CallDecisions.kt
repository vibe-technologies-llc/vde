package org.vde.phone.model

object CallDecisions {
    const val MODE_NORMAL = 0
    const val MODE_RINGTONE = 1
    const val MODE_IN_CALL = 2
    const val MODE_IN_COMMUNICATION = 3
    const val MODE_CALL_SCREENING = 4
    const val MIN_SDK_FOR_CALL_DETECTION = 31

    fun supportsCallDetection(sdkInt: Int): Boolean = sdkInt >= MIN_SDK_FOR_CALL_DETECTION

    fun isCallMode(audioMode: Int): Boolean =
        audioMode == MODE_RINGTONE ||
            audioMode == MODE_IN_CALL ||
            audioMode == MODE_IN_COMMUNICATION ||
            audioMode == MODE_CALL_SCREENING

    fun shouldSendToComputer(
        sdkInt: Int,
        enabledInApp: Boolean,
        isNear: Boolean,
        computerAllowsPauseForCalls: Boolean,
    ): Boolean =
        supportsCallDetection(sdkInt) &&
            enabledInApp &&
            isNear &&
            computerAllowsPauseForCalls
}

class CallStateTracker {
    private var lastAudioMode: Int = CallDecisions.MODE_NORMAL
    private var reportedActive: Boolean = false

    fun onModeChanged(audioMode: Int, enabledInApp: Boolean): Boolean? {
        lastAudioMode = audioMode

        val wantActive = enabledInApp && CallDecisions.isCallMode(audioMode)

        if (wantActive == reportedActive) {
            return null
        }

        reportedActive = wantActive
        return wantActive
    }

    fun onEnabledChanged(enabledInApp: Boolean): Boolean? =
        onModeChanged(lastAudioMode, enabledInApp)

    fun currentActive(enabledInApp: Boolean): Boolean =
        enabledInApp && CallDecisions.isCallMode(lastAudioMode)
}
