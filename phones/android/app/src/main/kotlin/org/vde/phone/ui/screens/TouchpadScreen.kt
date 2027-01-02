package org.vde.phone.ui.screens

import android.content.Context
import android.os.Build
import android.text.Editable
import android.text.InputType
import android.text.SpannableStringBuilder
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityManager
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Backspace
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.outlined.KeyboardReturn
import androidx.compose.material.icons.outlined.CloudOff
import androidx.compose.material.icons.outlined.Keyboard
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.KeyboardArrowUp
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Slideshow
import androidx.compose.material.icons.outlined.TouchApp
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material3.Button
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.delay
import org.vde.phone.R
import org.vde.phone.model.AppUiState
import org.vde.phone.model.ComputerPower
import org.vde.phone.model.ModifierKey
import org.vde.phone.model.SteeringCodes
import org.vde.phone.model.SteeringOutput
import org.vde.phone.model.SyncedKeyboardHost
import org.vde.phone.model.TouchPoint
import org.vde.phone.model.TouchpadConfig
import org.vde.phone.model.TouchpadEngine
import org.vde.phone.ui.components.SquircleIcon

@Composable
fun TouchpadScreen(
    state: AppUiState,
    onBack: () -> Unit,
    onOpenTalkRemote: () -> Unit,
    onSteering: (String, List<SteeringOutput>) -> Unit,
    onSpeedChanged: (Float) -> Unit,
    onNaturalScrollChanged: (Boolean) -> Unit,
    onRegisterReleaseHandler: ((() -> Unit)?) -> Unit,
    initialKeyboardOpen: Boolean = false,
    initialSpeedOpen: Boolean = false,
    forceTalkBackForPreview: Boolean? = null,
) {
    val computer = state.activeComputer ?: return
    val canSteer = computer.isNear && computer.allows.contains(ComputerPower.STEER)
    val context = LocalContext.current
    val accessibilityManager = remember(context) { context.getSystemService(AccessibilityManager::class.java) }
    val talkBackOn =
        forceTalkBackForPreview ?: (accessibilityManager?.isTouchExplorationEnabled == true)

    var keyboardOpen by remember { mutableStateOf(initialKeyboardOpen) }
    var speedPanelOpen by remember { mutableStateOf(initialSpeedOpen) }
    var activeModifiers by remember { mutableStateOf<Set<ModifierKey>>(emptySet()) }
    var timerSignal by remember { mutableIntStateOf(0) }

    val engine = remember { TouchpadEngine() }
    val inputViewHolder = remember { mutableStateOf<NoLearningInputView?>(null) }
    val keyboardHost =
        remember {
            SyncedKeyboardHost(
                onSyncEditor = { syncedText, resetInput ->
                    inputViewHolder.value?.applySync(syncedText, resetInput)
                },
            )
        }

    val latestComputerId by rememberUpdatedState(computer.id)
    val latestCanSteer by rememberUpdatedState(canSteer)
    val latestOnSteering by rememberUpdatedState(onSteering)

    fun emitSteering(outputs: List<SteeringOutput>) {
        if (outputs.any { it is SteeringOutput.Button }) {
            keyboardHost.onCaretMoved()
        }

        if (outputs.isNotEmpty() && latestCanSteer) {
            latestOnSteering(latestComputerId, outputs)
        }
    }

    fun releaseHeldNow() {
        val released = engine.releaseAll() + keyboardHost.clearSession()

        activeModifiers = emptySet()
        inputViewHolder.value?.hideKeyboard()
        if (released.isNotEmpty()) {
            latestOnSteering(latestComputerId, released)
        }
    }

    DisposableEffect(Unit) {
        onRegisterReleaseHandler { releaseHeldNow() }
        onDispose {
            onRegisterReleaseHandler(null)
            releaseHeldNow()
        }
    }

    LaunchedEffect(canSteer) {
        if (!canSteer) {
            releaseHeldNow()
            keyboardOpen = false
        }
    }

    LaunchedEffect(activeModifiers, canSteer) {
        if (!canSteer || activeModifiers.isEmpty()) {
            return@LaunchedEffect
        }

        while (true) {
            delay(1_000L)
            if (latestCanSteer && keyboardHost.hasHeldModifiers()) {
                latestOnSteering(latestComputerId, listOf(SteeringOutput.Move(0, 0)))
            }
        }
    }

    LaunchedEffect(timerSignal, canSteer) {
        if (!canSteer) {
            return@LaunchedEffect
        }

        while (engine.hasPendingTimer()) {
            withFrameNanos { frameNanos ->
                val outputs = engine.onTick(frameNanos / 1_000_000L)

                if (outputs.isNotEmpty()) {
                    emitSteering(outputs)
                }
            }
        }
    }

    Surface(
        modifier = Modifier.fillMaxSize().semantics { testTag = "touchpad_screen" },
        color = MaterialTheme.colorScheme.surface,
    ) {
        Column(
            modifier =
                Modifier
                    .fillMaxSize()
                    .statusBarsPadding()
                    .navigationBarsPadding()
                    .imePadding(),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Row(
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .widthIn(max = 600.dp)
                        .defaultMinSize(minHeight = 64.dp)
                        .padding(horizontal = 8.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                IconButton(
                    onClick = {
                        releaseHeldNow()
                        onBack()
                    },
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Outlined.ArrowBack,
                        contentDescription = stringResource(R.string.action_back),
                    )
                }

                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.touchpad_title),
                        style = MaterialTheme.typography.titleLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = computer.name,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                IconButton(
                    onClick = {
                        if (canSteer) {
                            val next = !keyboardOpen

                            keyboardOpen = next
                            if (!next) {
                                val cleared = keyboardHost.clearSession()

                                activeModifiers = emptySet()
                                inputViewHolder.value?.hideKeyboard()
                                emitSteering(cleared)
                            } else {
                                speedPanelOpen = false
                            }
                        }
                    },
                    enabled = canSteer,
                    modifier =
                        Modifier
                            .size(48.dp)
                            .clip(CircleShape)
                            .background(
                                if (keyboardOpen) {
                                    MaterialTheme.colorScheme.primaryContainer
                                } else {
                                    MaterialTheme.colorScheme.surfaceContainerHigh
                                },
                            )
                            .semantics { testTag = "touchpad_keyboard_button" },
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Keyboard,
                        contentDescription = stringResource(R.string.action_keyboard),
                        tint =
                            if (keyboardOpen) {
                                MaterialTheme.colorScheme.onPrimaryContainer
                            } else {
                                MaterialTheme.colorScheme.onSurface
                            },
                    )
                }

                IconButton(
                    onClick = {
                        releaseHeldNow()
                        onOpenTalkRemote()
                    },
                    modifier =
                        Modifier
                            .size(48.dp)
                            .clip(CircleShape)
                            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
                            .semantics { testTag = "touchpad_talk_remote_button" },
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Slideshow,
                        contentDescription = stringResource(R.string.action_talk_remote),
                        tint = MaterialTheme.colorScheme.onSurface,
                    )
                }

                IconButton(
                    onClick = {
                        speedPanelOpen = !speedPanelOpen
                        if (speedPanelOpen && keyboardOpen) {
                            val cleared = keyboardHost.clearSession()

                            activeModifiers = emptySet()
                            keyboardOpen = false
                            inputViewHolder.value?.hideKeyboard()
                            emitSteering(cleared)
                        }
                    },
                    modifier =
                        Modifier
                            .size(48.dp)
                            .clip(CircleShape)
                            .background(
                                if (speedPanelOpen) {
                                    MaterialTheme.colorScheme.primaryContainer
                                } else {
                                    MaterialTheme.colorScheme.surfaceContainerHigh
                                },
                            )
                            .semantics { testTag = "touchpad_speed_button" },
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Tune,
                        contentDescription = stringResource(R.string.action_pointer_speed),
                        tint =
                            if (speedPanelOpen) {
                                MaterialTheme.colorScheme.onPrimaryContainer
                            } else {
                                MaterialTheme.colorScheme.onSurface
                            },
                    )
                }
            }

            Column(
                modifier =
                    Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .widthIn(max = 600.dp)
                        .padding(horizontal = 16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (speedPanelOpen) {
                    SpeedSettingsCard(
                        speed = state.touchpadSpeed,
                        naturalScroll = state.touchpadNaturalScroll,
                        onSpeedChanged = onSpeedChanged,
                        onNaturalScrollChanged = onNaturalScrollChanged,
                    )
                }

                if (!canSteer) {
                    SteerUnavailableCard(
                        computerName = computer.name,
                        isNear = computer.isNear,
                        modifier = Modifier.weight(1f),
                    )
                } else if (talkBackOn) {
                    TalkBackTouchpadCard(
                        onSteering = { emitSteering(it) },
                        onOpenKeyboard = { keyboardOpen = true },
                        onOpenTalkRemote = {
                            releaseHeldNow()
                            onOpenTalkRemote()
                        },
                        modifier = Modifier.weight(1f),
                    )
                } else {
                    val surfaceDesc = stringResource(R.string.touchpad_surface_desc)

                    Surface(
                        shape = RoundedCornerShape(28.dp),
                        color = MaterialTheme.colorScheme.surfaceContainer,
                        modifier =
                            Modifier
                                .weight(1f)
                                .fillMaxWidth()
                                .semantics {
                                    contentDescription = surfaceDesc
                                    testTag = "touchpad_surface"
                                },
                    ) {
                        Box(modifier = Modifier.fillMaxSize()) {
                            TouchpadRawSurface(
                                engine = engine,
                                speed = state.touchpadSpeed.toDouble(),
                                naturalScroll = state.touchpadNaturalScroll,
                                onOutputs = { outputs ->
                                    emitSteering(outputs)
                                    if (engine.hasPendingTimer()) {
                                        timerSignal++
                                    }
                                },
                                modifier = Modifier.fillMaxSize(),
                            )

                            Text(
                                text = stringResource(R.string.touchpad_hint),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                textAlign = TextAlign.Center,
                                modifier =
                                    Modifier
                                        .align(Alignment.BottomCenter)
                                        .padding(horizontal = 20.dp, vertical = 16.dp),
                            )
                        }
                    }
                }

                if (keyboardOpen && canSteer) {
                    KeyboardBar(
                        activeModifiers = activeModifiers,
                        onToggleModifier = { mod ->
                            val out = keyboardHost.toggleModifier(mod)

                            activeModifiers = keyboardHost.activeModifiers()
                            emitSteering(out)
                        },
                        onSpecialKey = { code ->
                            val out = keyboardHost.onSpecialKey(code)

                            activeModifiers = keyboardHost.activeModifiers()
                            emitSteering(out)
                        },
                        onBackspace = {
                            val out = keyboardHost.onBackspaceKey()

                            activeModifiers = keyboardHost.activeModifiers()
                            emitSteering(out)
                        },
                    )

                    AndroidView(
                        factory = { ctx ->
                            NoLearningInputView(ctx).also { view ->
                                view.applySync(keyboardHost.editorText(), resetInput = false)
                                view.onTextUpdated = { text ->
                                    val out = keyboardHost.onEditorTextChanged(text)

                                    activeModifiers = keyboardHost.activeModifiers()
                                    emitSteering(out)
                                }
                                view.onBackspaceWhenEmpty = {
                                    val out = keyboardHost.onBackspaceKey()

                                    activeModifiers = keyboardHost.activeModifiers()
                                    emitSteering(out)
                                }
                                view.onKeyEventCode = { evdev ->
                                    val out = keyboardHost.onSpecialKey(evdev)

                                    activeModifiers = keyboardHost.activeModifiers()
                                    emitSteering(out)
                                }
                                inputViewHolder.value = view
                                view.scheduleShowKeyboard()
                            }
                        },
                        onRelease = { view ->
                            view.hideKeyboard()
                            if (inputViewHolder.value === view) {
                                inputViewHolder.value = null
                            }
                        },
                        modifier = Modifier.size(1.dp),
                    )
                }

                Spacer(modifier = Modifier.height(8.dp))
            }
        }
    }
}

