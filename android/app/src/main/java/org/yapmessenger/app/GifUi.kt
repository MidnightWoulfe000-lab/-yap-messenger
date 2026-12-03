package org.yapmessenger.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.content.MediaType
import androidx.compose.foundation.content.ReceiveContentListener
import androidx.compose.foundation.content.TransferableContent
import androidx.compose.foundation.content.consume
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.foundation.content.hasMediaType
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/*
 * GIFs and stickers from the keyboard or the gallery (owner decision, 3 December 2026).
 * Yap has no GIF search and contacts no GIF service: the keyboard's own GIF button hands the picture over.
 * A GIF cannot be shrunk without losing its animation, so it is sent whole, as a file whose type is image/gif,
 * through the same encrypted attachment path as any other file. It must fit the same size as a photo.
 */

/** A GIF is an attachment of the file kind whose type says image/gif. */
internal val AttachmentRef.isGif get() = kind == 3 && mime.equals("image/gif", ignoreCase = true)

/** The line a chat list or a quoted reply shows for a message: "GIF" for a GIF, otherwise the message's own text. */
internal fun previewLine(message: ChatMessage): String = if (message.attachment?.isGif == true) "GIF" else message.body

internal const val GifTooBigMessage = "That GIF is too big to send. A GIF can be up to about 250 KB."
internal const val PictureNotReadMessage = "That picture could not be read."
private const val PictureReadMax = 1_048_576
private const val GifShowMax = 480

/** What a keyboard or the gallery handed over, read once. */
internal class PictureToSend(val bytes: ByteArray, val mime: String, val tooBig: Boolean) {
    val isGif get() = mime.equals("image/gif", ignoreCase = true)
}

/** Reads the picture behind [uri] (at most 1 MB). [hint] is the type the keyboard announced; the file's own header decides GIFs. */
internal fun readPicture(context: Context, uri: Uri, hint: String?): PictureToSend? = try {
    val resolver = context.contentResolver
    val bytes = resolver.openInputStream(uri)?.use { input ->
        val out = java.io.ByteArrayOutputStream()
        val buffer = ByteArray(16 * 1024)
        while (out.size() <= PictureReadMax) {
            val n = input.read(buffer, 0, minOf(buffer.size, PictureReadMax + 1 - out.size()))
            if (n < 0) break
            out.write(buffer, 0, n)
        }
        out.toByteArray()
    }
    val declared = (hint ?: resolver.getType(uri)).orEmpty()
    when {
        bytes == null || bytes.isEmpty() -> null
        looksLikeGif(bytes) -> PictureToSend(bytes, "image/gif", bytes.size > SmallPhotoMaxBytes)
        else -> PictureToSend(bytes, declared.ifEmpty { "image/*" }, bytes.size > PictureReadMax)
    }
} catch (_: Throwable) { null }

/** True for the GIF87a or GIF89a header. */
internal fun looksLikeGif(bytes: ByteArray) = bytes.size > 6 && bytes[0] == 'G'.code.toByte() && bytes[1] == 'I'.code.toByte() &&
    bytes[2] == 'F'.code.toByte() && bytes[3] == '8'.code.toByte() && (bytes[4] == '7'.code.toByte() || bytes[4] == '9'.code.toByte()) && bytes[5] == 'a'.code.toByte()

/** Makes a sticker or other still picture into a JPEG within the photo limit, upright and at most 1,600 pixels long. */
internal fun prepareStillPicture(bytes: ByteArray): ByteArray? = try {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) null else {
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / sample > 3200) sample *= 2
        val raw = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample })
        if (raw == null) null else {
            val longest = maxOf(raw.width, raw.height)
            val sized = if (longest > 1600) Bitmap.createScaledBitmap(raw, raw.width * 1600 / longest, raw.height * 1600 / longest, true) else raw
            // A sticker's see-through parts would turn black in a JPEG, so they are put on white first.
            val flat = Bitmap.createBitmap(sized.width, sized.height, Bitmap.Config.ARGB_8888).also {
                val canvas = android.graphics.Canvas(it); canvas.drawColor(android.graphics.Color.WHITE); canvas.drawBitmap(sized, 0f, 0f, null)
            }
            encodeUnderLimit(flat)
        }
    }
} catch (_: Throwable) { null }

