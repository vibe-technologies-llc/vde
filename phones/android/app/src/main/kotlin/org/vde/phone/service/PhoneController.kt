package org.vde.phone.service

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import java.io.File
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.vde.phone.BuildConfig
import org.vde.phone.R
import org.vde.phone.data.AppPreferences
import org.vde.phone.data.CompletedArrival
import org.vde.phone.data.KeystoreStore
import org.vde.phone.data.MediaStoreFileTaker
import org.vde.phone.data.OutboxStorage
import org.vde.phone.model.ActivityEntry
import org.vde.phone.model.ActivityKind
import org.vde.phone.model.AppUiState
import org.vde.phone.model.CallDecisions
import org.vde.phone.model.BrowseFilesPolicy
import org.vde.phone.model.BrowseToggleDecision
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.ComputerUi
import org.vde.phone.model.ExternalPairGate
import org.vde.phone.model.Formatters
import org.vde.phone.model.LinkSafety
import org.vde.phone.model.OutboxPolicy
import org.vde.phone.model.PairingErrorKind
import org.vde.phone.model.PairingState
import org.vde.phone.model.QueuedFile
import org.vde.phone.model.QueuedItem
import org.vde.phone.model.QueuedKind
import org.vde.phone.model.RemotePlayerState
import org.vde.phone.model.SteeringOutput
import org.vde.phone.model.TransferDirection
import org.vde.phone.model.TransferFailureKind
import org.vde.phone.model.TransferRecord
import org.vde.phone.model.TransferStatus
import vde.bridge.Attention
import vde.bridge.Basket
import vde.bridge.CodeException
import vde.bridge.Computer
import vde.bridge.Ended
import vde.bridge.Kind
import vde.bridge.Offer
import vde.bridge.PairingFailed
import vde.bridge.Phone
import vde.bridge.PhoneEvent
import vde.bridge.PhoneException
import vde.bridge.PhoneListener
import vde.bridge.PhoneSettings
import vde.bridge.Player
import vde.bridge.PlayerCommand
import vde.bridge.PlayerPower
import vde.bridge.PlayerState
import vde.bridge.Power
import vde.bridge.Refusal
import vde.bridge.SendAs
import vde.bridge.StartException
import vde.bridge.StopReason
import vde.bridge.Word
import vde.bridge.readCode

class PhoneController(private val context: Context) {
    val store = KeystoreStore(context)
    val outboxStorage = OutboxStorage(context)
    val preferences = AppPreferences(context)
    val notifications = PhoneNotifications(context)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val steerScope = CoroutineScope(SupervisorJob() + Dispatchers.IO.limitedParallelism(1))
    private val phoneLock = Any()
    private val outboxLock = Any()
    private val activeTransfersByBridgeId = ConcurrentHashMap<String, String>()
    private val pausedTransferIds = ConcurrentHashMap.newKeySet<String>()
    private val completedArrivalsByTransfer = ConcurrentHashMap<String, MutableList<CompletedArrival>>()
    private val pendingTypedPairAddress = ConcurrentHashMap<String, String>()

    @Volatile
    private var phone: Phone? = null

    @Volatile
    private var engineReady = CompletableDeferred<Phone>()

    @Volatile
    private var started = false

    @Volatile
    private var pendingBrowseEnableComputerId: String? = null

    private val browseHost = AndroidBrowseHost(context)

    @Volatile
    var onFreshComputerConnection: ((String) -> Unit)? = null

    @Volatile
    var onRingWord: ((String, Boolean) -> Unit)? = null

    @Volatile
    var onRemotePlayerChanged: ((String, RemotePlayerState?) -> Unit)? = null

    @Volatile
    var onPlayerOrderedFromComputer: ((String, String, PlayerCommand) -> Unit)? = null

    @Volatile
    var onNoticeWordFromComputer: ((String, Word) -> Unit)? = null

    @Volatile
    var onPictureArrivedHook: ((String, String) -> Unit)? = null

    @Volatile
    var onPauseMediaDuringCallsChanged: ((Boolean) -> Unit)? = null

    private val _state =
        MutableStateFlow(
            AppUiState(
                phoneName = preferences.phoneName(),
                touchpadSpeed = preferences.touchpadSpeed(),
                touchpadNaturalScroll = preferences.touchpadNaturalScroll(),
                presentationVolumeKeys = preferences.presentationVolumeKeys(),
                pauseMediaDuringCalls = preferences.pauseMediaDuringCalls(),
                callDetectionSupported = CallDecisions.supportsCallDetection(Build.VERSION.SDK_INT),
            ),
        )
    val state: StateFlow<AppUiState> = _state.asStateFlow()

    fun ensureStarted() {
        synchronized(phoneLock) {
            if (started) {
                return
            }

            started = true
        }

        notifications.ensureChannels()
        refreshPermissions()
        loadOutboxAndPruneExpired()

        scope.launch {
            startEngineInternal()
        }
    }

    fun startEngineBlocking(): Boolean {
        ensureStarted()
        val deadline = System.currentTimeMillis() + 5_000L

        while (phone == null && System.currentTimeMillis() < deadline) {
            Thread.sleep(20L)
        }

        return phone != null
    }

    private fun startEngineInternal() {
        val deviceKind =
            if (isTablet(context)) {
                Kind.TABLET
            } else {
                Kind.PHONE
            }

        val settings =
            PhoneSettings(
                name = preferences.phoneName(),
                kind = deviceKind,
                system = "Android ${Build.VERSION.RELEASE}",
                appVersion = BuildConfig.VERSION_NAME,
                can = allPhonePowers(),
                mayAtFirst = defaultMayPowers(),
                searchesByItself = true,
            )

        val listener =
            object : PhoneListener {
                override fun happened(event: PhoneEvent) {
                    handleEvent(event)
                }
            }

        val created =
            try {
                startPatiently(STORE_PAUSES_MS, { it is StartException.StoreFailed }) {
                    Phone.start(settings, store, listener)
                }
            } catch (e: StartException) {
                if (e is StartException.StoreFailed || e is StartException.KeptIsSpoilt) {
                    store.setSealedStateAside()
                    outboxStorage.clearAll()
                    preferences.setSelectedComputerId(null)
                    _state.update { it.copy(keyLostNotice = true, queuedItems = emptyList()) }
                    try {
                        Phone.start(settings, store, listener)
                    } catch (_: Exception) {
                        return
                    }
                } else {
                    return
                }
            } catch (_: Exception) {
                return
            }

        synchronized(phoneLock) {
            phone = created
            created.setBrowseHost(browseHost)
            if (!engineReady.isCompleted) {
                engineReady.complete(created)
            }
        }

        syncComputersFromEngine()
        refreshPermissions()

        if (created.computers().isNotEmpty()) {
            PhoneService.startIfAllowed(context)
        }
    }

    fun stopEngine() {
        val existing =
            synchronized(phoneLock) {
                val p = phone

                phone = null
                started = false
                engineReady = CompletableDeferred()
                p
            }

        runCatching { existing?.stop() }
    }

    private suspend fun awaitEngine(): Phone {
        phone?.let { return it }
        ensureStarted()
        return engineReady.await()
    }

    fun resetAllForTesting() {
        stopEngine()
        store.clearForTesting()
        outboxStorage.clearAll()
        preferences.clearAll()
        activeTransfersByBridgeId.clear()
        pausedTransferIds.clear()
        completedArrivalsByTransfer.clear()
        pendingTypedPairAddress.clear()
        _state.value = AppUiState(phoneName = preferences.phoneName())
        startEngineBlocking()
    }