@Composable
private fun TouchpadRawSurface(
    engine: TouchpadEngine,
    speed: Double,
    naturalScroll: Boolean,
    onOutputs: (List<SteeringOutput>) -> Unit,
    modifier: Modifier = Modifier,
) {
    val latestSpeed by rememberUpdatedState(speed)
    val latestNatural by rememberUpdatedState(naturalScroll)
    val latestOnOutputs by rememberUpdatedState(onOutputs)

    AndroidView(
        factory = { ctx ->
            object : View(ctx) {
                init {
                    isClickable = true
                    isFocusable = false
                }

                private fun updateConfigForSize() {
                    val metrics = resources.displayMetrics
                    val xdpi = metrics.xdpi.takeIf { it > 40f } ?: (metrics.density * 160f)
                    val ydpi = metrics.ydpi.takeIf { it > 40f } ?: (metrics.density * 160f)
                    val widthMm = width.toDouble() / xdpi * 25.4
                    val heightMm = height.toDouble() / ydpi * 25.4

                    engine.updateConfig(
                        TouchpadConfig(
                            surfaceWidthMm = widthMm.coerceAtLeast(20.0),
                            surfaceHeightMm = heightMm.coerceAtLeast(20.0),
                            speed = latestSpeed,
                            naturalScroll = latestNatural,
                        ),
                    )
                }

                override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
                    super.onSizeChanged(w, h, oldw, oldh)
                    updateConfigForSize()
                }

                override fun performClick(): Boolean {
                    super.performClick()
                    return true
                }

                override fun onTouchEvent(event: MotionEvent): Boolean {
                    updateConfigForSize()

                    val metrics = resources.displayMetrics
                    val xdpi = metrics.xdpi.takeIf { it > 40f } ?: (metrics.density * 160f)
                    val ydpi = metrics.ydpi.takeIf { it > 40f } ?: (metrics.density * 160f)
                    val meanDpi = ((xdpi + ydpi) * 0.5).coerceAtLeast(40.0)
                    val action = event.actionMasked
                    val isFlagCanceled =
                        Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                            (event.flags and MotionEvent.FLAG_CANCELED) != 0

                    if (action == MotionEvent.ACTION_CANCEL || isFlagCanceled) {
                        val out = engine.onCancel(event.eventTime)

                        if (out.isNotEmpty()) {
                            latestOnOutputs(out)
                        }
                        return true
                    }

                    val collected = mutableListOf<SteeringOutput>()
                    val historySize = event.historySize

                    for (h in 0 until historySize) {
                        val pts = ArrayList<TouchPoint>(event.pointerCount)

                        for (p in 0 until event.pointerCount) {
                            pts.add(
                                TouchPoint(
                                    id = event.getPointerId(p),
                                    xMm = event.getHistoricalX(p, h) / xdpi * 25.4,
                                    yMm = event.getHistoricalY(p, h) / ydpi * 25.4,
                                    majorMm = event.getHistoricalTouchMajor(p, h) / meanDpi * 25.4,
                                    toolIsPalm = isPalmToolType(event.getToolType(p)),
                                ),
                            )
                        }

                        collected.addAll(engine.onFrame(event.getHistoricalEventTime(h), pts))
                    }

                    val liftedIndex =
                        when (action) {
                            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> event.actionIndex
                            else -> -1
                        }
                    val currentPts = ArrayList<TouchPoint>(event.pointerCount)

                    for (p in 0 until event.pointerCount) {
                        if (p == liftedIndex) {
                            continue
                        }

                        currentPts.add(
                            TouchPoint(
                                id = event.getPointerId(p),
                                xMm = event.getX(p) / xdpi * 25.4,
                                yMm = event.getY(p) / ydpi * 25.4,
                                majorMm = event.getTouchMajor(p) / meanDpi * 25.4,
                                toolIsPalm = isPalmToolType(event.getToolType(p)),
                            ),
                        )
                    }

                    collected.addAll(engine.onFrame(event.eventTime, currentPts))
                    latestOnOutputs(collected)
                    if (action == MotionEvent.ACTION_UP) {
                        performClick()
                    }
                    return true
                }
            }
        },
        modifier = modifier,
    )
}