/**
 * Sends what [readPicture] found: a GIF whole, as an attachment (so it stays animated), and anything else as a photo.
 * Says so in plain words when it is too big or cannot be read. Nothing is sent in those cases.
 */
internal suspend fun deliverPicture(picture: PictureToSend?, actions: AttachmentActions?, sendPhoto: (ByteArray) -> Unit) {
    when {
        actions == null -> {}
        picture == null -> actions.setNotice(PictureNotReadMessage)
        picture.isGif -> if (picture.tooBig) actions.setNotice(GifTooBigMessage) else actions.sendFile("animation.gif", "image/gif", picture.bytes)
        picture.tooBig -> actions.setNotice("That picture is too big to send.")
        else -> withContext(Dispatchers.Default) { prepareStillPicture(picture.bytes) }?.let(sendPhoto) ?: actions.setNotice(PictureNotReadMessage)
    }
}

/**
 * Lets the message field take a picture from the keyboard (its GIF and sticker buttons). [onPicture] is called at once, on the
 * main thread, with the picture's address and type: the keyboard's permission to read it lasts only until this returns,
 * so the caller reads the bytes straight away. Text and anything that is not a picture are left for the field.
 */
@OptIn(ExperimentalFoundationApi::class)
internal fun Modifier.keyboardPictures(onPicture: (Uri, String?) -> Unit): Modifier = contentReceiver(object : ReceiveContentListener {
    override fun onReceive(transferableContent: TransferableContent): TransferableContent? {
        if (!transferableContent.hasMediaType(MediaType.Image)) return transferableContent
        val types = transferableContent.clipMetadata.clipDescription
        var index = 0
        return transferableContent.consume { item ->
            val type = types.getMimeType(minOf(index++, types.mimeTypeCount - 1))
            val uri = item.uri
            if (uri != null && type.startsWith("image/")) { onPicture(uri, type); true } else false
        }
    }
})

// ---------------------------------------------------------------- showing a GIF

/** True when the person has turned system animations off (Remove animations, or the animator scale set to zero). */
internal fun animationsOff(context: Context): Boolean =
    Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

/** A decoded GIF. From Android 9 it animates; before that it is its first frame. */
internal class GifPicture(val drawable: Drawable) : Drawable.Callback {
    var frame by mutableIntStateOf(0)
    var playing by mutableStateOf(false); private set
    val width = drawable.intrinsicWidth.coerceAtLeast(1)
    val height = drawable.intrinsicHeight.coerceAtLeast(1)
    val animated = Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && drawable is AnimatedImageDrawable
    private val handler = android.os.Handler(android.os.Looper.getMainLooper())
    private var redrawDue = false
    init { drawable.callback = this }
    // The drawable asks to be redrawn while it is being drawn, and Compose must not be told then, so the redraw is posted (once per frame).
    override fun invalidateDrawable(who: Drawable) {
        if (redrawDue) return
        redrawDue = true
        handler.post { redrawDue = false; frame++ }
    }
    // The next frame of the animation is timed by the drawable itself, which asks its callback to run it.
    override fun scheduleDrawable(who: Drawable, what: Runnable, `when`: Long) { handler.postAtTime(what, who, `when`) }
    override fun unscheduleDrawable(who: Drawable, what: Runnable) { handler.removeCallbacks(what, who) }
    fun play() {
        if (!animated) return
        (drawable as AnimatedImageDrawable).start(); playing = true
    }
    fun pause() {
        if (!animated) return
        (drawable as AnimatedImageDrawable).stop(); playing = false; frame++
    }
    fun release() {
        if (animated) (drawable as AnimatedImageDrawable).stop()
        drawable.callback = null; playing = false
        handler.removeCallbacksAndMessages(null)
    }
}