    fun setAttention(inForeground: Boolean) {
        scope.launch {
            val attention = if (inForeground) Attention.FRONT else Attention.BEHIND

            runCatching { phone?.attend(attention) }

            if (inForeground) {
                runCatching { phone?.lookUp() }
            }
        }
    }

    fun onNetworkChanged(networkName: String?) {
        _state.update { current ->
            current.copy(
                currentNetworkName = networkName,
                computers =
                    current.computers.map { c ->
                        if (c.isNear && networkName != null) {
                            c.copy(networkName = networkName)
                        } else {
                            c
                        }
                    },
            )
        }

        scope.launch {
            runCatching { phone?.lookUp() }
        }
    }

    fun onServiceFound(serviceName: String, addresses: List<String>) {
        if (addresses.isEmpty()) {
            return
        }

        scope.launch {
            runCatching { phone?.found(serviceName, addresses) }
        }
    }

    fun onServiceLost(serviceName: String) {
        scope.launch {
            runCatching { phone?.lost(serviceName) }
        }
    }

    fun refreshPermissions() {
        val localNet =
            if (Build.VERSION.SDK_INT >= 37) {
                context.checkSelfPermission("android.permission.ACCESS_LOCAL_NETWORK") ==
                    PackageManager.PERMISSION_GRANTED
            } else {
                true
            }
        val postNotif = notifications.canPostNotifications()
        val notifAccess = isNotificationListenerEnabled(context)
        val allFiles = AndroidBrowseHost.hasAllFilesAccess(context)
        val tileAdded = preferences.isTileAdded()

        _state.update {
            it.copy(
                localNetworkGranted = localNet,
                postNotificationsGranted = postNotif,
                notificationAccessGranted = notifAccess,
                allFilesAccessGranted = allFiles,
                tileAdded = tileAdded,
            )
        }

        val pending = pendingBrowseEnableComputerId
        val updates = BrowseFilesPolicy.reconcile(_state.value.computers, allFiles, pending)

        if (allFiles && pending != null) {
            pendingBrowseEnableComputerId = null
        }

        for ((computerId, powers) in updates) {
            applyPowers(computerId, powers)
        }
    }

    fun toggleBrowseFiles(computerId: String, enabled: Boolean): Boolean {
        val current = _state.value.computers.firstOrNull { it.id == computerId } ?: return true
        val hasAccess = AndroidBrowseHost.hasAllFilesAccess(context)

        _state.update { it.copy(allFilesAccessGranted = hasAccess) }

        return when (val decision = BrowseFilesPolicy.onToggle(current.may, enabled, hasAccess)) {
            is BrowseToggleDecision.NeedsAllFilesAccess -> {
                pendingBrowseEnableComputerId = computerId
                false
            }
            is BrowseToggleDecision.UpdatePowers -> {
                if (pendingBrowseEnableComputerId == computerId) {
                    pendingBrowseEnableComputerId = null
                }

                applyPowers(computerId, decision.powers)
                true
            }
        }
    }

    fun clearPendingBrowseEnable() {
        pendingBrowseEnableComputerId = null
    }

    private fun applyPowers(computerId: String, effectivePowers: Set<ComputerPower>) {
        _state.update { state ->
            state.copy(
                computers =
                    state.computers.map { c ->
                        if (c.id == computerId) c.copy(may = effectivePowers) else c
                    },
            )
        }

        scope.launch {
            runCatching {
                phone?.allow(computerId, effectivePowers.map { it.toBridgePower() })
            }
        }
    }

    fun markTileAdded() {
        preferences.setTileAdded(true)
        _state.update { it.copy(tileAdded = true) }
    }

    fun setPauseMediaDuringCalls(enabled: Boolean) {
        preferences.setPauseMediaDuringCalls(enabled)
        _state.update { it.copy(pauseMediaDuringCalls = enabled) }
        onPauseMediaDuringCallsChanged?.invoke(enabled)
    }

    fun selectComputer(computerId: String) {
        preferences.setSelectedComputerId(computerId)
        _state.update { it.copy(selectedComputerId = computerId) }
        notifications.updateConnectionNotification(_state.value.activeComputer)
    }

    fun offerExternalPairCode(
        rawCode: String,
        nowElapsedMs: Long = SystemClock.elapsedRealtime(),
    ): Boolean {
        var accepted = false

        _state.update { state ->
            val next = ExternalPairGate.offer(state.pendingExternalPair, rawCode, nowElapsedMs)

            if (next != null && next !== state.pendingExternalPair) {
                accepted = true
                state.copy(pendingExternalPair = next)
            } else {
                state
            }
        }
        return accepted
    }

    fun confirmExternalPair(nowElapsedMs: Long = SystemClock.elapsedRealtime()): Boolean {
        val pending = _state.value.pendingExternalPair
        val code = ExternalPairGate.accept(pending, nowElapsedMs) ?: return false

        _state.update { it.copy(pendingExternalPair = null) }
        pairWithCode(code)
        return true
    }

    fun cancelExternalPair() {
        _state.update { it.copy(pendingExternalPair = null) }
    }

    fun dismissKeyLostNotice() {
        _state.update { it.copy(keyLostNotice = false) }
    }

    fun requestOpenFiles() {
        _state.update { it.copy(openFilesRequested = true) }
    }

    fun consumeOpenFilesRequest() {
        _state.update { it.copy(openFilesRequested = false) }
    }

    fun enqueueStagedFiles(computerId: String, files: List<QueuedFile>) {
        if (files.isEmpty()) {
            return
        }

        scope.launch {
            enqueueAndStartFiles(computerId, files)
        }
    }

    fun pairWithCode(rawCode: String, typedAddress: String? = null) {
        val trimmedCode = rawCode.trim()
        val parsed =
            try {
                readCode(trimmedCode)
            } catch (e: CodeException) {
                val error =
                    when (e) {
                        is CodeException.SomethingElse -> PairingErrorKind.WRONG_CODE
                        is CodeException.Spoilt -> PairingErrorKind.WRONG_CODE
                    }

                _state.update { it.copy(pairingState = PairingState.Failed(error)) }
                return
            }

        _state.update { it.copy(pairingState = PairingState.Connecting(parsed.name)) }

        scope.launch {
            val engine = awaitEngine()
            val cleanedAddress = typedAddress?.let { Formatters.parseTypedAddress(it) }

            if (cleanedAddress != null) {
                val withPort = ensurePort(cleanedAddress)

                pendingTypedPairAddress[parsed.computer] = cleanedAddress
                runCatching { engine.found(TYPED_PAIR_SERVICE, listOf(withPort)) }
            }

            try {
                engine.pair(trimmedCode)
            } catch (_: CodeException) {
                _state.update { it.copy(pairingState = PairingState.Failed(PairingErrorKind.WRONG_CODE)) }
            }
        }
    }

    fun cancelPairing() {
        _state.update { it.copy(pairingState = PairingState.Idle) }
        scope.launch {
            runCatching { phone?.callPairingOff() }
            runCatching { phone?.lost(TYPED_PAIR_SERVICE) }
        }
    }

    fun clearPairingError() {
        _state.update { it.copy(pairingState = PairingState.Idle) }
    }

    fun addTypedPlace(computerId: String, typed: String): Boolean {
        val cleaned = Formatters.parseTypedAddress(typed) ?: return false

        scope.launch {
            runCatching {
                phone?.addPlace(computerId, cleaned)
                phone?.lookUp()
            }
            syncComputersFromEngine()
        }

        return true
    }