private fun isPalmToolType(toolType: Int): Boolean = toolType > MotionEvent.TOOL_TYPE_ERASER

@Composable
private fun SpeedSettingsCard(
    speed: Float,
    naturalScroll: Boolean,
    onSpeedChanged: (Float) -> Unit,
    onNaturalScrollChanged: (Boolean) -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth().semantics { testTag = "touchpad_speed_card" },
    ) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    text = stringResource(R.string.touchpad_speed_title),
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f),
                )
                if (speed != 0f) {
                    TextButton(onClick = { onSpeedChanged(0f) }) {
                        Text(stringResource(R.string.action_reset))
                    }
                }
            }

            Slider(
                value = speed,
                onValueChange = onSpeedChanged,
                valueRange = -1f..1f,
                modifier = Modifier.fillMaxWidth(),
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = stringResource(R.string.touchpad_speed_slow),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = stringResource(R.string.touchpad_speed_fast),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }

            Row(
                modifier =
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(16.dp))
                        .clickable { onNaturalScrollChanged(!naturalScroll) }
                        .padding(vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.touchpad_natural_scroll),
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Text(
                        text = stringResource(R.string.touchpad_natural_scroll_desc),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Switch(
                    checked = naturalScroll,
                    onCheckedChange = onNaturalScrollChanged,
                )
            }
        }
    }
}

