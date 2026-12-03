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

/**
 * A GIF is an attachment of the file kind whose type says image/gif, or an animated WebP named "animation." (the smaller form some
 * keyboards offer for the same GIF).
 */
internal val AttachmentRef.isGif get() = kind == 3 && (mime.equals("image/gif", ignoreCase = true) ||
    (mime.equals("image/webp", ignoreCase = true) && name.startsWith("animation.", ignoreCase = true)))

/**
 * A sticker is an attachment of the file kind, WebP or PNG, whose name starts "sticker." The attachment format has no field to say
 * "sticker", so the sending phone uses this name and the receiving phone decides from it (and the type) alone. Nothing else is guessed.
 */
internal val AttachmentRef.isSticker get() = kind == 3 && name.startsWith("sticker.", ignoreCase = true) &&
    (mime.equals("image/webp", ignoreCase = true) || mime.equals("image/png", ignoreCase = true))

/** The line a chat list or a quoted reply shows for a message: "GIF" or "Sticker" for those, otherwise the message's own text. */
internal fun previewLine(message: ChatMessage): String = when {
    message.attachment?.isGif == true -> "GIF"
    message.attachment?.isSticker == true -> "Sticker"
    else -> message.body
}

internal const val StickerTooBigMessage = "That sticker is too big to send. A sticker can be up to about 250 KB."

private fun ByteArray.hasAscii(text: String, at: Int) = size >= at + text.length && text.indices.all { this[at + it] == text[it].code.toByte() }
private val PngSignature = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)

internal fun isPng(bytes: ByteArray) = bytes.size > 33 && PngSignature.indices.all { bytes[it] == PngSignature[it] }
internal fun isWebp(bytes: ByteArray) = bytes.size > 21 && bytes.hasAscii("RIFF", 0) && bytes.hasAscii("WEBP", 8)

/** True for an animated WebP (an extended header with the animation flag). */
internal fun isAnimatedWebp(bytes: ByteArray) = isWebp(bytes) && bytes.hasAscii("VP8X", 12) && (bytes[20].toInt() and 0x02) != 0

/** True when a PNG or WebP has see-through parts, judged from its header alone. */
internal fun hasTransparency(bytes: ByteArray): Boolean = when {
    isPng(bytes) -> (bytes[25].toInt() == 4 || bytes[25].toInt() == 6) || (0 until bytes.size - 4).any { bytes.hasAscii("tRNS", it) }
    isWebp(bytes) -> when {
        bytes.hasAscii("VP8X", 12) -> (bytes[20].toInt() and 0x10) != 0
        bytes.hasAscii("VP8L", 12) -> bytes.size > 24 && bytes[20].toInt() == 0x2F && (bytes[24].toInt() and 0x10) != 0
        else -> false
    }
    else -> false
}

/**
 * The file type and name a keyboard picture is sent under when it is a sticker: a transparent or animated WebP or PNG. Null for
 * anything else, which goes as a photo. Only the keyboard's route asks; a picture chosen in the gallery is always a photo.
 */
internal fun stickerFormat(bytes: ByteArray): Pair<String, String>? = when {
    !isPng(bytes) && !isWebp(bytes) -> null
    !(hasTransparency(bytes) || isAnimatedWebp(bytes)) -> null
    isPng(bytes) -> "image/png" to "sticker.png"
    else -> "image/webp" to "sticker.webp"
}

/** A still sticker over the size limit, made smaller (a PNG that keeps its see-through parts). Null if it cannot be. */
internal fun shrinkSticker(bytes: ByteArray): ByteArray? = try {
    var bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
    var result: ByteArray? = null
    while (bitmap != null && result == null) {
        val longest = maxOf(bitmap.width, bitmap.height)
        val sized = if (longest > 512) Bitmap.createScaledBitmap(bitmap, bitmap.width * 512 / longest, bitmap.height * 512 / longest, true) else bitmap
        val out = java.io.ByteArrayOutputStream()
        sized.compress(Bitmap.CompressFormat.PNG, 100, out)
        if (out.size() <= SmallPhotoMaxBytes) result = out.toByteArray()
        else if (sized.width <= 64 || sized.height <= 64) break
        else bitmap = Bitmap.createScaledBitmap(sized, sized.width * 4 / 5, sized.height * 4 / 5, true)
    }
    result
} catch (_: Throwable) { null }

/** The plain-words refusal for a GIF that could not be made small enough, with the size it had. */
internal fun gifTooBigMessage(totalBytes: Long) =
    "That GIF (${formatBytes(totalBytes)}) is too big to send, even after shrinking it. A GIF can be up to about 250 KB."