    fun renamePhone(name: String) {
        val cleaned = name.trim()

        if (cleaned.isEmpty()) {
            return
        }

        preferences.setPhoneName(cleaned)
        _state.update { it.copy(phoneName = cleaned) }
        scope.launch {
            runCatching { phone?.rename(cleaned) }
        }
    }

    fun setPowerAllowed(computerId: String, power: ComputerPower, allowed: Boolean) {
        val current = _state.value.computers.firstOrNull { it.id == computerId } ?: return
        val updated =
            if (allowed) {
                current.may + power
            } else {
                current.may - power
            }

        val effectivePowers =
            if (power == ComputerPower.SHOW_NOTICES && allowed) {
                updated + ComputerPower.ACT_ON_NOTICES
            } else if (power == ComputerPower.SHOW_NOTICES && !allowed) {
                updated - ComputerPower.ACT_ON_NOTICES
            } else if (power == ComputerPower.CONTROL_PLAYING && allowed) {
                updated + ComputerPower.SHOW_PLAYING
            } else if (power == ComputerPower.CONTROL_PLAYING && !allowed) {
                updated - ComputerPower.SHOW_PLAYING
            } else {
                updated
            }

        _state.update { state ->
            state.copy(
                computers =
                    state.computers.map { c ->
                        if (c.id == computerId) c.copy(may = effectivePowers) else c
                    },
            )
        }

        scope.launch {
            runCatching {
                phone?.allow(computerId, effectivePowers.map { it.toBridgePower() })
            }
        }
    }

    fun forgetComputer(computerId: String) {
        scope.launch {
            runCatching { phone?.forget(computerId) }
            cleanupComputerState(computerId)
        }
    }

    fun sendClipboardText(text: String, computerId: String? = _state.value.activeComputer?.id) {
        val targetId = computerId ?: return

        if (text.isEmpty()) {
            postSnackbar(context.getString(R.string.home_clipboard_empty))
            return
        }

        val computer = _state.value.computers.firstOrNull { it.id == targetId } ?: return

        scope.launch {
            if (computer.isNear) {
                val sent = tellWord(targetId, Word.Clipboard(text))

                if (sent) {
                    recordActivity(
                        ActivityEntry(
                            id = UUID.randomUUID().toString(),
                            computerId = targetId,
                            direction = TransferDirection.TO_COMPUTER,
                            kind = ActivityKind.CLIPBOARD,
                            title = text.lineSequence().firstOrNull()?.take(80) ?: text,
                            timestampMs = System.currentTimeMillis(),
                        ),
                    )
                    postSnackbar(context.getString(R.string.home_clipboard_sent, computer.name))
                    return@launch
                }
            }

            enqueueItem(
                QueuedItem(
                    id = UUID.randomUUID().toString(),
                    computerId = targetId,
                    createdAtMs = System.currentTimeMillis(),
                    kind = QueuedKind.Clipboard(text),
                ),
            )
        }
    }

    fun sendLink(rawAddress: String, computerId: String? = _state.value.activeComputer?.id): Boolean {
        val targetId = computerId ?: return false
        val safeUrl = LinkSafety.parseOpenableWebLink(rawAddress) ?: return false
        val computer = _state.value.computers.firstOrNull { it.id == targetId } ?: return false

        scope.launch {
            if (computer.isNear) {
                val sent = tellWord(targetId, Word.Link(safeUrl))

                if (sent) {
                    recordActivity(
                        ActivityEntry(
                            id = UUID.randomUUID().toString(),
                            computerId = targetId,
                            direction = TransferDirection.TO_COMPUTER,
                            kind = ActivityKind.LINK,
                            title = LinkSafety.displayHostAndPath(safeUrl),
                            timestampMs = System.currentTimeMillis(),
                            openUrl = safeUrl,
                        ),
                    )
                    return@launch
                }
            }

            enqueueItem(
                QueuedItem(
                    id = UUID.randomUUID().toString(),
                    computerId = targetId,
                    createdAtMs = System.currentTimeMillis(),
                    kind = QueuedKind.Link(safeUrl),
                ),
            )
        }

        return true
    }

    fun sendUris(uris: List<Uri>, computerId: String? = _state.value.activeComputer?.id) {
        val targetId = computerId ?: return

        if (uris.isEmpty()) {
            return
        }

        scope.launch {
            val staged = uris.mapNotNull { outboxStorage.stageUri(it) }

            if (staged.isEmpty()) {
                return@launch
            }

            enqueueAndStartFiles(targetId, staged)
        }
    }

    fun sendLocalFiles(files: List<File>, computerId: String? = _state.value.activeComputer?.id) {
        val targetId = computerId ?: return

        if (files.isEmpty()) {
            return
        }

        scope.launch {
            val staged = files.mapNotNull { outboxStorage.stageExistingFile(it) }

            if (staged.isEmpty()) {
                return@launch
            }

            enqueueAndStartFiles(targetId, staged)
        }
    }

    private fun enqueueAndStartFiles(computerId: String, files: List<QueuedFile>) {
        val item =
            QueuedItem(
                id = UUID.randomUUID().toString(),
                computerId = computerId,
                createdAtMs = System.currentTimeMillis(),
                kind = QueuedKind.Files(files = files),
            )

        enqueueItem(item)

        val computer = _state.value.computers.firstOrNull { it.id == computerId }

        if (computer?.isNear == true) {
            flushOutboxFor(computerId)
        }
    }

    fun pauseTransfer(transferIdOrRecordId: String) {
        val record =
            _state.value.transfers.firstOrNull {
                it.transferId == transferIdOrRecordId || it.id == transferIdOrRecordId
            } ?: return
        val bridgeId = record.transferId ?: return

        pausedTransferIds.add(bridgeId)

        val updatedOutbox = OutboxPolicy.markPaused(_state.value.queuedItems, bridgeId, record.percent)

        saveOutbox(updatedOutbox)
        _state.update { state ->
            state.copy(
                transfers =
                    state.transfers.map { t ->
                        if (t.id == record.id) {
                            t.copy(
                                status = TransferStatus.QUEUED,
                                paused = true,
                                brokeOffPercent = record.percent,
                            )
                        } else {
                            t
                        }
                    },
            )
        }

        notifications.cancelTransferProgress()
        scope.launch {
            runCatching { phone?.callOff(bridgeId) }
        }
    }

    fun resumeQueuedItem(queuedItemId: String) {
        val updated = OutboxPolicy.markResumed(_state.value.queuedItems, queuedItemId)

        saveOutbox(updated)

        val item = updated.firstOrNull { it.id == queuedItemId } ?: return

        _state.update { state ->
            state.copy(
                transfers = state.transfers.filterNot { it.queuedItemId == queuedItemId && it.status == TransferStatus.FAILED },
            )
        }

        scope.launch {
            flushOutboxFor(item.computerId)
        }
    }

    fun retryFailedTransfer(recordId: String) {
        val record = _state.value.transfers.firstOrNull { it.id == recordId } ?: return
        val queuedId = record.queuedItemId

        if (queuedId != null) {
            resumeQueuedItem(queuedId)
        }
    }