@Composable
private fun KeyboardBar(
    activeModifiers: Set<ModifierKey>,
    onToggleModifier: (ModifierKey) -> Unit,
    onSpecialKey: (Int) -> Unit,
    onBackspace: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth().semantics { testTag = "keyboard_key_row" },
    ) {
        Column(
            modifier = Modifier.padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                ModifierChip(
                    label = stringResource(R.string.key_ctrl),
                    description = stringResource(R.string.key_ctrl_desc),
                    active = activeModifiers.contains(ModifierKey.CTRL),
                    onClick = { onToggleModifier(ModifierKey.CTRL) },
                )
                ModifierChip(
                    label = stringResource(R.string.key_alt),
                    description = stringResource(R.string.key_alt_desc),
                    active = activeModifiers.contains(ModifierKey.ALT),
                    onClick = { onToggleModifier(ModifierKey.ALT) },
                )
                ModifierChip(
                    label = stringResource(R.string.key_super),
                    description = stringResource(R.string.key_super_desc),
                    active = activeModifiers.contains(ModifierKey.SUPER),
                    onClick = { onToggleModifier(ModifierKey.SUPER) },
                )
                ModifierChip(
                    label = stringResource(R.string.key_shift),
                    description = stringResource(R.string.key_shift_desc),
                    active = activeModifiers.contains(ModifierKey.SHIFT),
                    onClick = { onToggleModifier(ModifierKey.SHIFT) },
                )
                KeyTextChip(
                    label = stringResource(R.string.key_esc),
                    description = stringResource(R.string.key_esc_desc),
                    onClick = { onSpecialKey(SteeringCodes.KEY_ESC) },
                )
                KeyTextChip(
                    label = stringResource(R.string.key_tab),
                    description = stringResource(R.string.key_tab_desc),
                    onClick = { onSpecialKey(SteeringCodes.KEY_TAB) },
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                KeyIconChip(
                    icon = Icons.AutoMirrored.Outlined.KeyboardArrowLeft,
                    description = stringResource(R.string.key_left_desc),
                    onClick = { onSpecialKey(SteeringCodes.KEY_LEFT) },
                    modifier = Modifier.weight(1f),
                )
                KeyIconChip(
                    icon = Icons.Outlined.KeyboardArrowUp,
                    description = stringResource(R.string.key_up_desc),
                    onClick = { onSpecialKey(SteeringCodes.KEY_UP) },
                    modifier = Modifier.weight(1f),
                )
                KeyIconChip(
                    icon = Icons.Outlined.KeyboardArrowDown,
                    description = stringResource(R.string.key_down_desc),
                    onClick = { onSpecialKey(SteeringCodes.KEY_DOWN) },
                    modifier = Modifier.weight(1f),
                )
                KeyIconChip(
                    icon = Icons.AutoMirrored.Outlined.KeyboardArrowRight,
                    description = stringResource(R.string.key_right_desc),
                    onClick = { onSpecialKey(SteeringCodes.KEY_RIGHT) },
                    modifier = Modifier.weight(1f),
                )
                KeyIconChip(
                    icon = Icons.AutoMirrored.Outlined.Backspace,
                    description = stringResource(R.string.key_backspace_desc),
                    onClick = onBackspace,
                    modifier = Modifier.weight(1.2f),
                )
                KeyIconChip(
                    icon = Icons.AutoMirrored.Outlined.KeyboardReturn,
                    description = stringResource(R.string.key_enter_desc),
                    onClick = { onSpecialKey(SteeringCodes.KEY_ENTER) },
                    primary = true,
                    modifier = Modifier.weight(1.2f),
                )
            }
        }
    }
}

