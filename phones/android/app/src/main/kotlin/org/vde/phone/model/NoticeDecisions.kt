package org.vde.phone.model

object NoticeDecisions {
    private const val MIRRORED_ID_BASE = 30_000
    private const val MIRRORED_ID_SPAN = 30_000

    fun shouldMirrorLocalNotification(
        packageName: String,
        ownPackageName: String,
        isOngoing: Boolean,
        isGroupSummary: Boolean,
        isForegroundService: Boolean,
        isLocalOnly: Boolean,
        isPhoneLookedAt: Boolean,
        isAlreadyMirrored: Boolean,
        title: String,
        text: String,
    ): Boolean {
        if (packageName == ownPackageName) {
            return false
        }

        if (isOngoing || isGroupSummary || isForegroundService || isLocalOnly) {
            return false
        }

        if (isPhoneLookedAt && !isAlreadyMirrored) {
            return false
        }

        return title.isNotBlank() || text.isNotBlank()
    }

    fun remoteNotificationId(computerId: String, noticeKey: String): Int {
        val hash = (computerId.hashCode() * 31) xor noticeKey.hashCode()

        return MIRRORED_ID_BASE + (hash and 0x7FFF_FFFF) % MIRRORED_ID_SPAN
    }
}