    fun cancelTransfer(transferIdOrRecordId: String) {
        val record =
            _state.value.transfers.firstOrNull {
                it.transferId == transferIdOrRecordId || it.id == transferIdOrRecordId
            }
        val bridgeId = record?.transferId ?: transferIdOrRecordId

        pausedTransferIds.remove(bridgeId)
        activeTransfersByBridgeId.remove(bridgeId)

        val queuedId = record?.queuedItemId

        if (queuedId != null) {
            cancelQueuedItem(queuedId)
        }

        _state.update { state ->
            state.copy(transfers = state.transfers.filterNot { it.transferId == bridgeId || it.id == transferIdOrRecordId })
        }

        notifications.cancelTransferProgress()
        scope.launch {
            runCatching { phone?.callOff(bridgeId) }
        }
    }

    fun cancelQueuedItem(itemId: String) {
        val existing = _state.value.queuedItems.firstOrNull { it.id == itemId }

        if (existing != null) {
            outboxStorage.deleteStagedFiles(existing)
        }

        saveOutbox(OutboxPolicy.remove(_state.value.queuedItems, itemId))
        _state.update { state ->
            state.copy(transfers = state.transfers.filterNot { it.queuedItemId == itemId })
        }
    }

    fun reorderQueuedFiles(computerId: String, fromIndex: Int, toIndex: Int) {
        val updated = OutboxPolicy.reorderFiles(_state.value.queuedItems, computerId, fromIndex, toIndex)

        saveOutbox(updated)
    }

    fun ringComputer(computerId: String? = _state.value.activeComputer?.id) {
        val targetId = computerId ?: return
        val alreadyRinging = _state.value.ringingComputerId == targetId
        val nextRings = !alreadyRinging

        _state.update {
            it.copy(ringingComputerId = if (nextRings) targetId else null)
        }

        scope.launch {
            tellWord(targetId, Word.Ring(nextRings))
        }
    }

    fun stopIncomingRing() {
        val fromId = _state.value.ringingFromComputerId

        _state.update { it.copy(ringingFromComputerId = null) }
        notifications.cancelRingingNotification()

        if (fromId != null) {
            onRingWord?.invoke(fromId, false)
            scope.launch {
                tellWord(fromId, Word.Ring(false))
            }
        }
    }

    fun sendPlayerOrder(computerId: String, playerKey: String, command: PlayerCommand) {
        scope.launch {
            tellWord(computerId, Word.PlayerOrdered(playerKey, command))
        }
    }

    fun tellWord(computerId: String, word: Word): Boolean =
        runCatching {
            phone?.tell(computerId, word)
            true
        }.getOrDefault(false)

    fun tellWordAsync(computerId: String, word: Word) {
        scope.launch {
            tellWord(computerId, word)
        }
    }

    fun sendSteeringOutputs(computerId: String, outputs: List<SteeringOutput>) {
        if (outputs.isEmpty()) {
            return
        }

        val words =
            outputs.map { output ->
                when (output) {
                    is SteeringOutput.Move -> Word.PointerMoved(output.rightFixed, output.downFixed)
                    is SteeringOutput.Button -> Word.PointerPressed(output.code.toUInt(), output.isDown)
                    is SteeringOutput.Scroll ->
                        Word.Scrolled(output.rightFixed, output.downFixed, output.isOver)
                    is SteeringOutput.Key -> Word.KeyPressed(output.code.toUInt(), output.isDown)
                    is SteeringOutput.Typed -> Word.Typed(output.text)
                }
            }

        steerScope.launch {
            var offset = 0

            while (offset < words.size) {
                val end = minOf(offset + MAX_STEER_BURST, words.size)

                runCatching { phone?.tellMany(computerId, words.subList(offset, end)) }
                offset = end
                if (offset < words.size) {
                    delay(3L)
                }
            }
        }
    }

    fun setTouchpadSpeed(speed: Float) {
        val clamped = speed.coerceIn(-1f, 1f)

        preferences.setTouchpadSpeed(clamped)
        _state.update { it.copy(touchpadSpeed = clamped) }
    }

    fun setTouchpadNaturalScroll(natural: Boolean) {
        preferences.setTouchpadNaturalScroll(natural)
        _state.update { it.copy(touchpadNaturalScroll = natural) }
    }

    fun setPresentationVolumeKeys(enabled: Boolean) {
        preferences.setPresentationVolumeKeys(enabled)
        _state.update { it.copy(presentationVolumeKeys = enabled) }
    }

    fun keepPicture(bytes: ByteArray): String? =
        runCatching { phone?.keepPicture(bytes) }.getOrNull()

    fun pictureBytes(pictureId: String): ByteArray? =
        runCatching { phone?.picture(pictureId) }.getOrNull()

    fun copyToPhoneClipboard(text: String) {
        val clipboard = context.getSystemService(ClipboardManager::class.java)

        clipboard.setPrimaryClip(ClipData.newPlainText("VDE", text))
        postSnackbar(context.getString(R.string.action_copied))
    }

    fun consumeSnackbar() {
        _state.update { it.copy(snackbarMessage = null) }
    }

    fun postSnackbar(message: String) {
        _state.update { it.copy(snackbarMessage = message) }
    }

    private fun handleEvent(event: PhoneEvent) {
        when (event) {
            is PhoneEvent.Paired -> onPaired(event.computer)
            is PhoneEvent.NotPaired -> onNotPaired(event.why)
            is PhoneEvent.Near -> onNear(event.computer, event.isFresh)
            is PhoneEvent.Away -> onAway(event.computer)
            is PhoneEvent.Changed -> onComputerChanged(event.computer)
            is PhoneEvent.ForgottenBy -> cleanupComputerState(event.computer)
            is PhoneEvent.Told -> onTold(event.computer, event.word)
            is PhoneEvent.Offered -> onOffered(event.computer, event.offer)
            is PhoneEvent.Carried -> onCarried(event.computer, event.transfer, event.bytes.toLong(), event.ofBytes.toLong())
            is PhoneEvent.TransferEnded -> onTransferEnded(event.computer, event.transfer, event.how)
            is PhoneEvent.PictureArrived -> onPictureArrived(event.computer, event.picture)
            is PhoneEvent.PictureMissed -> Unit
            is PhoneEvent.NotSaved -> Unit
        }
    }

    private fun onPaired(computer: Computer) {
        val now = System.currentTimeMillis()

        preferences.setPairedAt(computer.id, now)
        preferences.setSelectedComputerId(computer.id)

        val typedAddress = pendingTypedPairAddress.remove(computer.id)

        if (typedAddress != null) {
            scope.launch {
                runCatching { phone?.addPlace(computer.id, typedAddress) }
                runCatching { phone?.lost(TYPED_PAIR_SERVICE) }
                syncComputersFromEngine()
            }
        }

        _state.update { it.copy(pairingState = PairingState.Idle, selectedComputerId = computer.id) }
        syncComputersFromEngine()
        PhoneService.startIfAllowed(context)
        ClipboardTileService.requestUpdate(context)
    }

    private fun onNotPaired(why: PairingFailed) {
        scope.launch {
            runCatching { phone?.lost(TYPED_PAIR_SERVICE) }
        }

        val error =
            when (why) {
                PairingFailed.CODE_IS_OVER -> PairingErrorKind.CODE_TOO_OLD
                PairingFailed.CODE_IS_USED -> PairingErrorKind.CODE_USED
                PairingFailed.WRONG_SECRET -> PairingErrorKind.WRONG_CODE
                PairingFailed.UNREACHABLE -> PairingErrorKind.UNREACHABLE
                PairingFailed.OTHER_COMPUTER -> PairingErrorKind.OTHER_COMPUTER
                PairingFailed.COMPUTER_TOO_OLD -> PairingErrorKind.COMPUTER_TOO_OLD
                PairingFailed.PHONE_TOO_OLD -> PairingErrorKind.PHONE_TOO_OLD
                PairingFailed.TOO_MANY_KNOWN -> PairingErrorKind.TOO_MANY_KNOWN
                PairingFailed.CALLED_OFF -> {
                    _state.update { it.copy(pairingState = PairingState.Idle) }
                    return
                }
            }

        _state.update { it.copy(pairingState = PairingState.Failed(error)) }
    }