@Composable
private fun ModifierChip(
    label: String,
    description: String,
    active: Boolean,
    onClick: () -> Unit,
) {
    val stateWord =
        stringResource(if (active) R.string.key_modifier_on else R.string.key_modifier_off)
    val bg =
        if (active) {
            MaterialTheme.colorScheme.primary
        } else {
            MaterialTheme.colorScheme.surfaceContainer
        }
    val fg =
        if (active) {
            MaterialTheme.colorScheme.onPrimary
        } else {
            MaterialTheme.colorScheme.onSurface
        }

    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = bg,
        contentColor = fg,
        modifier =
            Modifier
                .defaultMinSize(minWidth = 56.dp, minHeight = 44.dp)
                .semantics {
                    contentDescription = description
                    stateDescription = stateWord
                    role = Role.Button
                },
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
        ) {
            Text(text = label, style = MaterialTheme.typography.labelLarge)
        }
    }
}

@Composable
private fun KeyTextChip(
    label: String,
    description: String,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
        contentColor = MaterialTheme.colorScheme.onSurface,
        modifier =
            Modifier
                .defaultMinSize(minWidth = 52.dp, minHeight = 44.dp)
                .semantics {
                    contentDescription = description
                    role = Role.Button
                },
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
        ) {
            Text(text = label, style = MaterialTheme.typography.labelLarge)
        }
    }
}

