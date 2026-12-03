package org.yapmessenger.app

import androidx.compose.ui.semantics.Role
import androidx.compose.ui.draw.clip
import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.MediaPlayer
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import android.media.MediaRecorder
import android.os.Build
import android.os.SystemClock
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Mic
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/**
 * The most a prepared file may weigh: attachments are small ones for now (262,144 encrypted bytes, which is
 * 262,080 plain bytes). Anything bigger is refused with a plain message and nothing is sent.
 */
internal const val SmallAttachmentMaxBytes = 262_080
/** A voice note is at most this long (attachments-v1). */
internal const val VoiceNoteMaxMs = 60_000L
/** The folder in the app's cache where decrypted copies are made for opening and sharing. */
internal const val SharedCacheFolder = "shared"
internal const val BigFilesMessage = "Big files are coming in a later update. For now a file can be up to about 256 KB."

/** A file name that is safe to show and to write: no path or control characters, at most 100 characters. */
internal fun safeFileName(name: String): String {
    val cleaned = name.filter { it >= ' ' && it != '\u007f' && it !in "/\\:*?\"<>|" }.trim().trim('.').take(100)
    return cleaned.ifEmpty { "file" }
}

/** A type the sender claimed, or the generic one if it is not a plain `type/subtype`. */
internal fun safeMime(mime: String): String =
    if (Regex("^[A-Za-z0-9][A-Za-z0-9.+-]*/[A-Za-z0-9][A-Za-z0-9.+-]*$").matches(mime)) mime else "*/*"

/** What went wrong when the endpoint refused to send an attachment, in words for the person. */
internal fun attachmentFailure(message: String): String = when {
    message.contains("storage is full") -> "Not sent: your attachment storage is full. Raise the limit in Settings, under Data & storage, or clear some history."
    message.contains("too big") -> BigFilesMessage
    message.contains("limit") || message.contains("full") -> "Not sent: too many messages are waiting. Try again when some have been delivered."
    else -> "The attachment could not be sent: ${message.take(120)}"
}

/** "0:07" for 7,000 milliseconds. */
internal fun formatDuration(ms: Long): String {
    val total = (ms + 500) / 1000
    return "${total / 60}:${(total % 60).toString().padStart(2, '0')}"
}

/** "12 KB", "3.4 MB", "5 GB". */
internal fun formatBytes(bytes: Long): String = when {
    bytes < 1024 -> "$bytes B"
    bytes < 1024 * 1024 -> "${(bytes + 1023) / 1024} KB"
    bytes < 1024L * 1024 * 1024 -> "%.1f MB".format(java.util.Locale.ROOT, bytes / 1048576.0)
    else -> "%.1f GB".format(java.util.Locale.ROOT, bytes / 1073741824.0).replace(".0 GB", " GB")
}

// ---------------------------------------------------------------- what the chat screens can do

/** What a chat can do with attachments. Null (no provider) means this chat has none, as in the design preview. */
internal class AttachmentActions(
    val pickFile: () -> Unit,
    val sendVoice: (ByteArray, Long) -> Unit,
    val export: (AttachmentRef, (File?) -> Unit) -> Unit,
    val notice: String?,
    val dismissNotice: () -> Unit,
    val setNotice: (String) -> Unit,
    /** Sends bytes as a file attachment (a GIF from the keyboard or gallery). */
    val sendFile: (name: String, mime: String, bytes: ByteArray) -> Unit = { _, _, _ -> }
)
internal val LocalAttachmentActions = staticCompositionLocalOf<AttachmentActions?> { null }

@Composable
internal fun rememberAttachmentActions(model: SecureModel, target: String?, inGroup: Boolean): AttachmentActions? {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null && target != null) scope.launch {
            val picked = withContext(Dispatchers.IO) { readPickedFile(context, uri) }
            when {
                picked == null -> model.attachmentNotice = "That file could not be read."
                picked.tooBig -> model.attachmentNotice = BigFilesMessage
                else -> model.sendFile(target, picked.name, picked.mime, picked.bytes, inGroup)
            }
        }
    }
    // The plaintext copies made for opening a file are removed when the chat is left.
    DisposableEffect(target) { onDispose { model.clearSharedCache() } }
    if (target == null) return null
    return AttachmentActions(
        pickFile = { picker.launch(arrayOf("*/*")) },
        sendVoice = { bytes, ms -> model.sendVoice(target, bytes, ms, inGroup) },
        export = { att, done -> model.exportAttachment(att.id, att.name, done) },
        notice = model.attachmentNotice,
        dismissNotice = { model.attachmentNotice = null },
        setNotice = { model.attachmentNotice = it },
        sendFile = { name, mime, bytes -> model.sendFile(target, name, mime, bytes, inGroup) }
    )
}