/** Decodes a GIF file at no more than 480 pixels on its longest side. Null if it cannot be read. */
internal fun loadGif(file: File): GifPicture? = try {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        val drawable = ImageDecoder.decodeDrawable(ImageDecoder.createSource(file)) { decoder, info, _ ->
            val longest = maxOf(info.size.width, info.size.height)
            if (longest > GifShowMax) {
                val scale = GifShowMax.toFloat() / longest
                decoder.setTargetSize((info.size.width * scale).toInt().coerceAtLeast(1), (info.size.height * scale).toInt().coerceAtLeast(1))
            }
        }
        if (drawable is AnimatedImageDrawable) drawable.repeatCount = AnimatedImageDrawable.REPEAT_INFINITE
        GifPicture(drawable)
    } else {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.absolutePath, bounds)
        var sample = 1
        while (maxOf(bounds.outWidth, bounds.outHeight) / sample > GifShowMax * 2) sample *= 2
        BitmapFactory.decodeFile(file.absolutePath, BitmapFactory.Options().apply { inSampleSize = sample })?.let { GifPicture(BitmapDrawable(null, it)) }
    }
} catch (_: Throwable) { null }

/**
 * A GIF in a chat bubble: it loops, has rounded corners like a photo and no file-name card. With system animations
 * off it shows its first frame and a small "GIF" badge, and a tap plays or pauses it.
 */
@Composable
internal fun GifContent(attachment: AttachmentRef, mine: Boolean, selecting: Boolean) {
    val actions = LocalAttachmentActions.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val reduced = remember { animationsOff(context) }
    var picture by remember(attachment.id) { mutableStateOf<GifPicture?>(null) }
    var failed by remember(attachment.id) { mutableStateOf(false) }
    LaunchedEffect(attachment.id, attachment.ready) {
        if (attachment.ready && actions != null && picture == null && !failed) actions.export(attachment) { file ->
            if (file == null) failed = true
            else scope.launch {
                val made = withContext(Dispatchers.IO) { loadGif(file) }
                if (made == null) failed = true else picture = made
            }
        }
    }
    val shown = picture
    DisposableEffect(shown) { onDispose { shown?.release() } }
    LaunchedEffect(shown, reduced) { if (shown != null && !reduced) shown.play() }
    val frame = RoundedCornerShape(14.dp)
    if (shown == null) {
        Box(Modifier.size(width = 200.dp, height = 140.dp).clip(frame).background(YapSheetPalette.SheetSurface), contentAlignment = Alignment.Center) {
            Text(
                when {
                    failed -> "GIF could not be opened"
                    attachment.ready -> "Opening GIF…"
                    attachment.noSpace -> "Not saved · attachment storage is full"
                    attachment.state == 0 -> "GIF not available"
                    else -> "Receiving GIF · ${if (attachment.encryptedSize > 0) attachment.received * 100 / attachment.encryptedSize else 0}%"
                },
                color = if (mine) Ink else YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium
            )
        }
        return
    }
    val canTap = reduced && shown.animated && !selecting
    Box(
        Modifier.widthIn(max = 240.dp).heightIn(max = 300.dp).aspectRatio(shown.width.toFloat() / shown.height).clip(frame)
            .then(if (canTap) Modifier.clickable(role = Role.Button, onClickLabel = if (shown.playing) "Pause GIF" else "Play GIF") { if (shown.playing) shown.pause() else shown.play() } else Modifier)
            .semantics { contentDescription = if (shown.animated && !shown.playing) "GIF, paused" else "GIF" }
    ) {
        Canvas(Modifier.matchParentSize().onSizeChanged { shown.drawable.setBounds(0, 0, it.width, it.height) }) {
            shown.frame
            drawIntoCanvas { shown.drawable.draw(it.nativeCanvas) }
        }
        if (!shown.playing) Text(
            "GIF", color = Ink, style = MaterialTheme.typography.labelSmall,
            modifier = Modifier.align(Alignment.BottomStart).padding(6.dp).background(Lime, RoundedCornerShape(6.dp)).padding(horizontal = 6.dp, vertical = 2.dp)
        )
    }
}
