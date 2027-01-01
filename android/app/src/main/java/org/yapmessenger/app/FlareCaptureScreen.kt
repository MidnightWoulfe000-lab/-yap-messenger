package org.yapmessenger.app

import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.outlined.Cameraswitch
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.delay

/** How often the ring is redrawn while recording. */
private const val RingFrameMs = 33L
/** Narrow enough for the capture row to sit within the preview on a small screen with large text. */
private val ShutterGap = 16.dp
/** Solid, so that a round control reads as a whole circle over a picture, the dark around it or both. */
internal val FlareControlFill = Color.White.copy(alpha = 0.14f).compositeOver(Ink)

/**
 * Yap's own camera for Flare, with one button: tap it for a photo, hold it for a clip of up to 15 seconds where the phone has a
 * hardware H.264 or HEVC encoder. There is no gallery here. What it takes is handed back as a [FlareDraft], stamped with the moment
 * it was taken. The preview shows the 9:16 that is saved, trimmed from the camera's picture, so what is shown is what is saved.
 */
@Composable
internal fun FlareCaptureScreen(
    video: ClipVideo?,
    onTaken: (FlareDraft) -> Unit,
    onCancel: () -> Unit,
    permissions: FlareCapturePermissions = rememberCapturePermissions(),
    device: FlareCaptureDevice = rememberFlareCamera(video),
    elapsed: () -> Long = SystemClock::elapsedRealtime
) {
    val control = remember { FlareCaptureControl(elapsed) }
    var message by remember { mutableStateOf("") }
    var recordedMs by remember { mutableLongStateOf(0L) }
    val view = LocalView.current
    val motion = yapMotionAllowed()
    val phase = control.phase
    val recording = phase == CapturePhase.Starting || phase == CapturePhase.Recording

    fun perform(step: CaptureStep) {
        when (step) {
            CaptureStep.Nothing -> {}
            CaptureStep.TakePhoto -> { message = ""; device.takePhoto { draft, problem -> control.photoDone(); if (draft != null) onTaken(draft) else message = problem.orEmpty() } }
            CaptureStep.StartRecording -> {
                message = ""; recordedMs = 0
                device.startClip(
                    permissions.microphone,
                    started = { control.recorderStarted(); view.announceForAccessibility("Recording") },
                    limit = { perform(control.limitReached()) },
                    failed = { control.failed(); message = it }
                )
            }
            CaptureStep.AskMicrophone -> permissions.requestMicrophone()
            CaptureStep.KeepClip -> {
                view.announceForAccessibility("Recording stopped")
                val draft = device.stopClip()
                if (draft != null) onTaken(draft) else message = "That clip didn't record."
            }
            is CaptureStep.DropClip -> {
                device.dropClip()
                view.announceForAccessibility("Recording stopped")
                message = step.message.orEmpty()
            }
        }
    }

    val latest by rememberUpdatedState(::perform)
    val ready by rememberUpdatedState(device.ready && permissions.camera)
    fun tap() { if (ready) latest(control.tap()) }
    fun hold() { if (ready) latest(control.hold(video != null, permissions.microphoneUndecided)) }

    LaunchedEffect(Unit) { if (!permissions.camera) permissions.requestCamera() }
    LaunchedEffect(recording) { while (recording) { recordedMs = control.recordedMs(); delay(RingFrameMs) } }
    // Leaving while recording throws the unfinished master away, whichever way the leaving happens.
    val leave = { latest(control.cancel()); onCancel() }
    BackHandler { leave() }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_PAUSE) latest(control.cancel())
            if (event == Lifecycle.Event.ON_RESUME) permissions.refresh()
            // Stop rather than pause: a permission question only pauses, and the preview stays behind it.
            if (event == Lifecycle.Event.ON_STOP) { control.photoDone(); device.stop() }
            if (event == Lifecycle.Event.ON_START) device.start()
        }
        owner.lifecycle.addObserver(observer)
        onDispose { owner.lifecycle.removeObserver(observer) }
    }
    DisposableEffect(Unit) { onDispose { control.cancel(); device.close() } }

    Box(Modifier.fillMaxSize().background(Ink).pointerInput(Unit) { detectTapGestures { } }.testTag("flare-capture")) {
        Box(Modifier.fillMaxSize().statusBarsPadding().displayCutoutPadding().navigationBarsPadding()) {
            val close = @Composable {
                IconButton(onClick = leave, Modifier.padding(8.dp).size(48.dp).clip(CircleShape).background(FlareControlFill)) {
                    Icon(Icons.Default.Close, "Close the camera", tint = Color.White)
                }
            }
            if (permissions.camera) FlareFrame(
                device.aspect,
                // Kept in place while recording, so that the button does not move under the finger.
                hint = { FlareHint(video != null, shown = !recording) }
            ) {
                device.Preview(Modifier.fillMaxSize().clip(YapShapes.Large))
                Column(
                    Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                    horizontalAlignment = Alignment.CenterHorizontally
                ) {
                    val overPicture = Modifier.clip(YapShapes.Small).background(Ink.copy(alpha = 0.7f)).padding(horizontal = 12.dp, vertical = 8.dp)
                    val words = message.ifEmpty { device.problem }
                    if (words.isNotEmpty()) Text(
                        words, color = Color.White, style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center,
                        modifier = overPicture.testTag("flare-capture-error").semantics { liveRegion = LiveRegionMode.Polite }
                    )
                    if (device.problem.isNotEmpty()) Button(
                        onClick = { message = ""; device.retry() },
                        colors = ButtonDefaults.buttonColors(containerColor = Lime, contentColor = Ink), shape = YapShapes.Medium,
                        modifier = Modifier.padding(top = 8.dp).heightIn(min = 48.dp).testTag("flare-camera-retry")
                    ) { Text("Try again") }
                    Row(Modifier.padding(top = 8.dp).testTag("flare-capture-controls"), verticalAlignment = Alignment.CenterVertically) {
                        Spacer(Modifier.size(56.dp))
                        Spacer(Modifier.width(ShutterGap))
                        Box(Modifier.background(Ink.copy(alpha = 0.45f), CircleShape)) {
                            Shutter(
                                phase = phase, enabled = device.ready && phase != CapturePhase.TakingPhoto, motion = motion,
                                ring = FlareCaptureControl.ring(recordedMs, motion), canRecord = video != null,
                                tap = ::tap, hold = ::hold,
                                release = { held -> latest(control.release(held)) }, cancel = { latest(control.cancel()) }
                            )
                        }
                        Spacer(Modifier.width(ShutterGap))
                        if (device.canSwitch && !recording) IconButton(
                            onClick = { message = ""; device.switch() },
                            Modifier.size(56.dp).clip(CircleShape).background(FlareControlFill).testTag("flare-switch-camera")
                        ) { Icon(Icons.Outlined.Cameraswitch, "Switch camera", tint = Color.White) }
                        else Spacer(Modifier.size(56.dp))
                    }
                }
            } else NoCamera(permissions)
            close()
        }
    }
}