internal class PickedFile(val name: String, val mime: String, val bytes: ByteArray, val tooBig: Boolean)

/** Reads a file the person chose, refusing (without reading it all) anything over the small-attachment limit. */
internal fun readPickedFile(context: Context, uri: android.net.Uri): PickedFile? = try {
    val resolver = context.contentResolver
    var name = "file"; var size = -1L
    resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
        if (c.moveToFirst()) {
            c.getColumnIndex(OpenableColumns.DISPLAY_NAME).takeIf { it >= 0 }?.let { name = c.getString(it) ?: name }
            c.getColumnIndex(OpenableColumns.SIZE).takeIf { it >= 0 && !c.isNull(it) }?.let { size = c.getLong(it) }
        }
    }
    val mime = safeMime(resolver.getType(uri).orEmpty())
    if (size > SmallAttachmentMaxBytes) PickedFile(safeFileName(name), mime, ByteArray(0), true)
    else {
        val bytes = resolver.openInputStream(uri)?.use { it.readNBytesCompat(SmallAttachmentMaxBytes + 1) }
        when {
            bytes == null -> null
            bytes.size > SmallAttachmentMaxBytes -> PickedFile(safeFileName(name), mime, ByteArray(0), true)
            else -> PickedFile(safeFileName(name), mime, bytes, false)
        }
    }
} catch (_: Exception) { null }

private fun java.io.InputStream.readNBytesCompat(limit: Int): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(16 * 1024)
    while (out.size() < limit) {
        val n = read(buffer, 0, minOf(buffer.size, limit - out.size()))
        if (n < 0) break
        out.write(buffer, 0, n)
    }
    return out.toByteArray()
}

// ---------------------------------------------------------------- recording

internal class VoiceClip(val file: File, val lengthMs: Long)

/** Records a voice note as mono AAC at 24 kbit/s (about 180 KB for 60 seconds, inside the small-attachment limit). */
internal class VoiceRecorder(private val context: Context) {
    private var recorder: MediaRecorder? = null
    private var file: File? = null
    private var startedAt = 0L
    val recording get() = recorder != null
    val elapsedMs get() = if (recorder == null) 0L else SystemClock.elapsedRealtime() - startedAt

    fun start(onLimit: () -> Unit): Boolean {
        if (recorder != null) return true
        val target = File(context.cacheDir, "voice-${System.currentTimeMillis()}.m4a")
        val r = if (Build.VERSION.SDK_INT >= 31) MediaRecorder(context) else @Suppress("DEPRECATION") MediaRecorder()
        return try {
            r.setAudioSource(MediaRecorder.AudioSource.MIC)
            r.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            r.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            r.setAudioChannels(1)
            r.setAudioSamplingRate(16_000)
            r.setAudioEncodingBitRate(24_000)
            r.setMaxDuration(VoiceNoteMaxMs.toInt())
            r.setOnInfoListener { _, what, _ -> if (what == MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED) onLimit() }
            r.setOutputFile(target.absolutePath)
            r.prepare(); r.start()
            recorder = r; file = target; startedAt = SystemClock.elapsedRealtime(); true
        } catch (_: Exception) {
            try { r.release() } catch (_: Exception) {}
            target.delete(); false
        }
    }

    /** Stops and returns the note, or null if it was too short to be one. */
    fun stop(): VoiceClip? {
        val r = recorder ?: return null
        val out = file; val length = minOf(elapsedMs, VoiceNoteMaxMs)
        recorder = null; file = null
        val ok = try { r.stop(); true } catch (_: RuntimeException) { false }
        try { r.release() } catch (_: Exception) {}
        if (!ok || out == null || length < 1_000 || out.length() > SmallAttachmentMaxBytes) { out?.delete(); return null }
        return VoiceClip(out, length)
    }
    fun cancel() { stop()?.file?.delete() }
}