    private fun onNear(computerId: String, isFresh: Boolean) {
        val now = System.currentTimeMillis()
        val net = _state.value.currentNetworkName

        preferences.setLastSeen(computerId, now, net)
        syncComputersFromEngine()
        notifications.updateConnectionNotification(_state.value.activeComputer)
        ClipboardTileService.requestUpdate(context)

        if (isFresh) {
            onFreshComputerConnection?.invoke(computerId)
        }

        scope.launch {
            flushOutboxFor(computerId)
        }
    }

    private fun onAway(computerId: String) {
        val now = System.currentTimeMillis()
        val net = _state.value.currentNetworkName

        preferences.setLastSeen(computerId, now, net)
        _state.update { state ->
            state.copy(
                ringingComputerId = if (state.ringingComputerId == computerId) null else state.ringingComputerId,
            )
        }
        syncComputersFromEngine()
        notifications.updateConnectionNotification(_state.value.activeComputer)
        ClipboardTileService.requestUpdate(context)
    }

    private fun onComputerChanged(computer: Computer) {
        syncComputersFromEngine()
        notifications.updateConnectionNotification(_state.value.activeComputer)
        ClipboardTileService.requestUpdate(context)
    }

    private fun cleanupComputerState(computerId: String) {
        preferences.forgetComputer(computerId)

        val removedItems = _state.value.queuedItems.filter { it.computerId == computerId }

        for (item in removedItems) {
            outboxStorage.deleteStagedFiles(item)
        }

        saveOutbox(OutboxPolicy.removeForComputer(_state.value.queuedItems, computerId))

        _state.update { state ->
            val remaining = state.computers.filterNot { it.id == computerId }
            val nextSelected =
                if (state.selectedComputerId == computerId) {
                    remaining.firstOrNull()?.id
                } else {
                    state.selectedComputerId
                }

            preferences.setSelectedComputerId(nextSelected)
            state.copy(
                computers = remaining,
                selectedComputerId = nextSelected,
                copiedByComputer = state.copiedByComputer - computerId,
                playerByComputer = state.playerByComputer - computerId,
                activities = state.activities.filterNot { it.computerId == computerId },
                transfers = state.transfers.filterNot { it.computerId == computerId },
                ringingFromComputerId = if (state.ringingFromComputerId == computerId) null else state.ringingFromComputerId,
                ringingComputerId = if (state.ringingComputerId == computerId) null else state.ringingComputerId,
            )
        }

        notifications.updateConnectionNotification(_state.value.activeComputer)
        ClipboardTileService.requestUpdate(context)
    }

    private fun onTold(computerId: String, word: Word) {
        when (word) {
            is Word.Battery -> {
                _state.update { state ->
                    state.copy(
                        computers =
                            state.computers.map { c ->
                                if (c.id == computerId) {
                                    c.copy(
                                        batteryPercent = word.percent.toInt(),
                                        batteryCharging = word.isCharging,
                                    )
                                } else {
                                    c
                                }
                            },
                    )
                }
            }

            is Word.Clipboard -> {
                _state.update { state ->
                    state.copy(copiedByComputer = state.copiedByComputer + (computerId to word.text))
                }
            }

            is Word.Link -> {
                val safeUrl = LinkSafety.parseOpenableWebLink(word.address)

                recordActivity(
                    ActivityEntry(
                        id = UUID.randomUUID().toString(),
                        computerId = computerId,
                        direction = TransferDirection.FROM_COMPUTER,
                        kind = ActivityKind.LINK,
                        title =
                            if (safeUrl != null) {
                                LinkSafety.displayHostAndPath(safeUrl)
                            } else {
                                word.address
                            },
                        timestampMs = System.currentTimeMillis(),
                        openUrl = safeUrl,
                    ),
                )
            }

            is Word.Plays -> {
                val playerState = word.player.toUi(computerId, word.player.art?.let { pictureBytes(it) })

                _state.update { state ->
                    state.copy(playerByComputer = state.playerByComputer + (computerId to playerState))
                }
                onRemotePlayerChanged?.invoke(computerId, playerState)
            }

            is Word.PlayingEnded -> {
                val current = _state.value.playerByComputer[computerId]

                if (current == null || current.key == word.key) {
                    _state.update { state ->
                        state.copy(playerByComputer = state.playerByComputer - computerId)
                    }
                    onRemotePlayerChanged?.invoke(computerId, null)
                }
            }

            is Word.PlayerOrdered -> {
                onPlayerOrderedFromComputer?.invoke(computerId, word.key, word.command)
            }

            is Word.Ring -> {
                val computerName =
                    _state.value.computers.firstOrNull { it.id == computerId }?.name ?: "Computer"

                if (word.rings) {
                    _state.update { it.copy(ringingFromComputerId = computerId) }
                    notifications.showRingingNotification(computerName)
                } else {
                    _state.update {
                        it.copy(
                            ringingFromComputerId =
                                if (it.ringingFromComputerId == computerId) null else it.ringingFromComputerId,
                        )
                    }
                    notifications.cancelRingingNotification()
                }

                onRingWord?.invoke(computerId, word.rings)
            }

            is Word.NoticeShown,
            is Word.NoticeEnded,
            is Word.NoticePressed,
            is Word.NoticeAnswered,
            is Word.NoticePutAway,
            -> {
                onNoticeWordFromComputer?.invoke(computerId, word)
            }

            else -> Unit
        }
    }

    private fun onOffered(computerId: String, offer: Offer) {
        val computer = _state.value.computers.firstOrNull { it.id == computerId }
        val allowed = computer?.may?.contains(ComputerPower.SEND_FILES) ?: true

        if (!allowed) {
            scope.launch {
                runCatching { phone?.refuse(offer.transfer, Refusal.NOT_ALLOWED) }
            }
            return
        }

        val now = System.currentTimeMillis()
        val recordId = activeTransfersByBridgeId[offer.transfer] ?: UUID.randomUUID().toString()

        activeTransfersByBridgeId[offer.transfer] = recordId
        completedArrivalsByTransfer[offer.transfer] = mutableListOf()

        val record =
            TransferRecord(
                id = recordId,
                transferId = offer.transfer,
                computerId = computerId,
                direction = TransferDirection.FROM_COMPUTER,
                names = offer.names,
                count = offer.count.toInt(),
                bytesTransferred = 0L,
                totalBytes = offer.bytes.toLong(),
                startedAtMs = now,
                updatedAtMs = now,
                status = TransferStatus.ACTIVE,
            )

        _state.update { state ->
            state.copy(
                transfers = listOf(record) + state.transfers.filterNot { it.id == recordId },
            )
        }

        val taker =
            MediaStoreFileTaker(context) { completed ->
                completedArrivalsByTransfer
                    .computeIfAbsent(offer.transfer) { mutableListOf() }
                    .add(completed)
            }

        scope.launch {
            runCatching { phone?.acceptWith(offer.transfer, taker) }
        }
    }