@Composable
private fun KeyIconChip(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
) {
    val bg =
        if (primary) {
            MaterialTheme.colorScheme.primaryContainer
        } else {
            MaterialTheme.colorScheme.surfaceContainer
        }
    val fg =
        if (primary) {
            MaterialTheme.colorScheme.onPrimaryContainer
        } else {
            MaterialTheme.colorScheme.onSurface
        }

    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = bg,
        contentColor = fg,
        modifier =
            modifier
                .defaultMinSize(minHeight = 44.dp)
                .semantics {
                    contentDescription = description
                    role = Role.Button
                },
    ) {
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier.padding(vertical = 10.dp),
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                modifier = Modifier.size(22.dp),
            )
        }
    }
}

@Composable
private fun TalkBackTouchpadCard(
    onSteering: (List<SteeringOutput>) -> Unit,
    onOpenKeyboard: () -> Unit,
    onOpenTalkRemote: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = modifier.fillMaxWidth().semantics { testTag = "touchpad_talkback_card" },
    ) {
        Column(
            modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            SquircleIcon(
                size = 64.dp,
                cornerRadius = 22.dp,
                containerColor = MaterialTheme.colorScheme.secondaryContainer,
            ) {
                Icon(
                    imageVector = Icons.Outlined.TouchApp,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSecondaryContainer,
                    modifier = Modifier.size(32.dp),
                )
            }

            Text(
                text = stringResource(R.string.touchpad_talkback_note),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurface,
                textAlign = TextAlign.Center,
            )

            Row(
                modifier = Modifier.fillMaxWidth().height(IntrinsicSize.Max),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(
                    onClick = {
                        onSteering(
                            listOf(
                                SteeringOutput.Button(SteeringCodes.BTN_LEFT, true),
                                SteeringOutput.Button(SteeringCodes.BTN_LEFT, false),
                            ),
                        )
                    },
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 12.dp),
                    modifier = Modifier.weight(1f).fillMaxHeight().defaultMinSize(minHeight = 48.dp),
                ) {
                    Text(
                        text = stringResource(R.string.touchpad_left_click),
                        textAlign = TextAlign.Center,
                    )
                }
                FilledTonalButton(
                    onClick = {
                        onSteering(
                            listOf(
                                SteeringOutput.Button(SteeringCodes.BTN_RIGHT, true),
                                SteeringOutput.Button(SteeringCodes.BTN_RIGHT, false),
                            ),
                        )
                    },
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 12.dp),
                    modifier = Modifier.weight(1f).fillMaxHeight().defaultMinSize(minHeight = 48.dp),
                ) {
                    Text(
                        text = stringResource(R.string.touchpad_right_click),
                        textAlign = TextAlign.Center,
                    )
                }
            }

            FilledTonalButton(
                onClick = {
                    onSteering(
                        listOf(
                            SteeringOutput.Button(SteeringCodes.BTN_MIDDLE, true),
                            SteeringOutput.Button(SteeringCodes.BTN_MIDDLE, false),
                        ),
                    )
                },
                shape = RoundedCornerShape(20.dp),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
                modifier = Modifier.fillMaxWidth().defaultMinSize(minHeight = 48.dp),
            ) {
                Text(
                    text = stringResource(R.string.touchpad_middle_click),
                    textAlign = TextAlign.Center,
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth().height(IntrinsicSize.Max),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilledTonalButton(
                    onClick = {
                        onSteering(
                            listOf(
                                SteeringOutput.Scroll(0, -16_384, isOver = false),
                                SteeringOutput.Scroll(0, 0, isOver = true),
                            ),
                        )
                    },
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 12.dp),
                    modifier = Modifier.weight(1f).fillMaxHeight().defaultMinSize(minHeight = 48.dp),
                ) {
                    Text(
                        text = stringResource(R.string.touchpad_scroll_up),
                        textAlign = TextAlign.Center,
                    )
                }
                FilledTonalButton(
                    onClick = {
                        onSteering(
                            listOf(
                                SteeringOutput.Scroll(0, 16_384, isOver = false),
                                SteeringOutput.Scroll(0, 0, isOver = true),
                            ),
                        )
                    },
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 12.dp),
                    modifier = Modifier.weight(1f).fillMaxHeight().defaultMinSize(minHeight = 48.dp),
                ) {
                    Text(
                        text = stringResource(R.string.touchpad_scroll_down),
                        textAlign = TextAlign.Center,
                    )
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth().height(IntrinsicSize.Max),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilledTonalButton(
                    onClick = onOpenKeyboard,
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 12.dp),
                    modifier = Modifier.weight(1f).fillMaxHeight().defaultMinSize(minHeight = 48.dp),
                ) {
                    Text(
                        text = stringResource(R.string.action_keyboard),
                        textAlign = TextAlign.Center,
                    )
                }
                FilledTonalButton(
                    onClick = onOpenTalkRemote,
                    shape = RoundedCornerShape(20.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 12.dp),
                    modifier = Modifier.weight(1f).fillMaxHeight().defaultMinSize(minHeight = 48.dp),
                ) {
                    Text(
                        text = stringResource(R.string.action_talk_remote),
                        textAlign = TextAlign.Center,
                    )
                }
            }
        }
    }
}