/** The state of the voice note being made: nothing, recording, or recorded and waiting for the person to send it. */
internal class VoiceState(val recorder: VoiceRecorder) {
    var recording by mutableStateOf(false)
    var elapsed by mutableLongStateOf(0L)
    var clip by mutableStateOf<VoiceClip?>(null)
    var hint by mutableStateOf<String?>(null)
    /** True while the finger is slid far enough left that letting go cancels the recording. */
    var willCancel by mutableStateOf(false)
    fun begin(): Boolean {
        clip?.file?.delete(); clip = null; hint = null
        val ok = recorder.start { finish() }
        if (ok) { recording = true; elapsed = 0 } else hint = "The microphone could not be started."
        return ok
    }
    fun finish() {
        if (!recording) return
        recording = false
        val result = recorder.stop()
        if (result == null) hint = "That was too short. Hold the microphone button while you speak, then let go to send." else clip = result
    }
    fun discard() { clip?.file?.delete(); clip = null; hint = null }
}

@Composable
internal fun rememberVoiceState(): VoiceState {
    val context = LocalContext.current
    val state = remember { VoiceState(VoiceRecorder(context.applicationContext)) }
    DisposableEffect(state) { onDispose { state.recorder.cancel(); state.discard() } }
    LaunchedEffect(state.recording) { while (state.recording) { state.elapsed = state.recorder.elapsedMs; delay(200) } }
    return state
}

/** Sends the finished voice note through the existing attachment path, then clears it. */
internal fun sendVoiceClip(state: VoiceState, actions: AttachmentActions) {
    val clip = state.clip ?: return
    val bytes = try { clip.file.readBytes() } catch (_: Exception) { null }
    if (bytes != null) actions.sendVoice(bytes, clip.lengthMs) else actions.setNotice("The voice note could not be read.")
    state.discard()
}

/**
 * The round microphone button that takes the send button's place while the message box is empty. Hold to record and let go
 * to send; slide left before letting go to cancel. Assistive tools that cannot hold can double-tap to start and again to stop,
 * and the note then waits above the box to be reviewed and sent.
 */
@Composable
internal fun VoiceHoldButton(state: VoiceState, enabled: Boolean) {
    val actions = LocalAttachmentActions.current ?: return
    val context = LocalContext.current
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        state.hint = if (granted) "Microphone allowed. Hold the microphone button to record." else "Yap needs the microphone permission to record a voice note."
    }
    fun allowed() = context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
    val colour = when {
        !enabled -> YapSheetPalette.SheetSurface
        state.recording && state.willCancel -> YapSheetPalette.SheetMuted
        state.recording -> Coral
        else -> Lime
    }
    Box(
        Modifier.size(48.dp)
            .background(colour, CircleShape)
            .semantics {
                contentDescription = "Hold to record a voice note"
                onClick("Start or stop recording") {
                    if (enabled) { if (state.recording) state.finish() else if (allowed()) state.begin() else permission.launch(Manifest.permission.RECORD_AUDIO) }
                    true
                }
            }
            .pointerInput(enabled) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    if (!enabled) return@awaitEachGesture
                    if (!allowed()) { permission.launch(Manifest.permission.RECORD_AUDIO); return@awaitEachGesture }
                    if (!state.begin()) return@awaitEachGesture
                    val cancelDistance = 96.dp.toPx()
                    do {
                        val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        state.willCancel = change.position.x - down.position.x < -cancelDistance
                        change.consume()
                    } while (change.pressed)
                    val cancelled = state.willCancel
                    state.willCancel = false
                    state.finish()
                    if (cancelled) state.discard() else sendVoiceClip(state, actions)
                }
            },
        contentAlignment = Alignment.Center
    ) {
        Icon(Icons.Outlined.Mic, null, tint = if (enabled) Ink else YapSheetPalette.SheetMuted)
    }
}