    private fun onCarried(computerId: String, transferId: String, bytes: Long, ofBytes: Long) {
        val now = System.currentTimeMillis()
        val recordId = activeTransfersByBridgeId[transferId]

        _state.update { state ->
            val updated =
                state.transfers.map { record ->
                    if (record.transferId == transferId || (recordId != null && record.id == recordId)) {
                        val metrics =
                            Formatters.computeTransferMetrics(
                                transferredBytes = bytes,
                                totalBytes = ofBytes,
                                elapsedMs = now - record.startedAtMs,
                            )

                        record.copy(
                            bytesTransferred = bytes,
                            totalBytes = ofBytes,
                            updatedAtMs = now,
                            status = TransferStatus.ACTIVE,
                            speedBytesPerSec = metrics.speedBytesPerSec,
                            remainingSeconds = metrics.remainingSeconds,
                        )
                    } else {
                        record
                    }
                }

            val active = updated.firstOrNull { it.transferId == transferId }

            if (active != null) {
                notifications.showTransferProgress(active)

                val outboxUpdated =
                    OutboxPolicy.recordTransferProgress(state.queuedItems, transferId, active.percent)

                if (outboxUpdated != state.queuedItems) {
                    outboxStorage.save(outboxUpdated)
                }

                state.copy(transfers = updated, queuedItems = outboxUpdated)
            } else {
                state.copy(transfers = updated)
            }
        }
    }

    private fun onTransferEnded(computerId: String, transferId: String, how: Ended) {
        val now = System.currentTimeMillis()
        val computerName =
            _state.value.computers.firstOrNull { it.id == computerId }?.name ?: "Computer"
        val recordId = activeTransfersByBridgeId.remove(transferId)
        val wasPaused = pausedTransferIds.remove(transferId)
        val arrivals = completedArrivalsByTransfer.remove(transferId).orEmpty()

        notifications.cancelTransferProgress()

        when (how) {
            is Ended.Sent -> {
                val queued = OutboxPolicy.findByTransferId(_state.value.queuedItems, transferId)

                if (queued != null) {
                    outboxStorage.deleteStagedFiles(queued)
                    saveOutbox(OutboxPolicy.remove(_state.value.queuedItems, queued.id))
                }

                val existing =
                    _state.value.transfers.firstOrNull {
                        it.transferId == transferId || (recordId != null && it.id == recordId)
                    }

                _state.update { state ->
                    state.copy(
                        transfers =
                            state.transfers.map { t ->
                                if (t.transferId == transferId || (recordId != null && t.id == recordId)) {
                                    t.copy(
                                        bytesTransferred = t.totalBytes,
                                        updatedAtMs = now,
                                        status = TransferStatus.DONE,
                                        paused = false,
                                        failureKind = null,
                                    )
                                } else {
                                    t
                                }
                            },
                    )
                }

                if (existing != null) {
                    val isPhotos =
                        (queued?.kind as? QueuedKind.Files)?.files?.all {
                            it.mimeType?.startsWith("image/") == true
                        } == true

                    recordActivity(
                        ActivityEntry(
                            id = UUID.randomUUID().toString(),
                            computerId = computerId,
                            direction = TransferDirection.TO_COMPUTER,
                            kind = ActivityKind.FILES,
                            title = existing.displayTitle,
                            itemCount = existing.count,
                            isAllPhotos = isPhotos,
                            sizeBytes = existing.totalBytes,
                            timestampMs = now,
                        ),
                    )
                }

                scope.launch {
                    flushOutboxFor(computerId)
                }
            }

            is Ended.Arrived -> {
                val first = arrivals.firstOrNull()
                val existing =
                    _state.value.transfers.firstOrNull {
                        it.transferId == transferId || (recordId != null && it.id == recordId)
                    }

                _state.update { state ->
                    state.copy(
                        transfers =
                            state.transfers.map { t ->
                                if (t.transferId == transferId || (recordId != null && t.id == recordId)) {
                                    t.copy(
                                        names = arrivals.map { it.displayName }.ifEmpty { how.names },
                                        bytesTransferred = t.totalBytes,
                                        updatedAtMs = now,
                                        status = TransferStatus.DONE,
                                        completedUri = first?.uri?.toString(),
                                        mimeType = first?.mimeType,
                                    )
                                } else {
                                    t
                                }
                            },
                    )
                }

                if (first != null) {
                    notifications.showFileArrived(
                        computerName = computerName,
                        displayName = first.displayName,
                        uri = first.uri,
                        mimeType = first.mimeType,
                    )
                }

                val isPhotos = arrivals.isNotEmpty() && arrivals.all { it.mimeType.startsWith("image/") }

                recordActivity(
                    ActivityEntry(
                        id = UUID.randomUUID().toString(),
                        computerId = computerId,
                        direction = TransferDirection.FROM_COMPUTER,
                        kind = ActivityKind.FILES,
                        title = first?.displayName ?: how.names.firstOrNull() ?: "Files",
                        itemCount = arrivals.size.coerceAtLeast(how.names.size).coerceAtLeast(1),
                        isAllPhotos = isPhotos,
                        sizeBytes = existing?.totalBytes ?: arrivals.sumOf { it.sizeBytes },
                        timestampMs = now,
                        contentUri = first?.uri?.toString(),
                        mimeType = first?.mimeType,
                    ),
                )
            }

            is Ended.RefusedByThem -> {
                val failure =
                    when (how.why) {
                        Refusal.NO_ROOM -> TransferFailureKind.NO_ROOM
                        Refusal.NOT_ALLOWED -> TransferFailureKind.NOT_ALLOWED
                        Refusal.BY_THE_PERSON -> TransferFailureKind.REFUSED
                        Refusal.TOO_MANY_AT_ONCE -> TransferFailureKind.TOO_MANY_AT_ONCE
                        Refusal.UNKNOWN -> TransferFailureKind.OTHER
                    }

                markTransferFailed(transferId, recordId, failure)
            }

            is Ended.StoppedByThem -> {
                if (wasPaused) {
                    return
                }

                val failure = mapStopReason(how.why)

                markTransferFailed(transferId, recordId, failure)
            }

            is Ended.StoppedHere -> {
                if (wasPaused) {
                    return
                }

                val failure = mapStopReason(how.why)

                markTransferFailed(transferId, recordId, failure)
            }
        }
    }

    private fun markTransferFailed(
        transferId: String,
        recordId: String?,
        failure: TransferFailureKind,
    ) {
        val now = System.currentTimeMillis()
        val existing =
            _state.value.transfers.firstOrNull {
                it.transferId == transferId || (recordId != null && it.id == recordId)
            }
        val pausedOutbox =
            OutboxPolicy.markPaused(
                _state.value.queuedItems,
                transferId,
                existing?.percent ?: 0,
            )

        saveOutbox(pausedOutbox)

        _state.update { state ->
            state.copy(
                transfers =
                    state.transfers.map { t ->
                        if (t.transferId == transferId || (recordId != null && t.id == recordId)) {
                            t.copy(
                                updatedAtMs = now,
                                status = TransferStatus.FAILED,
                                failureKind = failure,
                                brokeOffPercent = t.percent.takeIf { it in 1..99 },
                            )
                        } else {
                            t
                        }
                    },
            )
        }
    }