@Composable
internal fun SteerUnavailableCard(
    computerName: String,
    isNear: Boolean,
    modifier: Modifier = Modifier,
) {
    Surface(
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = modifier.fillMaxWidth().semantics { testTag = "steer_unavailable_card" },
    ) {
        Column(
            modifier = Modifier.fillMaxSize().padding(28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            SquircleIcon(
                size = 80.dp,
                cornerRadius = 28.dp,
                containerColor = MaterialTheme.colorScheme.secondaryContainer,
            ) {
                Icon(
                    imageVector = if (isNear) Icons.Outlined.Lock else Icons.Outlined.CloudOff,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSecondaryContainer,
                    modifier = Modifier.size(38.dp),
                )
            }

            Text(
                text =
                    stringResource(
                        if (isNear) R.string.steer_off_title else R.string.steer_away_title,
                        computerName,
                    ),
                style = MaterialTheme.typography.titleLarge,
                textAlign = TextAlign.Center,
            )

            Text(
                text =
                    stringResource(
                        if (isNear) R.string.steer_off_body else R.string.steer_away_body,
                        computerName,
                    ),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
    }
}

private class NoLearningInputView(context: Context) : View(context) {
    private val editable = SpannableStringBuilder()
    private var suppressingCallbacks = false
    private val showKeyboardRunnable = Runnable { showKeyboard() }
    var onTextUpdated: (String) -> Unit = {}
    var onBackspaceWhenEmpty: () -> Unit = {}
    var onKeyEventCode: (Int) -> Unit = {}

    init {
        isFocusable = true
        isFocusableInTouchMode = true
    }

    fun applySync(text: String, resetInput: Boolean) {
        suppressingCallbacks = true
        try {
            editable.replace(0, editable.length, text)
        } finally {
            suppressingCallbacks = false
        }

        if (resetInput) {
            val imm = context.getSystemService(InputMethodManager::class.java)

            imm?.restartInput(this)
        }
    }

    fun scheduleShowKeyboard() {
        removeCallbacks(showKeyboardRunnable)
        post(showKeyboardRunnable)
    }

    fun showKeyboard() {
        if (!isAttachedToWindow) {
            return
        }

        requestFocus()
        val imm = context.getSystemService(InputMethodManager::class.java)

        imm?.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
    }

    fun hideKeyboard() {
        removeCallbacks(showKeyboardRunnable)
        val imm = context.getSystemService(InputMethodManager::class.java)
        val token = windowToken ?: rootView?.windowToken

        if (token != null) {
            imm?.hideSoftInputFromWindow(token, 0)
        }

        clearFocus()
    }

    override fun onDetachedFromWindow() {
        hideKeyboard()
        super.onDetachedFromWindow()
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        outAttrs.imeOptions =
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or
                EditorInfo.IME_FLAG_NO_EXTRACT_UI or
                EditorInfo.IME_ACTION_NONE

        return object : BaseInputConnection(this, true) {
            override fun getEditable(): Editable = this@NoLearningInputView.editable

            override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
                val ok = super.setComposingText(text, newCursorPosition)

                if (!suppressingCallbacks) {
                    onTextUpdated(this@NoLearningInputView.editable.toString())
                }
                return ok
            }

            override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                if (text != null && text.toString() == "\n") {
                    if (!suppressingCallbacks) {
                        onKeyEventCode(SteeringCodes.KEY_ENTER)
                    }
                    return true
                }

                val ok = super.commitText(text, newCursorPosition)

                if (!suppressingCallbacks) {
                    onTextUpdated(this@NoLearningInputView.editable.toString())
                }
                return ok
            }

            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                if (this@NoLearningInputView.editable.isEmpty() && beforeLength > 0) {
                    if (!suppressingCallbacks) {
                        repeat(beforeLength) { onBackspaceWhenEmpty() }
                    }
                    return true
                }

                val ok = super.deleteSurroundingText(beforeLength, afterLength)

                if (!suppressingCallbacks) {
                    onTextUpdated(this@NoLearningInputView.editable.toString())
                }
                return ok
            }

            override fun sendKeyEvent(event: KeyEvent): Boolean {
                if (event.action == KeyEvent.ACTION_DOWN) {
                    when (event.keyCode) {
                        KeyEvent.KEYCODE_DEL -> {
                            if (this@NoLearningInputView.editable.isEmpty()) {
                                if (!suppressingCallbacks) {
                                    onBackspaceWhenEmpty()
                                }
                                return true
                            }
                            val end = this@NoLearningInputView.editable.length
                            val start =
                                this@NoLearningInputView.editable.toString()
                                    .offsetByCodePoints(end, -1)

                            this@NoLearningInputView.editable.delete(start, end)
                            if (!suppressingCallbacks) {
                                onTextUpdated(this@NoLearningInputView.editable.toString())
                            }
                            return true
                        }
                        KeyEvent.KEYCODE_ENTER -> {
                            if (!suppressingCallbacks) {
                                onKeyEventCode(SteeringCodes.KEY_ENTER)
                            }
                            return true
                        }
                        KeyEvent.KEYCODE_TAB -> {
                            if (!suppressingCallbacks) {
                                onKeyEventCode(SteeringCodes.KEY_TAB)
                            }
                            return true
                        }
                        KeyEvent.KEYCODE_ESCAPE -> {
                            if (!suppressingCallbacks) {
                                onKeyEventCode(SteeringCodes.KEY_ESC)
                            }
                            return true
                        }
                        KeyEvent.KEYCODE_DPAD_LEFT -> {
                            if (!suppressingCallbacks) {
                                onKeyEventCode(SteeringCodes.KEY_LEFT)
                            }
                            return true
                        }
                        KeyEvent.KEYCODE_DPAD_RIGHT -> {
                            if (!suppressingCallbacks) {
                                onKeyEventCode(SteeringCodes.KEY_RIGHT)
                            }
                            return true
                        }
                        KeyEvent.KEYCODE_DPAD_UP -> {
                            if (!suppressingCallbacks) {
                                onKeyEventCode(SteeringCodes.KEY_UP)
                            }
                            return true
                        }
                        KeyEvent.KEYCODE_DPAD_DOWN -> {
                            if (!suppressingCallbacks) {
                                onKeyEventCode(SteeringCodes.KEY_DOWN)
                            }
                            return true
                        }
                    }
                }

                return super.sendKeyEvent(event)
            }
        }
    }
}
