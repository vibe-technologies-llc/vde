package org.vde.phone.service

import android.content.ComponentName
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSession
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.Looper
import java.io.ByteArrayOutputStream
import java.util.concurrent.ConcurrentHashMap
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.RemotePlayerState
import vde.bridge.Player
import vde.bridge.PlayerCommand
import vde.bridge.PlayerPower
import vde.bridge.PlayerState
import vde.bridge.Word

class MediaBridge(
    private val context: Context,
    private val controller: PhoneController,
) {
    private val mainHandler = Handler(Looper.getMainLooper())
    private val trackedControllers = ConcurrentHashMap<String, TrackedSession>()
    private val sessionManager = context.getSystemService(MediaSessionManager::class.java)
    private var remoteSession: MediaSession? = null
    private var activeRemoteComputerId: String? = null
    private var activeRemotePlayerKey: String? = null
    private var listening = false

    private data class TrackedSession(
        val key: String,
        val mediaController: MediaController,
        val callback: MediaController.Callback,
    )

    private val activeSessionsListener =
        MediaSessionManager.OnActiveSessionsChangedListener { controllers ->
            updateTrackedSessions(controllers.orEmpty())
        }

    fun startLocalObservation() {
        if (listening || sessionManager == null) {
            return
        }

        if (!PhoneController.isNotificationListenerEnabled(context)) {
            return
        }

        val component = ComponentName(context, VdeNotificationListenerService::class.java)

        try {
            sessionManager.addOnActiveSessionsChangedListener(
                activeSessionsListener,
                component,
                mainHandler,
            )
            listening = true
            val current = sessionManager.getActiveSessions(component)

            updateTrackedSessions(current)
        } catch (_: SecurityException) {
            listening = false
        }
    }

    fun stopLocalObservation() {
        if (listening && sessionManager != null) {
            try {
                sessionManager.removeOnActiveSessionsChangedListener(activeSessionsListener)
            } catch (_: Exception) {
            }
            listening = false
        }

        for ((_, tracked) in trackedControllers) {
            try {
                tracked.mediaController.unregisterCallback(tracked.callback)
            } catch (_: Exception) {
            }
        }

        trackedControllers.clear()
    }

    fun publishRemotePlayer(computerId: String, player: RemotePlayerState?) {
        mainHandler.post {
            if (player == null) {
                if (activeRemoteComputerId == computerId) {
                    releaseRemoteSession()
                }

                return@post
            }

            activeRemoteComputerId = computerId
            activeRemotePlayerKey = player.key

            val session =
                remoteSession
                    ?: MediaSession(context, REMOTE_SESSION_TAG).also { created ->
                        created.setCallback(
                            object : MediaSession.Callback() {
                                override fun onPlay() {
                                    sendRemoteOrder(PlayerCommand.Play)
                                }

                                override fun onPause() {
                                    sendRemoteOrder(PlayerCommand.Pause)
                                }

                                override fun onSkipToNext() {
                                    sendRemoteOrder(PlayerCommand.Next)
                                }

                                override fun onSkipToPrevious() {
                                    sendRemoteOrder(PlayerCommand.Previous)
                                }

                                override fun onStop() {
                                    sendRemoteOrder(PlayerCommand.Stop)
                                }

                                override fun onSeekTo(pos: Long) {
                                    sendRemoteOrder(PlayerCommand.SeekTo(pos.coerceAtLeast(0L).toULong()))
                                }
                            },
                            mainHandler,
                        )
                        remoteSession = created
                    }

            val metadataBuilder =
                MediaMetadata.Builder()
                    .putString(MediaMetadata.METADATA_KEY_TITLE, player.title)
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, player.artist)
                    .putString(MediaMetadata.METADATA_KEY_ALBUM, player.album)

            player.lengthMs?.let { metadataBuilder.putLong(MediaMetadata.METADATA_KEY_DURATION, it) }
            player.artBytes?.let { bytes ->
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { bmp ->
                    metadataBuilder.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, bmp)
                }
            }

            var actions = 0L

            if (player.canPlayPause) {
                actions = actions or PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE
            }
            if (player.canNext) {
                actions = actions or PlaybackState.ACTION_SKIP_TO_NEXT
            }
            if (player.canPrevious) {
                actions = actions or PlaybackState.ACTION_SKIP_TO_PREVIOUS
            }
            if (player.canSeek) {
                actions = actions or PlaybackState.ACTION_SEEK_TO
            }

            val playbackState =
                PlaybackState.Builder()
                    .setActions(actions)
                    .setState(
                        if (player.isPlaying) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                        player.positionMs ?: PlaybackState.PLAYBACK_POSITION_UNKNOWN,
                        if (player.isPlaying) 1.0f else 0.0f,
                    )
                    .build()

            session.setMetadata(metadataBuilder.build())
            session.setPlaybackState(playbackState)
            session.isActive = true
        }
    }

    fun observeExternalController(key: String, mediaController: MediaController) {
        val existing = trackedControllers.remove(key)

        if (existing != null) {
            try {
                existing.mediaController.unregisterCallback(existing.callback)
            } catch (_: Exception) {
            }
        }

        val callback =
            object : MediaController.Callback() {
                override fun onMetadataChanged(metadata: MediaMetadata?) {
                    broadcastControllerState(key, mediaController)
                }

                override fun onPlaybackStateChanged(state: PlaybackState?) {
                    broadcastControllerState(key, mediaController)
                }

                override fun onSessionDestroyed() {
                    trackedControllers.remove(key)
                    broadcastPlayingEnded(key)
                }
            }

        mediaController.registerCallback(callback, mainHandler)
        trackedControllers[key] = TrackedSession(key, mediaController, callback)
        broadcastControllerState(key, mediaController)
    }

    fun stopObservingExternalController(key: String) {
        val removed = trackedControllers.remove(key) ?: return

        try {
            removed.mediaController.unregisterCallback(removed.callback)
        } catch (_: Exception) {
        }
        broadcastPlayingEnded(key)
    }

    fun pushActiveLocalPlayersTo(computerId: String) {
        val computer = controller.state.value.computers.firstOrNull { it.id == computerId } ?: return

        if (!computer.may.contains(ComputerPower.CONTROL_PLAYING) &&
            !computer.may.contains(ComputerPower.SHOW_PLAYING)
        ) {
            return
        }

        for ((key, tracked) in trackedControllers) {
            val word = buildPlayingWord(key, tracked.mediaController) ?: continue

            controller.tellWordAsync(computerId, word)
        }
    }

    fun handleOrderFromComputer(computerId: String, key: String, command: PlayerCommand) {
        val computer = controller.state.value.computers.firstOrNull { it.id == computerId } ?: return

        if (!computer.may.contains(ComputerPower.CONTROL_PLAYING)) {
            return
        }

        val target =
            trackedControllers[key]?.mediaController
                ?: trackedControllers.values.firstOrNull()?.mediaController
                ?: return
        val controls = target.transportControls

        when (command) {
            is PlayerCommand.PlayOrPause -> {
                val state = target.playbackState?.state

                if (state == PlaybackState.STATE_PLAYING) {
                    controls.pause()
                } else {
                    controls.play()
                }
            }
            is PlayerCommand.Play -> controls.play()
            is PlayerCommand.Pause -> controls.pause()
            is PlayerCommand.Next -> controls.skipToNext()
            is PlayerCommand.Previous -> controls.skipToPrevious()
            is PlayerCommand.Stop -> controls.stop()
            is PlayerCommand.SeekTo -> controls.seekTo(command.positionMs.toLong())
            is PlayerCommand.SetVolume -> {
                val audio = context.getSystemService(AudioManager::class.java)

                if (audio != null) {
                    val max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
                    val level = ((command.percent.toInt().coerceIn(0, 100) * max) + 50) / 100

                    audio.setStreamVolume(AudioManager.STREAM_MUSIC, level, 0)
                }
            }
        }
    }

    fun release() {
        stopLocalObservation()
        mainHandler.post { releaseRemoteSession() }
    }

    private fun releaseRemoteSession() {
        remoteSession?.isActive = false
        remoteSession?.release()
        remoteSession = null
        activeRemoteComputerId = null
        activeRemotePlayerKey = null
    }

    private fun sendRemoteOrder(command: PlayerCommand) {
        val cid = activeRemoteComputerId ?: return
        val key = activeRemotePlayerKey ?: return

        controller.sendPlayerOrder(cid, key, command)
    }

    private fun updateTrackedSessions(controllers: List<MediaController>) {
        val ownToken = remoteSession?.sessionToken
        val incoming =
            controllers.filter { mc ->
                val isOwnSession =
                    mc.sessionToken == ownToken ||
                        (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
                            mc.packageName == context.packageName &&
                            mc.tag == REMOTE_SESSION_TAG)

                !isOwnSession
            }
        val activeKeys = mutableSetOf<String>()

        for (mc in incoming) {
            val tag =
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    mc.tag.ifBlank { "default" }
                } else {
                    "default"
                }
            val key = "${mc.packageName}:$tag"

            activeKeys.add(key)

            val existing = trackedControllers[key]

            if (existing == null || existing.mediaController.sessionToken != mc.sessionToken) {
                observeExternalController(key, mc)
            }
        }

        val staleKeys = trackedControllers.keys.filter { it !in activeKeys }

        for (key in staleKeys) {
            stopObservingExternalController(key)
        }
    }

    private fun broadcastControllerState(key: String, mediaController: MediaController) {
        val word = buildPlayingWord(key, mediaController) ?: return

        for (computer in controller.state.value.computers) {
            if (computer.isNear &&
                (computer.may.contains(ComputerPower.SHOW_PLAYING) ||
                    computer.may.contains(ComputerPower.CONTROL_PLAYING))
            ) {
                controller.tellWordAsync(computer.id, word)
            }
        }
    }

    private fun broadcastPlayingEnded(key: String) {
        for (computer in controller.state.value.computers) {
            if (computer.isNear) {
                controller.tellWordAsync(computer.id, Word.PlayingEnded(key))
            }
        }
    }

    private fun buildPlayingWord(key: String, mc: MediaController): Word.Plays? {
        val playback = mc.playbackState
        val metadata = mc.metadata

        if (playback == null && metadata == null) {
            return null
        }

        val state =
            when (playback?.state) {
                PlaybackState.STATE_PLAYING -> PlayerState.PLAYS
                PlaybackState.STATE_PAUSED, PlaybackState.STATE_STOPPED -> PlayerState.RESTS
                PlaybackState.STATE_BUFFERING, PlaybackState.STATE_CONNECTING -> PlayerState.LOADS
                else -> PlayerState.UNKNOWN
            }
        val title = metadata?.getString(MediaMetadata.METADATA_KEY_TITLE).orEmpty()
        val artist = metadata?.getString(MediaMetadata.METADATA_KEY_ARTIST).orEmpty()
        val album = metadata?.getString(MediaMetadata.METADATA_KEY_ALBUM).orEmpty()
        val duration = metadata?.getLong(MediaMetadata.METADATA_KEY_DURATION)?.takeIf { it > 0L }?.toULong()
        val position = playback?.position?.takeIf { it >= 0L }?.toULong()
        val artBitmap =
            metadata?.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART)
                ?: metadata?.getBitmap(MediaMetadata.METADATA_KEY_ART)
        val artId = artBitmap?.let { encodePicture(it) }
        val actions = playback?.actions ?: 0L
        val powers =
            buildList {
                if ((actions and PlaybackState.ACTION_PLAY_PAUSE) != 0L) add(PlayerPower.PLAY_OR_PAUSE)
                if ((actions and PlaybackState.ACTION_PLAY) != 0L) add(PlayerPower.PLAY)
                if ((actions and PlaybackState.ACTION_PAUSE) != 0L) add(PlayerPower.PAUSE)
                if ((actions and PlaybackState.ACTION_SKIP_TO_NEXT) != 0L) add(PlayerPower.NEXT)
                if ((actions and PlaybackState.ACTION_SKIP_TO_PREVIOUS) != 0L) add(PlayerPower.PREVIOUS)
                if ((actions and PlaybackState.ACTION_STOP) != 0L) add(PlayerPower.STOP)
                if ((actions and PlaybackState.ACTION_SEEK_TO) != 0L) add(PlayerPower.SEEK)
                add(PlayerPower.SET_VOLUME)
            }
        val appName =
            runCatching {
                val appInfo = context.packageManager.getApplicationInfo(mc.packageName, 0)

                context.packageManager.getApplicationLabel(appInfo).toString()
            }.getOrDefault(mc.packageName)

        return Word.Plays(
            Player(
                key = key,
                name = appName,
                state = state,
                title = title,
                artist = artist,
                album = album,
                art = artId,
                positionMs = position,
                positionAgeMs = 0u,
                lengthMs = duration,
                volumePercent = null,
                can = powers,
            ),
        )
    }

    private fun encodePicture(bitmap: Bitmap): String? {
        val scaled =
            if (bitmap.width > 256 || bitmap.height > 256) {
                Bitmap.createScaledBitmap(bitmap, 256, 256, true)
            } else {
                bitmap
            }
        val stream = ByteArrayOutputStream()

        if (!scaled.compress(Bitmap.CompressFormat.JPEG, 82, stream)) {
            return null
        }

        val bytes = stream.toByteArray()

        return controller.keepPicture(bytes)
    }

    companion object {
        const val REMOTE_SESSION_TAG = "VdeRemotePlayer"
    }
}
