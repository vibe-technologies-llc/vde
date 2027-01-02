package org.vde.phone.data

import android.content.Context
import android.os.Build

class AppPreferences(context: Context) {
    private val prefs = context.getSharedPreferences("vde_phone_prefs", Context.MODE_PRIVATE)

    fun phoneName(): String {
        val saved = prefs.getString(KEY_PHONE_NAME, null)

        if (!saved.isNullOrBlank()) {
            return saved
        }

        return Build.MODEL?.takeIf { it.isNotBlank() } ?: "Android phone"
    }

    fun setPhoneName(name: String) {
        prefs.edit().putString(KEY_PHONE_NAME, name.trim()).apply()
    }

    fun selectedComputerId(): String? = prefs.getString(KEY_SELECTED_COMPUTER, null)

    fun setSelectedComputerId(id: String?) {
        prefs.edit().putString(KEY_SELECTED_COMPUTER, id).apply()
    }

    fun lastSeenMs(computerId: String): Long? {
        val value = prefs.getLong("last_seen_$computerId", -1L)

        return if (value >= 0L) value else null
    }

    fun setLastSeen(computerId: String, timestampMs: Long, networkName: String?) {
        prefs.edit()
            .putLong("last_seen_$computerId", timestampMs)
            .apply {
                if (networkName != null) {
                    putString("last_net_$computerId", networkName)
                }
            }
            .apply()
    }

    fun lastNetworkName(computerId: String): String? = prefs.getString("last_net_$computerId", null)

    fun pairedAtMs(computerId: String): Long? {
        val value = prefs.getLong("paired_at_$computerId", -1L)

        return if (value >= 0L) value else null
    }

    fun setPairedAt(computerId: String, timestampMs: Long) {
        prefs.edit().putLong("paired_at_$computerId", timestampMs).apply()
    }

    fun forgetComputer(computerId: String) {
        prefs.edit()
            .remove("last_seen_$computerId")
            .remove("last_net_$computerId")
            .remove("paired_at_$computerId")
            .apply()
    }

    fun isTileAdded(): Boolean = prefs.getBoolean(KEY_TILE_ADDED, false)

    fun setTileAdded(added: Boolean) {
        prefs.edit().putBoolean(KEY_TILE_ADDED, added).apply()
    }

    fun touchpadSpeed(): Float = prefs.getFloat(KEY_TOUCHPAD_SPEED, 0f).coerceIn(-1f, 1f)

    fun setTouchpadSpeed(speed: Float) {
        prefs.edit().putFloat(KEY_TOUCHPAD_SPEED, speed.coerceIn(-1f, 1f)).apply()
    }

    fun touchpadNaturalScroll(): Boolean = prefs.getBoolean(KEY_TOUCHPAD_NATURAL_SCROLL, true)

    fun setTouchpadNaturalScroll(natural: Boolean) {
        prefs.edit().putBoolean(KEY_TOUCHPAD_NATURAL_SCROLL, natural).apply()
    }

    fun presentationVolumeKeys(): Boolean = prefs.getBoolean(KEY_PRESENTATION_VOLUME_KEYS, false)

    fun setPresentationVolumeKeys(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_PRESENTATION_VOLUME_KEYS, enabled).apply()
    }

    fun pauseMediaDuringCalls(): Boolean = prefs.getBoolean(KEY_PAUSE_MEDIA_DURING_CALLS, true)

    fun setPauseMediaDuringCalls(enabled: Boolean) {
        prefs.edit().putBoolean(KEY_PAUSE_MEDIA_DURING_CALLS, enabled).apply()
    }

    fun clearAll() {
        prefs.edit().clear().apply()
    }

    companion object {
        private const val KEY_PHONE_NAME = "phone_name"
        private const val KEY_SELECTED_COMPUTER = "selected_computer"
        private const val KEY_TILE_ADDED = "tile_added"
        private const val KEY_TOUCHPAD_SPEED = "touchpad_speed"
        private const val KEY_TOUCHPAD_NATURAL_SCROLL = "touchpad_natural_scroll"
        private const val KEY_PRESENTATION_VOLUME_KEYS = "presentation_volume_keys"
        private const val KEY_PAUSE_MEDIA_DURING_CALLS = "pause_media_during_calls"
    }
}