    private fun onPictureArrived(computerId: String, pictureId: String) {
        onPictureArrivedHook?.invoke(computerId, pictureId)
        val bytes = pictureBytes(pictureId) ?: return
        val player = _state.value.playerByComputer[computerId]

        if (player != null && player.artPictureId == pictureId) {
            val updated = player.copy(artBytes = bytes)

            _state.update { state ->
                state.copy(playerByComputer = state.playerByComputer + (computerId to updated))
            }
            onRemotePlayerChanged?.invoke(computerId, updated)
        }
    }

    private fun loadOutboxAndPruneExpired() {
        val loaded = outboxStorage.load()
        val now = System.currentTimeMillis()
        val partition = OutboxPolicy.partitionExpired(loaded, now)

        for (expired in partition.expired) {
            outboxStorage.deleteStagedFiles(expired)
            if (expired.kind is QueuedKind.Files) {
                val failedRecord =
                    TransferRecord(
                        id = UUID.randomUUID().toString(),
                        transferId = expired.kind.transferId,
                        computerId = expired.computerId,
                        direction = TransferDirection.TO_COMPUTER,
                        names = expired.kind.files.map { it.displayName },
                        count = expired.kind.files.size,
                        bytesTransferred = 0L,
                        totalBytes = expired.totalBytes,
                        startedAtMs = expired.createdAtMs,
                        updatedAtMs = now,
                        status = TransferStatus.FAILED,
                        failureKind = TransferFailureKind.EXPIRED,
                    )

                _state.update { state ->
                    state.copy(transfers = listOf(failedRecord) + state.transfers)
                }
            }
        }

        saveOutbox(partition.active)
    }

    private fun mutateOutbox(transform: (List<QueuedItem>) -> List<QueuedItem>): List<QueuedItem> =
        synchronized(outboxLock) {
            val updated = transform(_state.value.queuedItems)

            outboxStorage.save(updated)
            _state.update { it.copy(queuedItems = updated) }
            updated
        }

    private fun enqueueItem(item: QueuedItem) {
        mutateOutbox { current -> OutboxPolicy.enqueue(current, item) }
    }

    private fun saveOutbox(items: List<QueuedItem>) {
        synchronized(outboxLock) {
            outboxStorage.save(items)
            _state.update { it.copy(queuedItems = items) }
        }
    }

    private fun flushOutboxFor(computerId: String) {
        val engine = phone ?: return

        if (!runCatching { engine.isNear(computerId) }.getOrDefault(false)) {
            return
        }

        loadOutboxAndPruneExpired()

        val now = System.currentTimeMillis()
        val due = OutboxPolicy.dueForComputer(_state.value.queuedItems, computerId, now)

        for (item in due) {
            when (val kind = item.kind) {
                is QueuedKind.Link -> {
                    if (tellWord(computerId, Word.Link(kind.address))) {
                        saveOutbox(OutboxPolicy.remove(_state.value.queuedItems, item.id))
                        recordActivity(
                            ActivityEntry(
                                id = UUID.randomUUID().toString(),
                                computerId = computerId,
                                direction = TransferDirection.TO_COMPUTER,
                                kind = ActivityKind.LINK,
                                title = LinkSafety.displayHostAndPath(kind.address),
                                timestampMs = System.currentTimeMillis(),
                                openUrl = kind.address,
                            ),
                        )
                    }
                }

                is QueuedKind.Clipboard -> {
                    if (tellWord(computerId, Word.Clipboard(kind.text))) {
                        saveOutbox(OutboxPolicy.remove(_state.value.queuedItems, item.id))
                        recordActivity(
                            ActivityEntry(
                                id = UUID.randomUUID().toString(),
                                computerId = computerId,
                                direction = TransferDirection.TO_COMPUTER,
                                kind = ActivityKind.CLIPBOARD,
                                title = kind.text.lineSequence().firstOrNull()?.take(80) ?: kind.text,
                                timestampMs = System.currentTimeMillis(),
                            ),
                        )
                    }
                }

                is QueuedKind.Files -> {
                    val alreadyActive =
                        kind.transferId != null && activeTransfersByBridgeId.containsKey(kind.transferId)

                    if (alreadyActive) {
                        continue
                    }

                    val hasActiveSendForComputer =
                        _state.value.transfers.any {
                            it.computerId == computerId &&
                                it.direction == TransferDirection.TO_COMPUTER &&
                                it.status == TransferStatus.ACTIVE
                        }

                    if (hasActiveSendForComputer) {
                        continue
                    }

                    startFileQueuedItem(engine, item, kind)
                }
            }
        }
    }

    private fun startFileQueuedItem(engine: Phone, item: QueuedItem, kind: QueuedKind.Files) {
        val basket = Basket()
        var addedAny = false

        for (file in kind.files) {
            val localFile = File(file.stagedPath)

            if (!localFile.exists()) {
                continue
            }

            runCatching {
                android.os.ParcelFileDescriptor.open(
                    localFile,
                    android.os.ParcelFileDescriptor.MODE_READ_ONLY,
                ).use { pfd ->
                    basket.addOpen(file.displayName, pfd.fd, file.modifiedMs)
                    addedAny = true
                }
            }
        }

        if (!addedAny) {
            outboxStorage.deleteStagedFiles(item)
            saveOutbox(OutboxPolicy.remove(_state.value.queuedItems, item.id))
            return
        }

        try {
            val transferId = engine.send(item.computerId, basket, SendAs.FILES, kind.transferId)
            val now = System.currentTimeMillis()
            val recordId = UUID.randomUUID().toString()

            activeTransfersByBridgeId[transferId] = recordId
            saveOutbox(OutboxPolicy.attachTransferId(_state.value.queuedItems, item.id, transferId))

            val record =
                TransferRecord(
                    id = recordId,
                    transferId = transferId,
                    computerId = item.computerId,
                    direction = TransferDirection.TO_COMPUTER,
                    names = kind.files.map { it.displayName },
                    count = kind.files.size,
                    bytesTransferred = 0L,
                    totalBytes = basket.bytes().toLong(),
                    startedAtMs = now,
                    updatedAtMs = now,
                    status = TransferStatus.ACTIVE,
                    queuedItemId = item.id,
                )

            _state.update { state ->
                state.copy(
                    transfers =
                        listOf(record) + state.transfers.filterNot { it.queuedItemId == item.id },
                )
            }
        } catch (e: PhoneException) {
            if (e is PhoneException.NoRoom) {
                val now = System.currentTimeMillis()
                val failed =
                    TransferRecord(
                        id = UUID.randomUUID().toString(),
                        transferId = kind.transferId,
                        computerId = item.computerId,
                        direction = TransferDirection.TO_COMPUTER,
                        names = kind.files.map { it.displayName },
                        count = kind.files.size,
                        bytesTransferred = 0L,
                        totalBytes = item.totalBytes,
                        startedAtMs = now,
                        updatedAtMs = now,
                        status = TransferStatus.FAILED,
                        failureKind = TransferFailureKind.NO_ROOM,
                        neededBytes = e.needed.toLong(),
                        freeBytes = e.free.toLong(),
                        queuedItemId = item.id,
                    )

                saveOutbox(OutboxPolicy.markPaused(_state.value.queuedItems, kind.transferId ?: "", 0))
                _state.update { state ->
                    state.copy(transfers = listOf(failed) + state.transfers)
                }
            } else if (e is PhoneException.NotAllowed) {
                val now = System.currentTimeMillis()
                val failed =
                    TransferRecord(
                        id = UUID.randomUUID().toString(),
                        transferId = kind.transferId,
                        computerId = item.computerId,
                        direction = TransferDirection.TO_COMPUTER,
                        names = kind.files.map { it.displayName },
                        count = kind.files.size,
                        bytesTransferred = 0L,
                        totalBytes = item.totalBytes,
                        startedAtMs = now,
                        updatedAtMs = now,
                        status = TransferStatus.FAILED,
                        failureKind = TransferFailureKind.NOT_ALLOWED,
                        queuedItemId = item.id,
                    )

                _state.update { state ->
                    state.copy(transfers = listOf(failed) + state.transfers)
                }
            }
        } finally {
            runCatching { basket.close() }
        }
    }