/**
 * Where the picture goes, on the camera and on the post screen alike, so that a photo does not move once taken: as wide as the screen
 * from the top, or fitted by height on a short screen, with [hint] at the bottom and any spare room between them.
 */
@Composable
internal fun FlareFrame(aspect: Float, hint: @Composable () -> Unit, picture: @Composable BoxScope.() -> Unit) {
    Column(Modifier.fillMaxSize()) {
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
            Box(Modifier.aspectRatio(aspect, matchHeightConstraintsFirst = maxWidth / maxHeight > aspect), content = picture)
        }
        hint()
    }
}

/** The camera's hint. The post screen keeps the same room for it, unseen. */
@Composable
internal fun FlareHint(clips: Boolean, shown: Boolean) {
    Text(
        if (clips) "Tap for a photo, hold for a clip" else "Tap for a photo",
        color = if (shown) Color.White else Color.Transparent, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)
            .then(if (shown) Modifier.testTag("flare-capture-hint") else Modifier.clearAndSetSemantics {})
    )
}

/** The one button: a lime centre, coral while a clip is being taken, inside a ring that runs clockwise over the 15 seconds. */
@Composable
private fun Shutter(
    phase: CapturePhase,
    enabled: Boolean,
    motion: Boolean,
    ring: Float,
    canRecord: Boolean,
    tap: () -> Unit,
    hold: () -> Unit,
    release: (held: Boolean) -> Unit,
    cancel: () -> Unit
) {
    val recording = phase == CapturePhase.Starting || phase == CapturePhase.Recording
    val onTap by rememberUpdatedState(tap)
    val onHold by rememberUpdatedState(hold)
    val onRelease by rememberUpdatedState(release)
    val onCancel by rememberUpdatedState(cancel)
    // A press from a screen reader or keyboard: there is no finger to lift, so a press while recording stops the clip.
    fun press() { if (recording) onRelease(false) else onTap() }
    Box(
        Modifier.size(88.dp)
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    var held = false
                    var ended = false
                    try {
                        // Null: the finger was still down when the system's long-press time ran out.
                        val lifted = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) { waitForUpOrCancellation() != null }
                        if (lifted != null) { if (lifted) onTap() }
                        else {
                            held = true
                            onHold()
                            // Sliding off the button does not stop the clip: only lifting does.
                            while (!ended) {
                                val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                                // A gesture the system takes away arrives as a lift that is already spoken for.
                                val taken = change.isConsumed
                                change.consume()
                                if (!change.pressed) { ended = true; if (taken) onCancel() else onRelease(true) }
                            }
                        }
                    } finally {
                        if (held && !ended) onCancel()
                    }
                }
            }
            .onKeyEvent {
                val pressed = it.key == Key.Enter || it.key == Key.NumPadEnter || it.key == Key.DirectionCenter
                if (pressed && it.type == KeyEventType.KeyUp) press()
                pressed
            }
            .focusable()
            .testTag("flare-shutter")
            .semantics {
                role = Role.Button
                // Said once, as recording starts: the ring shows the length and nothing counts the seconds aloud.
                if (recording) stateDescription = "Recording, ${FlareRules.CLIP_MAX_SECONDS} seconds at most"
                contentDescription = if (recording) "Stop the clip" else if (canRecord) "Take a photo, or hold to record a clip" else "Take a photo"
                if (!enabled) disabled()
                onClick(if (recording) "Stop the clip" else "Take a photo") { press(); true }
                customActions = buildList {
                    if (!recording) add(CustomAccessibilityAction("Take a photo") { onTap(); true })
                    if (!recording && canRecord) add(CustomAccessibilityAction("Start a clip") { onHold(); true })
                    if (recording) add(CustomAccessibilityAction("Stop the clip") { onRelease(false); true })
                }
            },
        contentAlignment = Alignment.Center
    ) {
        Canvas(Modifier.fillMaxSize().testTag("flare-ring").semantics { progressBarRangeInfo = ProgressBarRangeInfo(ring, 0f..1f) }) {
            val width = 6.dp.toPx()
            val inset = width / 2
            val area = Size(size.width - width, size.height - width)
            drawArc(Color.White.copy(alpha = 0.35f), 0f, 360f, false, Offset(inset, inset), area, style = Stroke(width))
            if (recording) drawArc(Lime, -90f, 360f * ring, false, Offset(inset, inset), area, style = Stroke(width))
        }
        val centre = if (recording && motion) 52.dp else 68.dp
        Box(Modifier.size(centre).clip(CircleShape).background(if (recording) Coral else if (!enabled) Color.White.copy(alpha = 0.4f) else Lime))
    }
}