internal const val GifTooBigMessage = "That GIF is too big to send. A GIF can be up to about 250 KB."
internal const val PreparingGifMessage = "Preparing GIF…"
/** The most of a GIF that is read to shrink it. Anything bigger is refused. */
internal const val GifReadMax = 10 * 1024 * 1024

/** A short note in the log: only types and sizes, never the picture itself. */
internal fun logPicture(note: String) { try { android.util.Log.i("YapPicture", note) } catch (_: Throwable) {} }
internal const val PictureNotReadMessage = "That picture could not be read."
private const val PictureReadMax = 1_048_576
private const val GifShowMax = 480

/** What a keyboard or the gallery handed over, read once. */
internal class PictureToSend(
    val bytes: ByteArray, val mime: String, val tooBig: Boolean,
    /** The whole size of the picture, which can be more than [bytes] holds when it was too big to read all of. */
    val totalBytes: Long = bytes.size.toLong(),
    /** The keyboard offered this picture as a GIF (among its types), so an animated WebP of it is still a GIF, not a sticker. */
    val gifLike: Boolean = false
) {
    val isGif get() = mime.equals("image/gif", ignoreCase = true)
    val isAnimatedWebp get() = isAnimatedWebp(bytes)
}

/** Reads the picture behind [uri] (at most 1 MB). [hint] is the type the keyboard announced; the file's own header decides GIFs. */
internal fun readPicture(context: Context, uri: Uri, hint: String?): PictureToSend? = try {
    val resolver = context.contentResolver
    var total = 0L
    val bytes = resolver.openInputStream(uri)?.use { input -> readCounted(input) { total = it } }
    val declared = (hint ?: resolver.getType(uri)).orEmpty()
    when {
        bytes == null || bytes.isEmpty() -> null
        looksLikeGif(bytes) -> PictureToSend(bytes, "image/gif", bytes.size > SmallPhotoMaxBytes, total, gifLike = true)
        else -> PictureToSend(bytes, declared.ifEmpty { "image/*" }, bytes.size > PictureReadMax, total)
    }
} catch (_: Throwable) { null }

/** Reads a stream, keeping up to [GifReadMax] bytes and counting the rest (up to 64 MB) so the real size can be told. */
private fun readCounted(input: java.io.InputStream, total: (Long) -> Unit): ByteArray {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(32 * 1024)
    var count = 0L
    while (true) {
        val n = input.read(buffer)
        if (n < 0) break
        count += n
        if (out.size() < GifReadMax) out.write(buffer, 0, minOf(n, GifReadMax - out.size()))
        if (count > 64L * 1024 * 1024) break
    }
    total(count)
    return out.toByteArray()
}

/** The types a keyboard may be asked for besides the one it announced: a smaller form of the same GIF. */
private val OtherGifTypes = listOf("image/gif", "image/webp")

/**
 * Reads the picture the keyboard handed over and, where it lists other types for the same thing (a GIF also as WebP), asks for those too,
 * so the smallest form that plays can be sent. A keyboard that cannot supply another type is simply not asked again.
 */
internal fun readPictureOptions(context: Context, uri: Uri, types: List<String>): List<PictureToSend> {
    val first = readPicture(context, uri, types.firstOrNull { it.startsWith("image/") }) ?: return emptyList()
    val found = arrayListOf(first)
    val gifTypes = types.filter { it in OtherGifTypes }
    if (gifTypes.isNotEmpty()) for (type in gifTypes) try {
        context.contentResolver.openTypedAssetFileDescriptor(uri, type, null)?.use { afd ->
            var total = 0L
            val bytes = afd.createInputStream().use { readCounted(it, { t -> total = t }) }
            val kind = when { looksLikeGif(bytes) -> "image/gif"; isWebp(bytes) -> "image/webp"; else -> null }
            if (kind != null && found.none { it.mime == kind && it.totalBytes == total }) found += PictureToSend(bytes, kind, bytes.size > SmallPhotoMaxBytes, total, gifLike = true)
        }
    } catch (_: Throwable) { }
    // Everything on offer was a GIF's rendition when the keyboard lists a GIF type.
    return if (gifTypes.isEmpty()) found else found.map { if (it.gifLike) it else PictureToSend(it.bytes, it.mime, it.tooBig, it.totalBytes, gifLike = true) }
}

/**
 * Picks what to send from the renditions on offer: the smallest animated one that already fits, else the smallest GIF (which can be
 * shrunk), else whatever is there. Stills and stickers come back as the first one offered.
 */
