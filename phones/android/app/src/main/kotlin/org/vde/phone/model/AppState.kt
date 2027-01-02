package org.vde.phone.model

enum class PermissionKind {
    LOCAL_NETWORK,
    CAMERA,
    NOTIFICATIONS,
    NOTIFICATION_ACCESS,
    ALL_FILES_ACCESS,
}

enum class HomeMode {
    EMPTY,
    CONNECTED,
    AWAY,
}

enum class ComputerPower {
    SEND_FILES,
    OPEN_LINKS,
    SET_CLIPBOARD,
    SHOW_NOTICES,
    ACT_ON_NOTICES,
    SHOW_PLAYING,
    CONTROL_PLAYING,
    SHOW_BATTERY,
    RING,
    STEER,
    PAUSE_FOR_CALLS,
    BROWSE_FILES,
}

enum class PairingErrorKind {
    CODE_TOO_OLD,
    CODE_USED,
    WRONG_CODE,
    UNREACHABLE,
    OTHER_COMPUTER,
    COMPUTER_TOO_OLD,
    PHONE_TOO_OLD,
    TOO_MANY_KNOWN,
}

sealed interface PairingState {
    data object Idle : PairingState

    data class Connecting(val computerName: String?) : PairingState

    data class Failed(val error: PairingErrorKind) : PairingState
}

enum class TransferDirection {
    TO_COMPUTER,
    FROM_COMPUTER,
}

enum class TransferFailureKind {
    NO_ROOM,
    NOT_ALLOWED,
    REFUSED,
    TOO_MANY_AT_ONCE,
    CANCELLED,
    UNREADABLE,
    UNWRITABLE,
    SPOILT,
    EXPIRED,
    OTHER,
}

data class TransferRecord(
    val id: String,
    val transferId: String?,
    val computerId: String,
    val direction: TransferDirection,
    val names: List<String>,
    val count: Int,
    val bytesTransferred: Long,
    val totalBytes: Long,
    val startedAtMs: Long,
    val updatedAtMs: Long,
    val status: TransferStatus,
    val speedBytesPerSec: Long = 0L,
    val remainingSeconds: Long? = null,
    val paused: Boolean = false,
    val brokeOffPercent: Int? = null,
    val failureKind: TransferFailureKind? = null,
    val neededBytes: Long? = null,
    val freeBytes: Long? = null,
    val completedUri: String? = null,
    val mimeType: String? = null,
    val queuedItemId: String? = null,
) {
    val displayTitle: String
        get() =
            when {
                names.size == 1 -> names.first()
                names.isEmpty() -> "$count files"
                else -> names.first()
            }

    val percent: Int
        get() =
            if (totalBytes <= 0L) {
                0
            } else {
                ((bytesTransferred.toDouble() / totalBytes.toDouble()) * 100.0)
                    .toInt()
                    .coerceIn(0, 100)
            }
}

enum class TransferStatus {
    ACTIVE,
    QUEUED,
    FAILED,
    DONE,
}

enum class ActivityKind {
    FILES,
    LINK,
    CLIPBOARD,
}

data class ActivityEntry(
    val id: String,
    val computerId: String,
    val direction: TransferDirection,
    val kind: ActivityKind,
    val title: String,
    val itemCount: Int = 1,
    val isAllPhotos: Boolean = false,
    val sizeBytes: Long = 0L,
    val timestampMs: Long,
    val openUrl: String? = null,
    val contentUri: String? = null,
    val mimeType: String? = null,
)

data class RemotePlayerState(
    val computerId: String,
    val key: String,
    val name: String,
    val title: String,
    val artist: String,
    val album: String,
    val isPlaying: Boolean,
    val positionMs: Long?,
    val lengthMs: Long?,
    val artPictureId: String?,
    val artBytes: ByteArray?,
    val canPlayPause: Boolean,
    val canNext: Boolean,
    val canPrevious: Boolean,
    val canSeek: Boolean,
) {
    val progressFraction: Float
        get() {
            val pos = positionMs ?: return 0f
            val len = lengthMs ?: return 0f

            if (len <= 0L) {
                return 0f
            }

            return (pos.toFloat() / len.toFloat()).coerceIn(0f, 1f)
        }
}

