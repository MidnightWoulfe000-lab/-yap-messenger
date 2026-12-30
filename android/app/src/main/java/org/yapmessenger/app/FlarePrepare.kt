package org.yapmessenger.app

import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.compose.ui.platform.LocalLifecycleOwner
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.concurrent.CancellationException

/*
 * Between the camera and posting. The camera hands over an original (a full still, or a high-quality master clip) that must never be
 * sent: it is too big, and a still carries the camera's details. When the person taps Post, the finished file is made from it here, with
 * the caption drawn on, and only that finished file is read for sending. Both are deleted when the draft goes away.
 */
internal object FlareOutgoing {
    const val NO_SPACE = "Your phone is out of space. Free some up, then tap Post again."
    const val PHOTO_FAILED = "That photo couldn't be made ready. Tap Post to try again."
    const val CLIP_FAILED = "That clip couldn't be made ready. Tap Post to try again."
    const val PHOTO_TOO_BIG = "That photo has too much detail to fit a flare. Take another one."
    const val CLIP_TOO_BIG = "That clip wouldn't fit a flare. Take a shorter one, or a photo."

    /** The finished file for a draft. It exists only after a successful [make]. */
    fun file(draft: FlareDraft) = File(draft.file.parentFile, "out-" + draft.file.name)

    /** Removes the original and the finished file. */
    fun discard(draft: FlareDraft) { draft.file.delete(); file(draft).delete() }

    /**
     * Makes the finished file and returns null, or returns the reason in plain words, leaving no partial file. The original is kept
     * either way, so that the person can try again. Blocking: not for the main thread.
     */
    fun make(
        draft: FlareDraft, caption: String, position: Float, codecs: List<ClipVideo>,
        cancelled: () -> Boolean = { false }, progress: (Float) -> Unit = {}
    ): String? {
        val out = file(draft)
        out.delete()
        val clip = draft.kind == FlareKind.Clip
        // The finished file is small; this leaves room for it and for the phone's own bookkeeping.
        if ((out.parentFile?.usableSpace ?: 0L) < 2_000_000L) return NO_SPACE
        // A temporary name, so that a half-written file is never mistaken for a finished one.
        val temporary = File(out.parentFile, "part-${System.nanoTime()}")
        try {
            if (clip) FlareClipEncoder.encode(draft.file, temporary, caption, position, codecs, cancelled = cancelled, progress = progress)
            else {
                val original = FlareImage.upright(draft.file.readBytes()) ?: return PHOTO_FAILED
                temporary.writeBytes(FlareImage.photo(original, caption, position) ?: return PHOTO_TOO_BIG)
            }
            if (cancelled()) throw CancellationException("The person cancelled")
            return if (temporary.renameTo(out)) null else if (clip) CLIP_FAILED else PHOTO_FAILED
        } catch (e: CancellationException) {
            throw e
        } catch (e: FlareClipException) {
            return when (e.reason) { FlareClipException.Reason.TooBig -> CLIP_TOO_BIG; FlareClipException.Reason.NoSpace -> NO_SPACE; FlareClipException.Reason.Failed -> CLIP_FAILED }
        } catch (e: Exception) {
            return if (FlareClipEncoder.outOfSpace(out)) NO_SPACE else if (clip) CLIP_FAILED else PHOTO_FAILED
        } catch (e: OutOfMemoryError) {
            return if (clip) CLIP_FAILED else PHOTO_FAILED
        } finally {
            temporary.delete()
        }
    }

    /** The encoders to try, best first: the phone's hardware HEVC or H.264 as the camera chooses, with H.264 to fall back on. */
    fun codecs(): List<ClipVideo> = listOfNotNull(FlareEncoders.choose(), ClipVideo.Avc).distinct()

    /** What the post screen shows: the photo as it will be encoded, or the clip's first frame, both upright. */
    fun preview(draft: FlareDraft): Bitmap? = runCatching {
        if (draft.kind == FlareKind.Photo) FlareImage.upright(draft.file.readBytes())?.let { FlareImage.flatten(it) }
        else {
            val retriever = MediaMetadataRetriever()
            try { retriever.setDataSource(draft.file.absolutePath); retriever.getFrameAtTime(0) } finally { retriever.release() }
        }
    }.getOrNull()
}

/** The post screen's state while the finished file is made. */
internal class FlarePrepare(private val scope: CoroutineScope, private val draft: FlareDraft, private val codecs: () -> List<ClipVideo>) {
    var busy by mutableStateOf(false); private set
    var progress by mutableFloatStateOf(0f); private set
    var error by mutableStateOf(""); private set
    private var job: Job? = null