internal fun chooseRendition(options: List<PictureToSend>): PictureToSend? {
    val animated = options.filter { it.isGif || (it.gifLike && it.isAnimatedWebp) }
    if (animated.isEmpty()) return options.firstOrNull()
    animated.filter { it.bytes.size <= SmallPhotoMaxBytes && it.totalBytes <= SmallPhotoMaxBytes }.minByOrNull { it.bytes.size }?.let { return it }
    return animated.filter { it.isGif }.minByOrNull { it.totalBytes } ?: animated.minByOrNull { it.totalBytes }
}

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

/** The first bytes of the picture behind [uri], enough to tell a GIF from a still without reading the whole file. */
internal fun pictureHead(context: Context, uri: Uri): ByteArray = try {
    context.contentResolver.openInputStream(uri)?.use { input -> val head = ByteArray(16); head.copyOf(maxOf(0, input.read(head))) } ?: ByteArray(0)
} catch (_: Throwable) { ByteArray(0) }

/**
 * Sends a picture chosen in the gallery or the attach sheet. A GIF is read whole and goes through [deliverPicture] (so it stays
 * animated and is shrunk if it is big). Anything else is a photo: it is decoded straight from the address, scaled and compressed to fit
 * by [preparePhoto], whatever its size, so an ordinary 3 to 8 MB phone photo is never refused for being big.
 */
internal suspend fun deliverChosenPicture(
    context: Context, uri: Uri, actions: AttachmentActions?,
    preparing: (Boolean) -> Unit = {},
    sendPhoto: (ByteArray) -> Unit
) {
    if (actions == null) return
    if (looksLikeGif(withContext(Dispatchers.IO) { pictureHead(context, uri) })) {
        deliverPicture(withContext(Dispatchers.IO) { readPicture(context, uri, null) }, actions, false, preparing, sendPhoto)
        return
    }
    val jpeg = withContext(Dispatchers.IO) { preparePhoto(context, uri) }
    logPicture("photo chosen: result=${jpeg?.size ?: -1}")
    if (jpeg == null) actions.setNotice(PictureNotReadMessage) else sendPhoto(jpeg)
}

/**
 * Sends what [readPicture] found: a GIF whole, as an attachment (so it stays animated), and anything else as a photo.
 * Says so in plain words when it is too big or cannot be read. Nothing is sent in those cases.
 */