data class ComputerUi(
    val id: String,
    val name: String,
    val isNear: Boolean,
    val batteryPercent: Int? = null,
    val batteryCharging: Boolean = false,
    val networkName: String? = null,
    val lastSeenMs: Long? = null,
    val pairedAtMs: Long? = null,
    val may: Set<ComputerPower> = emptySet(),
    val allows: Set<ComputerPower> = emptySet(),
    val typedPlaces: List<String> = emptyList(),
)

data class AppUiState(
    val computers: List<ComputerUi> = emptyList(),
    val selectedComputerId: String? = null,
    val phoneName: String = "Android phone",
    val pairingState: PairingState = PairingState.Idle,
    val copiedByComputer: Map<String, String> = emptyMap(),
    val playerByComputer: Map<String, RemotePlayerState> = emptyMap(),
    val activities: List<ActivityEntry> = emptyList(),
    val transfers: List<TransferRecord> = emptyList(),
    val queuedItems: List<QueuedItem> = emptyList(),
    val ringingFromComputerId: String? = null,
    val ringingComputerId: String? = null,
    val localNetworkGranted: Boolean = true,
    val notificationAccessGranted: Boolean = false,
    val allFilesAccessGranted: Boolean = false,
    val postNotificationsGranted: Boolean = true,
    val tileAdded: Boolean = false,
    val currentNetworkName: String? = null,
    val snackbarMessage: String? = null,
    val pendingExternalPair: PendingExternalPair? = null,
    val keyLostNotice: Boolean = false,
    val openFilesRequested: Boolean = false,
    val touchpadSpeed: Float = 0f,
    val touchpadNaturalScroll: Boolean = true,
    val presentationVolumeKeys: Boolean = false,
    val pauseMediaDuringCalls: Boolean = true,
    val callDetectionSupported: Boolean = true,
) {
    val activeComputer: ComputerUi?
        get() =
            computers.firstOrNull { it.id == selectedComputerId }
                ?: computers.firstOrNull()
}

object PageStateDecisions {
    fun homeMode(state: AppUiState): HomeMode {
        val computer = state.activeComputer ?: return HomeMode.EMPTY

        if (!computer.isNear) {
            return HomeMode.AWAY
        }

        val hasActivity = state.activities.any { it.computerId == computer.id }
        val hasTransfers = state.transfers.any { it.computerId == computer.id }
        val hasClipboard = !state.copiedByComputer[computer.id].isNullOrEmpty()
        val hasPlayer = state.playerByComputer[computer.id] != null
        val hasWaiting = state.queuedItems.any { it.computerId == computer.id }

        return if (hasActivity || hasTransfers || hasClipboard || hasPlayer || hasWaiting) {
            HomeMode.CONNECTED
        } else {
            HomeMode.EMPTY
        }
    }

    fun waitingForActive(state: AppUiState): List<QueuedItem> {
        val id = state.activeComputer?.id ?: return emptyList()

        return state.queuedItems.filter { it.computerId == id }
    }

    fun latestForActive(state: AppUiState, limit: Int = 6): List<ActivityEntry> {
        val id = state.activeComputer?.id ?: return emptyList()

        return state.activities
            .filter { it.computerId == id }
            .sortedByDescending { it.timestampMs }
            .take(limit)
    }

    fun transfersForActive(state: AppUiState): List<TransferRecord> {
        val id = state.activeComputer?.id ?: return emptyList()

        return state.transfers.filter { it.computerId == id }
    }

    fun shouldShowNotificationSetupCard(state: AppUiState): Boolean =
        !state.notificationAccessGranted

    fun shouldShowTileSetupCard(state: AppUiState): Boolean = !state.tileAdded

    fun isRecentlyPaired(computer: ComputerUi, nowMs: Long): Boolean {
        val pairedAt = computer.pairedAtMs ?: return false

        return nowMs - pairedAt < 120_000L
    }
}
