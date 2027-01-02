package org.vde.phone.service

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.os.Build
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import org.vde.phone.R

class PhoneRinger(private val context: Context) {
    private val lock = Any()
    private var player: MediaPlayer? = null

    @Volatile
    var isRinging: Boolean = false
        private set

    fun startRinging() {
        synchronized(lock) {
            if (isRinging) {
                return
            }

            isRinging = true
            startAudioLocked()
            startVibrationLocked()
        }
    }

    fun stopRinging() {
        synchronized(lock) {
            isRinging = false
            try {
                player?.stop()
            } catch (_: IllegalStateException) {
            }
            try {
                player?.release()
            } catch (_: Exception) {
            }
            player = null
            stopVibrationLocked()
        }
    }

    private fun startAudioLocked() {
        try {
            val afd = context.resources.openRawResourceFd(R.raw.vde_ring) ?: return
            val mp = MediaPlayer()

            mp.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ALARM)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build(),
            )
            afd.use { descriptor ->
                mp.setDataSource(descriptor.fileDescriptor, descriptor.startOffset, descriptor.length)
            }
            mp.isLooping = true
            mp.prepare()
            mp.start()
            player = mp
        } catch (_: Exception) {
            player = null
        }
    }

    private fun startVibrationLocked() {
        try {
            val vibrator = obtainVibrator() ?: return

            if (!vibrator.hasVibrator()) {
                return
            }

            val timings = longArrayOf(0L, 450L, 350L, 450L, 800L)
            val effect = VibrationEffect.createWaveform(timings, 0)

            vibrator.vibrate(effect)
        } catch (_: Exception) {
        }
    }

    private fun stopVibrationLocked() {
        try {
            obtainVibrator()?.cancel()
        } catch (_: Exception) {
        }
    }

    @Suppress("DEPRECATION")
    private fun obtainVibrator(): Vibrator? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            context.getSystemService(VibratorManager::class.java)?.defaultVibrator
        } else {
            context.getSystemService(Vibrator::class.java)
        }
}