    private fun syncComputersFromEngine() {
        val engine = phone ?: return
        val known = runCatching { engine.computers() }.getOrDefault(emptyList())
        val existingById = _state.value.computers.associateBy { it.id }
        val networkName = _state.value.currentNetworkName

        val uiList =
            known.map { comp ->
                val prev = existingById[comp.id]
                val near = runCatching { engine.isNear(comp.id) }.getOrDefault(false)

                ComputerUi(
                    id = comp.id,
                    name = comp.name,
                    isNear = near,
                    batteryPercent = prev?.batteryPercent,
                    batteryCharging = prev?.batteryCharging ?: false,
                    networkName = if (near) networkName ?: prev?.networkName else preferences.lastNetworkName(comp.id),
                    lastSeenMs = preferences.lastSeenMs(comp.id) ?: prev?.lastSeenMs,
                    pairedAtMs = preferences.pairedAtMs(comp.id) ?: prev?.pairedAtMs,
                    may = comp.may.map { it.toModelPower() }.toSet(),
                    allows = comp.allows.map { it.toModelPower() }.toSet(),
                    typedPlaces = comp.typedPlaces,
                )
            }

        val preferredId = preferences.selectedComputerId()
        val chosen =
            uiList.firstOrNull { it.id == preferredId }?.id
                ?: _state.value.selectedComputerId?.takeIf { id -> uiList.any { it.id == id } }
                ?: uiList.firstOrNull()?.id

        _state.update {
            it.copy(
                computers = uiList,
                selectedComputerId = chosen,
            )
        }
    }

    private fun recordActivity(entry: ActivityEntry) {
        _state.update { state ->
            state.copy(activities = (listOf(entry) + state.activities).take(60))
        }
    }

    private fun mapStopReason(reason: StopReason): TransferFailureKind =
        when (reason) {
            StopReason.CALLED_OFF -> TransferFailureKind.CANCELLED
            StopReason.CANNOT_BE_READ -> TransferFailureKind.UNREADABLE
            StopReason.CANNOT_BE_WRITTEN -> TransferFailureKind.UNWRITABLE
            StopReason.SPOILT -> TransferFailureKind.SPOILT
            else -> TransferFailureKind.OTHER
        }

    private fun ensurePort(address: String): String {
        if (address.startsWith("[")) {
            return if (address.contains("]:")) address else "$address:23833"
        }

        if (address.count { it == ':' } == 1) {
            return address
        }

        if (address.count { it == ':' } > 1) {
            return "[$address]:23833"
        }

        return "$address:23833"
    }

    private fun allPhonePowers(): List<Power> =
        buildList {
            add(Power.SEND_FILES)
            add(Power.OPEN_LINKS)
            add(Power.SET_CLIPBOARD)
            add(Power.SHOW_NOTICES)
            add(Power.ACT_ON_NOTICES)
            add(Power.SHOW_PLAYING)
            add(Power.CONTROL_PLAYING)
            add(Power.SHOW_BATTERY)
            add(Power.RING)
            add(Power.STEER)
            add(Power.BROWSE_FILES)
            if (CallDecisions.supportsCallDetection(Build.VERSION.SDK_INT)) {
                add(Power.PAUSE_FOR_CALLS)
            }
        }

    private fun defaultMayPowers(): List<Power> =
        BrowseFilesPolicy.DEFAULT_MAY_POWERS.map { it.toBridgePower() }

    companion object {
        private const val TYPED_PAIR_SERVICE = "vde-typed-pair"
        private const val MAX_STEER_BURST = 120
        private val STORE_PAUSES_MS = listOf(250L, 500L, 1_000L)

        fun isNotificationListenerEnabled(context: Context): Boolean {
            val enabled =
                Settings.Secure.getString(context.contentResolver, "enabled_notification_listeners")
                    ?: return false

            return enabled.contains(context.packageName)
        }

        private fun isTablet(context: Context): Boolean {
            val layout = context.resources.configuration.screenLayout and Configuration.SCREENLAYOUT_SIZE_MASK

            return layout >= Configuration.SCREENLAYOUT_SIZE_LARGE
        }

        private fun Power.toModelPower(): ComputerPower =
            when (this) {
                Power.SEND_FILES -> ComputerPower.SEND_FILES
                Power.OPEN_LINKS -> ComputerPower.OPEN_LINKS
                Power.SET_CLIPBOARD -> ComputerPower.SET_CLIPBOARD
                Power.SHOW_NOTICES -> ComputerPower.SHOW_NOTICES
                Power.ACT_ON_NOTICES -> ComputerPower.ACT_ON_NOTICES
                Power.SHOW_PLAYING -> ComputerPower.SHOW_PLAYING
                Power.CONTROL_PLAYING -> ComputerPower.CONTROL_PLAYING
                Power.SHOW_BATTERY -> ComputerPower.SHOW_BATTERY
                Power.RING -> ComputerPower.RING
                Power.STEER -> ComputerPower.STEER
                Power.PAUSE_FOR_CALLS -> ComputerPower.PAUSE_FOR_CALLS
                Power.BROWSE_FILES -> ComputerPower.BROWSE_FILES
            }

        private fun ComputerPower.toBridgePower(): Power =
            when (this) {
                ComputerPower.SEND_FILES -> Power.SEND_FILES
                ComputerPower.OPEN_LINKS -> Power.OPEN_LINKS
                ComputerPower.SET_CLIPBOARD -> Power.SET_CLIPBOARD
                ComputerPower.SHOW_NOTICES -> Power.SHOW_NOTICES
                ComputerPower.ACT_ON_NOTICES -> Power.ACT_ON_NOTICES
                ComputerPower.SHOW_PLAYING -> Power.SHOW_PLAYING
                ComputerPower.CONTROL_PLAYING -> Power.CONTROL_PLAYING
                ComputerPower.SHOW_BATTERY -> Power.SHOW_BATTERY
                ComputerPower.RING -> Power.RING
                ComputerPower.STEER -> Power.STEER
                ComputerPower.PAUSE_FOR_CALLS -> Power.PAUSE_FOR_CALLS
                ComputerPower.BROWSE_FILES -> Power.BROWSE_FILES
            }

        private fun Player.toUi(computerId: String, artBytes: ByteArray?): RemotePlayerState =
            RemotePlayerState(
                computerId = computerId,
                key = key,
                name = name,
                title = title,
                artist = artist,
                album = album,
                isPlaying = state == PlayerState.PLAYS,
                positionMs = positionMs?.toLong(),
                lengthMs = lengthMs?.toLong(),
                artPictureId = art,
                artBytes = artBytes,
                canPlayPause =
                    can.contains(PlayerPower.PLAY_OR_PAUSE) ||
                        can.contains(PlayerPower.PLAY) ||
                        can.contains(PlayerPower.PAUSE),
                canNext = can.contains(PlayerPower.NEXT),
                canPrevious = can.contains(PlayerPower.PREVIOUS),
                canSeek = can.contains(PlayerPower.SEEK),
            )
    }
}