    /** Makes the finished file, then calls [post]. A second tap while working does nothing. */
    fun run(caption: String, position: Float, post: () -> Unit) {
        if (busy) return
        error = ""
        // Too old to post: nothing is encoded, and posting gives the usual answer.
        if (!FlareRules.captureFresh(draft.capturedAtElapsed, SystemClock.elapsedRealtime())) { post(); return }
        busy = true; progress = 0f
        job = scope.launch {
            val problem = withContext(Dispatchers.Default) {
                FlareOutgoing.make(draft, caption, position, codecs(), { !isActive }) { progress = it }.also { ensureActive() }
            }
            busy = false
            if (problem == null) post() else error = problem
        }
    }

    fun cancel(reason: String = "") {
        if (!busy) return
        job?.cancel(); job = null
        busy = false
        error = reason
    }
}

/**
 * The post screen's hold on a draft: it shows progress with a way to cancel while the finished file is made, stops if Yap is left, and
 * deletes the draft's files when the screen goes, however that happens.
 */
@Composable
internal fun rememberFlarePrepare(draft: FlareDraft, codecs: () -> List<ClipVideo> = FlareOutgoing::codecs): FlarePrepare {
    val scope = rememberCoroutineScope()
    val state = remember(draft) { FlarePrepare(scope, draft, codecs) }
    DisposableEffect(draft) { onDispose { state.cancel(); FlareOutgoing.discard(draft) } }
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner, state) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP) state.cancel("Stopped because you left Yap. Tap Post to try again.")
        }
        owner.lifecycle.addObserver(observer)
        onDispose { owner.lifecycle.removeObserver(observer) }
    }
    FlarePrepareDialog(state, draft.kind)
    return state
}

@Composable
private fun FlarePrepareDialog(state: FlarePrepare, kind: FlareKind) {
    if (!state.busy) return
    // The keyboard is put away, so that the progress and Cancel are in view.
    val focus = LocalFocusManager.current
    DisposableEffect(Unit) { focus.clearFocus(); onDispose {} }
    AlertDialog(
        onDismissRequest = { state.cancel() },
        properties = DialogProperties(dismissOnClickOutside = false),
        modifier = Modifier.testTag("flare-preparing"),
        title = { Text(if (kind == FlareKind.Clip) "Getting your clip ready" else "Getting your photo ready") },
        text = {
            Column {
                Text("It hasn't been posted yet.")
                Spacer(Modifier.height(12.dp))
                if (kind == FlareKind.Clip) LinearProgressIndicator(progress = { state.progress }, modifier = Modifier.fillMaxWidth())
                else LinearProgressIndicator(Modifier.fillMaxWidth())
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = { state.cancel() }, Modifier.heightIn(min = 48.dp).testTag("flare-preparing-cancel")) { Text("Cancel") } }
    )
}

/** The draft's preview picture, loaded off the main thread. */
@Composable
internal fun rememberFlarePreview(draft: FlareDraft): Bitmap? {
    var bitmap by remember(draft) { mutableStateOf<Bitmap?>(null) }
    LaunchedEffect(draft) { bitmap = withContext(Dispatchers.IO) { FlareOutgoing.preview(draft) } }
    return bitmap
}

/** The caption field, its two buttons to move the band, and the count. The same for photos and clips. */
@Composable
internal fun FlareCaptionEditor(caption: String, onCaption: (String) -> Unit, position: Float, onPosition: (Float) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.weight(1f).clip(YapShapes.Medium).background(Color.White.copy(alpha = 0.14f)).padding(horizontal = 16.dp, vertical = 12.dp)) {
            if (caption.isEmpty()) Text("Add a caption", color = Color.White.copy(alpha = 0.65f), style = MaterialTheme.typography.bodyLarge)
            BasicTextField(
                caption, { onCaption(FlareCaptions.limit(it.replace('\n', ' '))) }, maxLines = 2,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = Color.White), cursorBrush = SolidColor(Lime),
                modifier = Modifier.fillMaxWidth().testTag("flare-caption").semantics { contentDescription = "Caption" }
            )
        }
        IconButton(onClick = { onPosition((position - 0.1f).coerceAtLeast(0f)) }, Modifier.size(48.dp).testTag("flare-caption-up")) { Icon(Icons.Default.KeyboardArrowUp, "Move the caption up", tint = Color.White) }
        IconButton(onClick = { onPosition((position + 0.1f).coerceAtMost(1f)) }, Modifier.size(48.dp).testTag("flare-caption-down")) { Icon(Icons.Default.KeyboardArrowDown, "Move the caption down", tint = Color.White) }
    }
    Text("${FlareCaptions.count(caption)} of ${FlareCaptions.MAX_CHARS}. Drag the picture to move the caption.", color = Color.White.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(vertical = 4.dp))
}