/** Above the composer: the recording in progress, the finished note to review, or a hint. */
@Composable
internal fun VoiceStrip(state: VoiceState, enabled: Boolean) {
    val actions = LocalAttachmentActions.current ?: return
    val clip = state.clip
    when {
        state.recording -> Row(
            Modifier.fillMaxWidth().padding(bottom = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically
        ) {
            Box(Modifier.size(10.dp).background(if (state.willCancel) YapSheetPalette.SheetMuted else Coral, CircleShape))
            Spacer(Modifier.width(10.dp))
            Text(
                if (state.willCancel) "Let go to cancel" else "Recording ${formatDuration(state.elapsed)} of 1:00 · let go to send · slide left to cancel",
                color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.labelLarge
            )
        }
        clip != null -> {
            val player = rememberVoicePlayer()
            Row(
                Modifier.fillMaxWidth().padding(bottom = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                PlayButton(player.playing, "voice note") { player.toggle(clip.file) }
                Text("Voice note ${formatDuration(clip.lengthMs)}", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
                IconButton(onClick = { player.stop(); state.discard() }) { Icon(Icons.Outlined.Delete, "Discard the voice note", tint = YapSheetPalette.SheetMuted) }
                Button(
                    onClick = { player.stop(); sendVoiceClip(state, actions) },
                    enabled = enabled,
                    colors = ButtonDefaults.buttonColors(containerColor = Lime, contentColor = Ink)
                ) { Text("Send") }
            }
        }
        state.hint != null -> Text(state.hint.orEmpty(), color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(bottom = 8.dp))
    }
}

/** A line above the composer saying why the last attachment was not sent. */
@Composable
internal fun AttachmentNotice() {
    val actions = LocalAttachmentActions.current ?: return
    val notice = actions.notice ?: return
    Row(Modifier.fillMaxWidth().padding(horizontal = 18.dp).padding(top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(notice, color = YapSheetPalette.SheetDanger, style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
        TextButton(onClick = actions.dismissNotice) { Text("OK", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold) }
    }
}

// ---------------------------------------------------------------- playing

internal class VoicePlayer {
    var playing by mutableStateOf(false)
    var positionMs by mutableLongStateOf(0L)
    /** True once a note is loaded, so the position can be dragged. */
    var loaded by mutableStateOf(false)
    /** Playback speed: 1, 1.5 or 2 times. */
    var speed by mutableFloatStateOf(1f)
    private var player: MediaPlayer? = null
    private var source: File? = null
    fun toggle(file: File) {
        val current = player
        if (current != null && source == file) {
            if (playing) { current.pause(); playing = false } else { VoiceFocus.take(this); current.start(); playing = true; applySpeed(current) }
            return
        }
        stop()
        try {
            val p = MediaPlayer()
            p.setDataSource(file.absolutePath)
            p.setOnCompletionListener { playing = false; positionMs = 0; p.seekTo(0) }
            p.prepare()
            VoiceFocus.take(this)
            p.start(); player = p; source = file; playing = true; loaded = true
            applySpeed(p)
        } catch (_: Exception) { stop() }
    }
    private fun applySpeed(p: MediaPlayer) {
        // Changing the speed of a paused player can start it on some phones, so it is applied only while playing.
        if (playing) try { p.playbackParams = p.playbackParams.setSpeed(speed) } catch (_: Exception) {}
    }
    fun cycleSpeed() {
        speed = when (speed) { 1f -> 1.5f; 1.5f -> 2f; else -> 1f }
        player?.let(::applySpeed)
    }
    fun seekTo(ms: Long) {
        try { player?.seekTo(ms.toInt()); positionMs = ms } catch (_: Exception) {}
    }
    fun poll() { positionMs = try { player?.currentPosition?.toLong() ?: 0L } catch (_: Exception) { 0L } }
    fun stop() {
        playing = false; positionMs = 0; loaded = false
        try { player?.release() } catch (_: Exception) {}
        player = null; source = null
    }
    fun pause() { if (playing) { try { player?.pause() } catch (_: Exception) {}; playing = false } }
}

/** Only one voice note plays at a time. */
private object VoiceFocus {
    private var holder: VoicePlayer? = null
    fun take(next: VoicePlayer) { if (holder !== next) holder?.pause(); holder = next }
}

@Composable
internal fun rememberVoicePlayer(): VoicePlayer {
    val player = remember { VoicePlayer() }
    DisposableEffect(player) { onDispose { player.stop() } }
    LaunchedEffect(player.playing) { while (player.playing) { player.poll(); delay(200) } }
    return player
}

@Composable
private fun PlayButton(playing: Boolean, what: String, onClick: () -> Unit) {
    FilledIconButton(
        onClick = onClick,
        modifier = Modifier.size(44.dp),
        colors = IconButtonDefaults.filledIconButtonColors(containerColor = Ink, contentColor = Lime)
    ) {
        Icon(if (playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, if (playing) "Pause $what" else "Play $what")
    }
}

// ---------------------------------------------------------------- in the chat bubble

/** The inside of a bubble for a voice note or a file. [from] is who sent it, for the warning before a file is opened. */
@Composable
internal fun AttachmentBubbleContent(attachment: AttachmentRef, mine: Boolean, from: String?) {
    if (attachment.kind == 2) VoiceNoteContent(attachment, mine) else FileContent(attachment, mine, from)
}

@Composable
private fun statusLine(attachment: AttachmentRef): String? = when {
    attachment.ready -> null
    attachment.noSpace -> "Not saved · attachment storage is full"
    attachment.state == 0 -> "Not available on this phone"
    else -> "Receiving · ${if (attachment.encryptedSize > 0) attachment.received * 100 / attachment.encryptedSize else 0}%"
}

@Composable
private fun VoiceNoteContent(attachment: AttachmentRef, mine: Boolean) {
    val actions = LocalAttachmentActions.current
    val player = rememberVoicePlayer()
    var file by remember(attachment.id) { mutableStateOf<File?>(null) }
    var failed by remember(attachment.id) { mutableStateOf(false) }
    var wave by remember(attachment.id) { mutableStateOf(VoiceWaveforms.cached(attachment.id)) }
    val status = statusLine(attachment)
    val subColor = if (mine) Ink.copy(alpha = 0.72f) else YapSheetPalette.SheetMuted
    val accentColor = if (mine) Ink else YapSheetPalette.SheetInk
    val unplayed = if (mine) Ink.copy(alpha = 0.42f) else YapSheetPalette.SheetMuted.copy(alpha = 0.75f)
    val total = attachment.voiceMs
    // The bars come from the recording, so a ready note is read once on this phone (see VoiceWaveforms).
    LaunchedEffect(attachment.id, attachment.ready) {
        if (attachment.ready && actions != null && file == null && wave == null) actions.export(attachment) { made -> if (made != null) file = made }
    }
    LaunchedEffect(file) { val f = file; if (f != null && wave == null) wave = VoiceWaveforms.load(attachment.id, f) }
    fun start(then: (() -> Unit)? = null) {
        val ready = file
        if (ready != null) { player.toggle(ready); then?.invoke() }
        else actions?.export(attachment) { made -> if (made != null) { file = made; player.toggle(made); then?.invoke() } else failed = true }
    }
    var dragging by remember { mutableStateOf<Float?>(null) }
    val played = dragging ?: if (total > 0) (player.positionMs.toFloat() / total).coerceIn(0f, 1f) else 0f
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        modifier = Modifier.widthIn(min = 260.dp).semantics(mergeDescendants = false) { contentDescription = "Voice note, ${formatDuration(total)}" }
    ) {
        if (attachment.ready) IconButton(onClick = { start() }, enabled = actions != null, modifier = Modifier.size(40.dp)) {
            Icon(if (player.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, if (player.playing) "Pause voice note" else "Play voice note", tint = accentColor, modifier = Modifier.size(28.dp))
        }
        if (status != null) {
            Text(status, color = subColor, style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
            return@Row
        }
        Text(formatDuration(if (dragging != null) (played * total).toLong() else player.positionMs), color = accentColor, style = MaterialTheme.typography.labelMedium)
        val levels = wave
        androidx.compose.foundation.Canvas(
            Modifier.weight(1f).height(34.dp)
                .semantics { contentDescription = if (failed) "Could not be played" else "Voice note position. Tap or drag to move." }
                .pointerInput(total, file) {
                    detectTapGestures { at ->
                        val to = (at.x / size.width).coerceIn(0f, 1f)
                        if (player.loaded) player.seekTo((to * total).toLong()) else start { player.seekTo((to * total).toLong()) }
                    }
                }
                .pointerInput(total, file) {
                    detectHorizontalDragGestures(
                        onDragStart = { at -> dragging = (at.x / size.width).coerceIn(0f, 1f) },
                        onDragEnd = { dragging?.let { to -> if (player.loaded) player.seekTo((to * total).toLong()) else start { player.seekTo((to * total).toLong()) } }; dragging = null },
                        onDragCancel = { dragging = null }
                    ) { change, _ -> dragging = (change.position.x / size.width).coerceIn(0f, 1f) }
                }
        ) {
            // Bars keep a fixed width, so a narrow bubble shows fewer of them rather than hairlines.
            val gap = 2.dp.toPx()
            val barWidth = 3.dp.toPx()
            val bars = ((size.width + gap) / (barWidth + gap)).toInt().coerceAtLeast(1)
            val minHeight = 3.dp.toPx()
            for (i in 0 until bars) {
                // Until the recording has been read, every bar is the same low height rather than an invented shape.
                val level = levels?.let { l -> l.getOrNull(i * l.size / bars) } ?: 0f
                val h = (minHeight + level * (size.height - minHeight)).coerceAtMost(size.height)
                val x = i * (barWidth + gap)
                drawRoundRect(
                    color = if ((i + 0.5f) / bars <= played) accentColor else unplayed,
                    topLeft = androidx.compose.ui.geometry.Offset(x, (size.height - h) / 2),
                    size = androidx.compose.ui.geometry.Size(barWidth, h),
                    cornerRadius = androidx.compose.ui.geometry.CornerRadius(barWidth / 2, barWidth / 2)
                )
            }
        }
        Text(if (failed) "Error" else formatDuration(total), color = subColor, style = MaterialTheme.typography.labelMedium)
        // Speed shows once the note is playing (and stays while it is paused part-way), as a small quiet pill.
        val fast = player.speed != 1f
        if (player.playing || (player.loaded && player.positionMs > 0)) Box(
            Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button, onClickLabel = "Change playback speed", onClick = player::cycleSpeed)
                .semantics { contentDescription = "Playback speed ${if (player.speed == 1f) "1" else player.speed.toString().removeSuffix(".0")} times" },
            contentAlignment = Alignment.Center
        ) {
            Text(
                if (player.speed == 1f) "1×" else if (player.speed == 1.5f) "1.5×" else "2×",
                color = if (fast) (if (mine) Lime else Ink) else accentColor,
                style = MaterialTheme.typography.labelSmall,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.clip(RoundedCornerShape(50))
                    .background(if (fast) accentColor else unplayed.copy(alpha = 0.35f))
                    .padding(horizontal = 7.dp, vertical = 3.dp)
            )
        }
    }
}

@Composable
private fun FileContent(attachment: AttachmentRef, mine: Boolean, from: String?) {
    val actions = LocalAttachmentActions.current
    val context = LocalContext.current
    var asking by remember(attachment.id) { mutableStateOf(false) }
    val status = statusLine(attachment)
    val name = safeFileName(attachment.name.ifEmpty { "file" })
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.then(if (attachment.ready && actions != null) Modifier.clickable(onClickLabel = "Open or share this file") { asking = true } else Modifier)
    ) {
        Box(Modifier.size(40.dp).background(Blue, RoundedCornerShape(12.dp)), contentAlignment = Alignment.Center) {
            Icon(Icons.Outlined.Description, null, tint = White, modifier = Modifier.size(22.dp))
        }
        Spacer(Modifier.width(12.dp))
        Column {
            Text(name, color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
            Text(status ?: formatBytes(attachment.size), color = YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium)
        }
    }
    if (asking && actions != null) AlertDialog(
        onDismissRequest = { asking = false },
        containerColor = YapSheetPalette.SheetWhite,
        titleContentColor = YapSheetPalette.SheetInk,
        textContentColor = YapSheetPalette.SheetMuted,
        title = { Text(name) },
        text = {
            Text(
                if (mine) "${formatBytes(attachment.size)}. Choose which app opens it or receives it."
                else "${formatBytes(attachment.size)}, from ${from ?: "a contact"}. Yap never opens files itself and cannot check what is inside this one. " +
                    "Only open it if you trust the sender, and choose the app yourself."
            )
        },
        confirmButton = {
            TextButton(onClick = { asking = false; shareExported(context, actions, attachment, view = true) }) {
                Text("Open with…", color = YapSheetPalette.PillActiveText, fontWeight = FontWeight.SemiBold)
            }
        },
        dismissButton = {
            Row {
                TextButton(onClick = { asking = false; shareExported(context, actions, attachment, view = false) }) {
                    Text("Share…", color = YapSheetPalette.PillActiveText)
                }
                TextButton(onClick = { asking = false }) { Text("Cancel", color = YapSheetPalette.SheetMuted) }
            }
        }
    )
}

/** Makes the decrypted copy, then offers it through the file provider to whichever app the person picks. */
private fun shareExported(context: Context, actions: AttachmentActions, attachment: AttachmentRef, view: Boolean) {
    actions.export(attachment) { file ->
        if (file == null) { actions.setNotice("That file could not be opened."); return@export }
        val uri = FileProvider.getUriForFile(context, context.packageName + ".fileprovider", file)
        val mime = safeMime(attachment.mime)
        val intent = (if (view) Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime) else Intent(Intent.ACTION_SEND).setType(mime).putExtra(Intent.EXTRA_STREAM, uri))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        intent.clipData = ClipData.newRawUri(file.name, uri)
        try { context.startActivity(Intent.createChooser(intent, if (view) "Open with" else "Share with").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        catch (_: ActivityNotFoundException) { actions.setNotice("No app on this phone can open this file.") }
    }
}

// ---------------------------------------------------------------- storage setting

/** The choices for the attachment storage limit, in bytes. The starting value is 5 GB. */
internal val AttachmentLimitChoices = listOf(1L, 2L, 5L, 10L, 20L).map { it * 1024 * 1024 * 1024 }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AttachmentStorageSection(limit: Long, used: Long, refused: Int, setLimit: (Long) -> Unit, enabled: Boolean = true) {
    val full = limit > 0 && used + 262_144 > limit
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("Attachment storage", color = YapSheetPalette.SheetInk, style = MaterialTheme.typography.titleMedium)
        Text(
            if (limit > 0) "${formatBytes(used)} used of ${formatBytes(limit)}" else "Reading…",
            color = YapSheetPalette.SheetMuted,
            style = MaterialTheme.typography.bodyMedium
        )
        if (limit > 0) LinearProgressIndicator(
            progress = { (used.toFloat() / limit).coerceIn(0f, 1f) },
            modifier = Modifier.fillMaxWidth(),
            color = if (full) YapSheetPalette.SheetDanger else Lime,
            trackColor = YapSheetPalette.SheetSurface
        )
        FlowRowCompat {
            AttachmentLimitChoices.forEach { choice ->
                val selected = choice == limit
                FilterChip(
                    selected = selected,
                    onClick = { setLimit(choice) },
                    enabled = enabled,
                    label = { Text(formatBytes(choice)) },
                    colors = FilterChipDefaults.filterChipColors(
                        containerColor = YapSheetPalette.SheetSurface,
                        labelColor = YapSheetPalette.SheetInk,
                        selectedContainerColor = YapSheetPalette.PillActiveBg,
                        selectedLabelColor = YapSheetPalette.PillActiveText
                    ),
                    modifier = Modifier.semantics { contentDescription = "Limit ${formatBytes(choice)}" }
                )
            }
        }
        if (full) Text(
            "The limit is reached. Photos, files and voice notes cannot be sent, and ones you receive are shown as not saved, until you raise the limit or clear history.",
            color = YapSheetPalette.SheetDanger,
            style = MaterialTheme.typography.bodyMedium
        )
        if (refused > 0) Text(
            "$refused incoming ${if (refused == 1) "attachment was" else "attachments were"} not saved because the limit was reached. The sender is not told.",
            color = YapSheetPalette.SheetDanger,
            style = MaterialTheme.typography.bodyMedium
        )
        Text(
            "Photos, files and voice notes are kept encrypted on this phone. For now each one can be up to about 256 KB. Clearing history deletes their files.",
            color = YapSheetPalette.SheetMuted,
            style = MaterialTheme.typography.bodyMedium
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FlowRowCompat(content: @Composable () -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) { content() }
}