internal suspend fun deliverPicture(
    picture: PictureToSend?, actions: AttachmentActions?, fromKeyboard: Boolean = false,
    /** Called with true while a big GIF is being made small enough, then false, so the screen can say "Preparing GIF…". */
    preparing: (Boolean) -> Unit = {},
    sendPhoto: (ByteArray) -> Unit
) {
    val gifWebp = picture != null && picture.gifLike && !picture.isGif && picture.isAnimatedWebp
    val sticker = if (fromKeyboard && picture != null && !picture.isGif && !gifWebp) stickerFormat(picture.bytes) else null
    if (picture != null) logPicture("picture from ${if (fromKeyboard) "keyboard" else "gallery"}: type=${picture.mime} size=${picture.totalBytes} gifLike=${picture.gifLike}")
    when {
        actions == null -> {}
        picture == null -> { logPicture("picture could not be read"); actions.setNotice(PictureNotReadMessage) }
        picture.isGif && !picture.tooBig -> actions.sendFile("animation.gif", "image/gif", picture.bytes)
        picture.isGif -> {
            // Too big to send as it is: make it smaller, keeping the loop. Slow for a long GIF, so off the main thread.
            val small = if (picture.totalBytes > GifReadMax) null else {
                preparing(true)
                try { withContext(Dispatchers.Default) { shrinkGif(picture.bytes, SmallPhotoMaxBytes) } } finally { preparing(false) }
            }
            logPicture("gif shrink: from=${picture.totalBytes} to=${small?.size ?: -1}")
            if (small != null) actions.sendFile("animation.gif", "image/gif", small) else actions.setNotice(gifTooBigMessage(picture.totalBytes))
        }
        gifWebp -> if (picture.bytes.size <= SmallPhotoMaxBytes && picture.totalBytes <= SmallPhotoMaxBytes) actions.sendFile("animation.webp", "image/webp", picture.bytes)
            else actions.setNotice(gifTooBigMessage(picture.totalBytes))
        sticker != null -> {
            // A sticker is sent whole, so a see-through background and any animation survive. A still one that is too big is shrunk.
            val fits = picture.bytes.size <= SmallPhotoMaxBytes
            val bytes = when {
                fits -> picture.bytes
                isAnimatedWebp(picture.bytes) -> null
                else -> withContext(Dispatchers.Default) { shrinkSticker(picture.bytes) }
            }
            if (bytes == null) actions.setNotice(StickerTooBigMessage)
            else actions.sendFile(if (fits) sticker.second else "sticker.png", if (fits) sticker.first else "image/png", bytes)
        }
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
internal fun Modifier.keyboardPictures(onPicture: (Uri, List<String>) -> Unit): Modifier = contentReceiver(object : ReceiveContentListener {
    override fun onReceive(transferableContent: TransferableContent): TransferableContent? {
        if (!transferableContent.hasMediaType(MediaType.Image)) return transferableContent
        val description = transferableContent.clipMetadata.clipDescription
        val types = (0 until description.mimeTypeCount).map { description.getMimeType(it) }
        logPicture("keyboard offered types=$types")
        return transferableContent.consume { item ->
            val uri = item.uri
            if (uri != null && types.any { it.startsWith("image/") }) { onPicture(uri, types); true } else false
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
} catch (_: Throwable) { logPicture("gif could not be decoded as an animation: size=${file.length()}"); stillOf(file) }

/** The first picture of a file the animation decoder refused, so the chat shows a still instead of nothing. Null if even that fails. */
private fun stillOf(file: File): GifPicture? = try {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeFile(file.absolutePath, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / sample > GifShowMax * 2) sample *= 2
    BitmapFactory.decodeFile(file.absolutePath, BitmapFactory.Options().apply { inSampleSize = sample })?.let { GifPicture(BitmapDrawable(null, it)) }
} catch (_: Throwable) { null }

/**
 * A GIF or sticker in a chat. A GIF loops inside the bubble with rounded corners and no file-name card. A sticker has no bubble
 * and no background: it is drawn about 160dp square and keeps its transparency. With system animations off either one shows its
 * first frame (a GIF with a small "GIF" badge, an animated sticker with "Play"), and a tap plays or pauses it.
 */
@Composable
internal fun GifContent(attachment: AttachmentRef, mine: Boolean, selecting: Boolean) {
    val actions = LocalAttachmentActions.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val sticker = attachment.isSticker
    val noun = if (sticker) "sticker" else "GIF"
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
        val holder = if (sticker) Modifier.size(160.dp) else Modifier.size(width = 200.dp, height = 140.dp).clip(frame).background(YapSheetPalette.SheetSurface)
        Box(holder, contentAlignment = Alignment.Center) {
            Text(
                when {
                    failed -> "The $noun could not be opened"
                    attachment.ready -> "Opening $noun…"
                    attachment.noSpace -> "Not saved · attachment storage is full"
                    attachment.state == 0 -> "${noun.replaceFirstChar { it.uppercase() }} not available"
                    else -> "Receiving $noun · ${if (attachment.encryptedSize > 0) attachment.received * 100 / attachment.encryptedSize else 0}%"
                },
                color = if (mine && !sticker) Ink else YapSheetPalette.SheetMuted, style = MaterialTheme.typography.labelMedium
            )
        }
        return
    }
    val canTap = reduced && shown.animated && !selecting
    val size = if (sticker) Modifier.size(160.dp) else Modifier.widthIn(max = 240.dp).heightIn(max = 300.dp).aspectRatio(shown.width.toFloat() / shown.height).clip(frame)
    Box(
        size
            .then(if (canTap) Modifier.clickable(role = Role.Button, onClickLabel = if (shown.playing) "Pause $noun" else "Play $noun") { if (shown.playing) shown.pause() else shown.play() } else Modifier)
            .semantics { contentDescription = (if (sticker) "Sticker" else "GIF") + if (shown.animated && !shown.playing) ", paused" else "" }
    ) {
        Canvas(Modifier.matchParentSize().onSizeChanged {
            // The picture is fitted inside its box and centred, so a sticker is never stretched.
            val scale = minOf(it.width.toFloat() / shown.width, it.height.toFloat() / shown.height)
            val w = (shown.width * scale).toInt(); val h = (shown.height * scale).toInt()
            val left = (it.width - w) / 2; val top = (it.height - h) / 2
            shown.drawable.setBounds(left, top, left + w, top + h)
        }) {
            shown.frame
            drawIntoCanvas { shown.drawable.draw(it.nativeCanvas) }
        }
        val badge = if (sticker) "Play".takeIf { shown.animated && !shown.playing } else "GIF".takeIf { !shown.playing }
        if (badge != null) Text(
            badge, color = Ink, style = MaterialTheme.typography.labelSmall,
            modifier = Modifier.align(Alignment.BottomStart).padding(6.dp).background(Lime, RoundedCornerShape(6.dp)).padding(horizontal = 6.dp, vertical = 2.dp)
        )
    }
}