/** The camera has not been allowed: say so, and offer the one thing that will help. */
@Composable
private fun NoCamera(permissions: FlareCapturePermissions) {
    Column(Modifier.fillMaxSize().padding(32.dp).testTag("flare-no-camera"), Arrangement.Center, Alignment.CenterHorizontally) {
        Box(Modifier.size(88.dp).background(Color.White.copy(alpha = 0.1f), CircleShape), contentAlignment = Alignment.Center) {
            Icon(Icons.Outlined.PhotoCamera, null, tint = Lime, modifier = Modifier.size(40.dp))
        }
        Text(
            "Yap needs the camera", color = Color.White, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center,
            modifier = Modifier.padding(top = 20.dp, bottom = 8.dp).semantics { heading() }
        )
        Text(
            if (permissions.cameraNeedsSettings) "Allow it in Yap's settings to take a flare." else "Allow it to take a flare.",
            color = Color.White.copy(alpha = 0.8f), style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center
        )
        Button(
            onClick = { if (permissions.cameraNeedsSettings) permissions.openSettings() else permissions.requestCamera() },
            colors = ButtonDefaults.buttonColors(containerColor = Lime, contentColor = Ink), shape = YapShapes.Medium,
            modifier = Modifier.padding(top = 24.dp).heightIn(min = 52.dp).testTag("flare-allow-camera")
        ) { Text(if (permissions.cameraNeedsSettings) "Open settings" else "Allow camera") }
    }
}
